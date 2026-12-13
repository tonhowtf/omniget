use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use omniget_core::core::adaptive_concurrency::HostConnectionLimits;
use omniget_core::core::http_fetcher::{HttpFetcher, HttpFetcherConfig};
use omniget_core::models::progress::ProgressUpdate;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const PATTERN_LEN: usize = 1024 * 1024;

#[derive(Clone, Copy)]
struct ScenarioSpec {
    name: &'static str,
    size_bytes: u64,
    per_conn_bps: u64,
    ttfb_ms: u64,
    slow_every_nth: u32,
    slow_bps: u64,
    max_conns: u32,
    drop_after_bytes: u64,
    concurrent_segments: usize,
}

struct ServerMetrics {
    connections_opened: AtomicU64,
    requests_sent: AtomicU64,
    bytes_sent: AtomicU64,
    refusals: AtomicU64,
    drops: AtomicU64,
    active_conns: AtomicU32,
    req_counter: AtomicU32,
}

impl ServerMetrics {
    fn new() -> Self {
        Self {
            connections_opened: AtomicU64::new(0),
            requests_sent: AtomicU64::new(0),
            bytes_sent: AtomicU64::new(0),
            refusals: AtomicU64::new(0),
            drops: AtomicU64::new(0),
            active_conns: AtomicU32::new(0),
            req_counter: AtomicU32::new(0),
        }
    }
}

fn deterministic_pattern() -> Arc<Vec<u8>> {
    let mut buf = vec![0u8; PATTERN_LEN];
    for (i, b) in buf.iter_mut().enumerate() {
        *b = ((i.wrapping_mul(31).wrapping_add(17)) & 0xff) as u8;
    }
    Arc::new(buf)
}

fn verify_file_deterministic(path: &std::path::Path, expected_len: u64, pattern: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = f.metadata() else {
        return false;
    };
    if meta.len() != expected_len {
        return false;
    }
    let mut buf = vec![0u8; 256 * 1024];
    let mut offset = 0u64;
    loop {
        let Ok(n) = f.read(&mut buf) else {
            return false;
        };
        if n == 0 {
            break;
        }
        let mut pos = 0usize;
        while pos < n {
            let pat_off = ((offset + pos as u64) as usize) % pattern.len();
            let chunk = (n - pos).min(pattern.len() - pat_off);
            if buf[pos..pos + chunk] != pattern[pat_off..pat_off + chunk] {
                return false;
            }
            pos += chunk;
        }
        offset += n as u64;
    }
    offset == expected_len
}

async fn spawn_lab_server(
    spec: ScenarioSpec,
    pattern: Arc<Vec<u8>>,
) -> (String, Arc<ServerMetrics>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let metrics = Arc::new(ServerMetrics::new());
    let metrics_srv = Arc::clone(&metrics);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let _ = stream.set_nodelay(true);
            let m = Arc::clone(&metrics_srv);
            let pat = Arc::clone(&pattern);
            tokio::spawn(async move {
                m.connections_opened.fetch_add(1, Ordering::Relaxed);
                let mut raw = Vec::with_capacity(1024);
                let mut tmp = [0u8; 2048];
                loop {
                    raw.clear();
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => {
                                raw.extend_from_slice(&tmp[..n]);
                                if raw.len() > 16 * 1024 {
                                    return;
                                }
                            }
                        }
                    }
                    let req_idx = m.req_counter.fetch_add(1, Ordering::Relaxed) + 1;
                    m.requests_sent.fetch_add(1, Ordering::Relaxed);

                    let active_now = m.active_conns.fetch_add(1, Ordering::SeqCst) + 1;
                    if spec.max_conns > 0 && active_now > spec.max_conns {
                        m.active_conns.fetch_sub(1, Ordering::SeqCst);
                        m.refusals.fetch_add(1, Ordering::Relaxed);
                        let _ = stream
                            .write_all(
                                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy",
                            )
                            .await;
                        return;
                    }

                    struct ActiveGuard(Arc<ServerMetrics>);
                    impl Drop for ActiveGuard {
                        fn drop(&mut self) {
                            self.0.active_conns.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    let _guard = ActiveGuard(Arc::clone(&m));

                    if spec.ttfb_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(spec.ttfb_ms)).await;
                    }

                    let text = String::from_utf8_lossy(&raw);
                    let mut lines = text.split("\r\n");
                    let first_line = lines.next().unwrap_or("");
                    let method = first_line.split_whitespace().next().unwrap_or("GET");
                    let mut range: Option<(u64, u64)> = None;
                    for line in lines {
                        if line.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("range") {
                                if let Some(spec_str) = v.trim().strip_prefix("bytes=") {
                                    if let Some((s, e)) = spec_str.split_once('-') {
                                        if let Ok(start) = s.trim().parse::<u64>() {
                                            let end = e
                                                .trim()
                                                .parse::<u64>()
                                                .unwrap_or(spec.size_bytes.saturating_sub(1))
                                                .min(spec.size_bytes.saturating_sub(1));
                                            if start <= end {
                                                range = Some((start, end));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    if method == "HEAD" {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"lab-v1\"\r\nConnection: keep-alive\r\n\r\n",
                            spec.size_bytes
                        );
                        if stream.write_all(head.as_bytes()).await.is_err() {
                            return;
                        }
                        continue;
                    }

                    let (start, end, head) = if let Some((s, e)) = range {
                        let len = (e - s) + 1;
                        let h = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nETag: \"lab-v1\"\r\nConnection: keep-alive\r\n\r\n",
                            len, s, e, spec.size_bytes
                        );
                        (s, e, h)
                    } else {
                        let h = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"lab-v1\"\r\nConnection: keep-alive\r\n\r\n",
                            spec.size_bytes
                        );
                        (0, spec.size_bytes.saturating_sub(1), h)
                    };

                    if stream.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }

                    let rate_bps =
                        if spec.slow_every_nth > 0 && req_idx.is_multiple_of(spec.slow_every_nth) {
                            spec.slow_bps
                        } else {
                            spec.per_conn_bps
                        };

                    let mut cur = start;
                    let mut sent_this_req = 0u64;
                    let req_started = Instant::now();
                    let chunk_step: u64 = if rate_bps > 0 && rate_bps <= 512 * 1024 {
                        16 * 1024
                    } else {
                        64 * 1024
                    };

                    while cur <= end {
                        let pat_off = (cur as usize) % pat.len();
                        let remain = (end - cur + 1).min(chunk_step) as usize;
                        let to_send = remain.min(pat.len() - pat_off);
                        if stream
                            .write_all(&pat[pat_off..pat_off + to_send])
                            .await
                            .is_err()
                        {
                            return;
                        }
                        cur += to_send as u64;
                        sent_this_req += to_send as u64;
                        m.bytes_sent.fetch_add(to_send as u64, Ordering::Relaxed);

                        if spec.drop_after_bytes > 0
                            && sent_this_req >= spec.drop_after_bytes
                            && cur <= end
                        {
                            m.drops.fetch_add(1, Ordering::Relaxed);
                            return;
                        }

                        if rate_bps > 0 {
                            let ideal =
                                Duration::from_secs_f64(sent_this_req as f64 / rate_bps as f64);
                            let elapsed = req_started.elapsed();
                            if ideal > elapsed {
                                tokio::time::sleep(ideal - elapsed).await;
                            }
                        }
                    }
                }
            });
        }
    });

    (format!("http://{}/lab.bin", addr), metrics, handle)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[tokio::test]
#[ignore]
async fn run_7_scenario_engine_lab() {
    let runs: usize = std::env::var("OMNIGET_BENCH_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3)
        .clamp(1, 15);
    let filter: Option<Vec<String>> = std::env::var("OMNIGET_BENCH_SCENARIOS")
        .ok()
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty());

    let scenarios = [
        ScenarioSpec {
            name: "fast-1g",
            size_bytes: 1024 * 1024 * 1024,
            per_conn_bps: 0,
            ttfb_ms: 0,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 0,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "capped-100m",
            size_bytes: 100 * 1024 * 1024,
            per_conn_bps: 4 * 1024 * 1024,
            ttfb_ms: 0,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 0,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "latency-100m",
            size_bytes: 100 * 1024 * 1024,
            per_conn_bps: 6 * 1024 * 1024,
            ttfb_ms: 50,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 0,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "slowconn-32m",
            size_bytes: 32 * 1024 * 1024,
            per_conn_bps: 4 * 1024 * 1024,
            ttfb_ms: 0,
            slow_every_nth: 3,
            slow_bps: 256 * 1024,
            max_conns: 0,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "maxconns-50m",
            size_bytes: 50 * 1024 * 1024,
            per_conn_bps: 10 * 1024 * 1024,
            ttfb_ms: 0,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 2,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "drops-50m",
            size_bytes: 50 * 1024 * 1024,
            per_conn_bps: 16 * 1024 * 1024,
            ttfb_ms: 0,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 0,
            drop_after_bytes: 4 * 1024 * 1024,
            concurrent_segments: 8,
        },
        ScenarioSpec {
            name: "small-256k",
            size_bytes: 256 * 1024,
            per_conn_bps: 0,
            ttfb_ms: 20,
            slow_every_nth: 0,
            slow_bps: 0,
            max_conns: 0,
            drop_after_bytes: 0,
            concurrent_segments: 8,
        },
    ];

    let pattern = deterministic_pattern();
    let dir = tempfile::tempdir().unwrap();
    let mut results = Vec::new();

    for spec in scenarios {
        if let Some(ref f) = filter {
            if !f.iter().any(|name| name == spec.name) {
                continue;
            }
        }

        let mut e2e_ms_samples = Vec::with_capacity(runs);
        let mut startup_ms_samples = Vec::with_capacity(runs);
        let mut transfer_ms_samples = Vec::with_capacity(runs);
        let mut finish_ms_samples = Vec::with_capacity(runs);
        let mut mbps_samples = Vec::with_capacity(runs);
        let mut conns_samples = Vec::with_capacity(runs);
        let mut reqs_samples = Vec::with_capacity(runs);
        let mut ratio_samples = Vec::with_capacity(runs);
        let mut refusals_samples = Vec::with_capacity(runs);
        let mut drops_samples = Vec::with_capacity(runs);
        let mut all_verified = true;

        for run_idx in 0..runs {
            let (url, metrics, srv) = spawn_lab_server(spec, Arc::clone(&pattern)).await;
            let out_path = dir.path().join(format!("{}-{}.bin", spec.name, run_idx));
            let client = reqwest::Client::builder()
                .no_proxy()
                .pool_max_idle_per_host(32)
                .tcp_nodelay(true)
                .build()
                .unwrap();

            let limits = Arc::new(HostConnectionLimits::default());
            let cfg = HttpFetcherConfig {
                concurrent_segments: spec.concurrent_segments,
                min_size_for_chunked: if spec.name == "small-256k" {
                    512 * 1024
                } else {
                    256 * 1024
                },
                retry_backoff: Duration::from_millis(50),
                use_sidecar_resume: false,
                zero_rtt_probe: true,
                host_limits: Some(limits),
                ..Default::default()
            };

            let fetcher = HttpFetcher::new(client, url, out_path.clone()).with_config(cfg);
            let (tx, mut rx) = tokio::sync::mpsc::channel::<ProgressUpdate>(128);
            let first_progress = Arc::new(std::sync::Mutex::new(None::<Instant>));
            let first_progress_c = Arc::clone(&first_progress);
            let last_transfer = Arc::new(std::sync::Mutex::new(None::<Instant>));
            let last_transfer_c = Arc::clone(&last_transfer);

            let drain = tokio::spawn(async move {
                while let Some(u) = rx.recv().await {
                    let now = Instant::now();
                    if u.percent > 0.0 && u.percent < 100.0 {
                        let mut fp = first_progress_c.lock().unwrap();
                        if fp.is_none() {
                            *fp = Some(now);
                        }
                        *last_transfer_c.lock().unwrap() = Some(now);
                    }
                }
            });

            let t0 = Instant::now();
            let res = fetcher.download(tx).await;
            let total_dur = t0.elapsed();
            let _ = drain.await;
            srv.abort();

            assert!(
                res.is_ok(),
                "scenario {} run {} failed: {:?}",
                spec.name,
                run_idx,
                res.err()
            );

            let verified = verify_file_deterministic(&out_path, spec.size_bytes, &pattern);
            all_verified &= verified;
            let _ = std::fs::remove_file(&out_path);

            let e2e_ms = total_dur.as_secs_f64() * 1000.0;
            let startup_ms = first_progress
                .lock()
                .unwrap()
                .map(|t| t.saturating_duration_since(t0).as_secs_f64() * 1000.0)
                .unwrap_or(e2e_ms);
            let finish_ms = last_transfer
                .lock()
                .unwrap()
                .map(|t| (t0 + total_dur).saturating_duration_since(t).as_secs_f64() * 1000.0)
                .unwrap_or(0.0);
            let transfer_ms = (e2e_ms - startup_ms - finish_ms).max(0.0);
            let mbps =
                (spec.size_bytes as f64 / (1024.0 * 1024.0)) / total_dur.as_secs_f64().max(1e-6);

            let bytes_sent = metrics.bytes_sent.load(Ordering::Relaxed);
            let ratio = bytes_sent as f64 / spec.size_bytes.max(1) as f64;

            e2e_ms_samples.push(e2e_ms);
            startup_ms_samples.push(startup_ms);
            transfer_ms_samples.push(transfer_ms);
            finish_ms_samples.push(finish_ms);
            mbps_samples.push(mbps);
            conns_samples.push(metrics.connections_opened.load(Ordering::Relaxed) as f64);
            reqs_samples.push(metrics.requests_sent.load(Ordering::Relaxed) as f64);
            ratio_samples.push(ratio);
            refusals_samples.push(metrics.refusals.load(Ordering::Relaxed) as f64);
            drops_samples.push(metrics.drops.load(Ordering::Relaxed) as f64);
        }

        assert!(
            all_verified,
            "integrity verification failed for {}",
            spec.name
        );

        let sort_f = |v: &mut Vec<f64>| v.sort_by(|a, b| a.total_cmp(b));
        sort_f(&mut e2e_ms_samples);
        sort_f(&mut startup_ms_samples);
        sort_f(&mut transfer_ms_samples);
        sort_f(&mut finish_ms_samples);
        sort_f(&mut mbps_samples);
        sort_f(&mut conns_samples);
        sort_f(&mut reqs_samples);
        sort_f(&mut ratio_samples);
        sort_f(&mut refusals_samples);
        sort_f(&mut drops_samples);

        let iqr_e2e = percentile(&e2e_ms_samples, 0.75) - percentile(&e2e_ms_samples, 0.25);

        results.push(json!({
            "name": spec.name,
            "size_bytes": spec.size_bytes,
            "runs": runs,
            "median_e2e_ms": round2(percentile(&e2e_ms_samples, 0.5)),
            "iqr_e2e_ms": round2(iqr_e2e),
            "p95_e2e_ms": round2(percentile(&e2e_ms_samples, 0.95)),
            "median_startup_ms": round2(percentile(&startup_ms_samples, 0.5)),
            "median_transfer_ms": round2(percentile(&transfer_ms_samples, 0.5)),
            "median_finish_ms": round2(percentile(&finish_ms_samples, 0.5)),
            "median_throughput_mibs": round2(percentile(&mbps_samples, 0.5)),
            "median_connections_opened": round2(percentile(&conns_samples, 0.5)),
            "median_requests_sent": round2(percentile(&reqs_samples, 0.5)),
            "median_bytes_sent_ratio": round2(percentile(&ratio_samples, 0.5)),
            "median_refusals": round2(percentile(&refusals_samples, 0.5)),
            "median_drops": round2(percentile(&drops_samples, 0.5)),
            "verified": all_verified,
        }));
    }

    println!(
        "BENCH_JSON:{}",
        json!({
            "scope": "Local Loopback Lab — engine timing only",
            "runs": runs,
            "scenarios": results,
        })
    );
}
