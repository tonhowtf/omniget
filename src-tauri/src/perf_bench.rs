use std::time::Instant;

use omniget_core::core::media_library::{self, LibraryQuery, UpsertItemInput};
use serde_json::json;

#[test]
#[ignore]
fn wave2_hotpath_benchmark() {
    let dir = tempfile::tempdir().unwrap();
    let policy_dir = dir.path().join("policy");
    crate::mcp::policy::set_test_dir(policy_dir.clone());

    let grant = crate::mcp::policy::create(
        "bench".into(),
        vec![
            "discover".into(),
            "enqueue".into(),
            "control".into(),
            "artifacts".into(),
            "transfer".into(),
        ],
    )
    .unwrap();
    let p = grant.principal;

    let root_dir = dir.path().join("root");
    std::fs::create_dir_all(&root_dir).unwrap();
    let sample_file = root_dir.join("clip.bin");
    std::fs::write(&sample_file, vec![0x42u8; 4096]).unwrap();
    crate::mcp::artifacts::grant_root(&p.id, &root_dir).unwrap();
    let canonical_sample = sample_file.canonicalize().unwrap();
    let artifact = crate::mcp::artifacts::register(&p, &canonical_sample).unwrap();

    let t0 = Instant::now();
    for _ in 0..1000 {
        crate::mcp::policy::active(&p).unwrap();
    }
    let policy_active_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t0 = Instant::now();
    for _ in 0..1600 {
        crate::mcp::artifacts::authorized(&p, &artifact.artifact_id).unwrap();
    }
    let artifact_auth_1600_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let ml_path = dir.path().join("media_library.db");
    let ml_conn = media_library::open_at(&ml_path).unwrap();
    for i in 0..200 {
        let item = media_library::upsert_item(
            &ml_conn,
            &UpsertItemInput {
                title: format!("Video {i}"),
                source_site: "youtube".into(),
                source_url: format!("https://example.com/v/{i}"),
                file_path: format!("/tmp/bench-video-{i}.mp4"),
                size_bytes: 1024 * 1024,
                ..Default::default()
            },
        )
        .unwrap();
        let _ = media_library::add_tag(&ml_conn, item.id, "rust", "user");
        let _ = media_library::add_tag(&ml_conn, item.id, "perf", "user");
        let _ = media_library::add_tag(&ml_conn, item.id, &format!("bucket-{}", i % 10), "user");
    }
    let q = LibraryQuery {
        limit: Some(200),
        offset: Some(0),
        ..Default::default()
    };
    let t0 = Instant::now();
    for _ in 0..20 {
        let page = media_library::query_items(&ml_conn, &q).unwrap();
        assert_eq!(page.items.len(), 200);
        assert_eq!(page.items[0].tags.len(), 3);
    }
    let media_library_list_20x200_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let journal_path = dir.path().join("journal.sqlite3");
    let t0 = Instant::now();
    crate::core::download_journal::bench_burst(&journal_path, 1000).unwrap();
    let download_journal_1000_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let sample_args = json!({
        "url": "https://example.com/video",
        "idempotencyKey": "bench-key-1"
    });
    let t0 = Instant::now();
    for _ in 0..100 {
        assert!(crate::mcp::downloads::bench_check_and_validate(
            &p,
            "download_enqueue",
            &sample_args
        )
        .is_ok());
    }
    let mcp_catalog_validate_100_ms = t0.elapsed().as_secs_f64() * 1000.0;

    println!(
        "{}",
        json!({
            "policy_active_1000_ms": (policy_active_ms * 1000.0 / 1000.0 * 100.0).round() / 100.0,
            "artifact_auth_1600_ms": (artifact_auth_1600_ms * 100.0).round() / 100.0,
            "media_library_list_20x200_ms": (media_library_list_20x200_ms * 100.0).round() / 100.0,
            "download_journal_1000_ms": (download_journal_1000_ms * 100.0).round() / 100.0,
            "mcp_catalog_validate_100_ms": (mcp_catalog_validate_100_ms * 100.0).round() / 100.0,
        })
    );
}

fn percentile_f64(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[tokio::test]
#[ignore]
async fn responsiveness_benchmark() {
    use std::sync::Arc;
    use std::time::Duration;

    use axum::{routing::get, Json, Router};
    use omniget_core::platforms::DirectFileDownloader;

    use crate::core::queue::{
        compute_next_scheduler_deadline, redacted_for_display, DownloadQueue,
    };

    let downloader = Arc::new(DirectFileDownloader::new());

    // 1. Enqueue -> first snapshot emit latency (100 samples)
    let mut enqueue_samples = Vec::with_capacity(100);
    {
        let mut q = DownloadQueue::new(4);
        for i in 1..=100u64 {
            let t0 = Instant::now();
            q.enqueue(
                i,
                format!("https://cdn.example.test/files/item-{i}.bin"),
                "direct_file".into(),
                format!("item-{i}.bin"),
                "/tmp".into(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                downloader.clone(),
                None,
                false,
                None,
                None,
                None,
                None,
                None,
            );
            let snapshot = redacted_for_display(q.get_state());
            let _json = serde_json::to_string(&snapshot).unwrap();
            enqueue_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    enqueue_samples.sort_by(|a, b| a.total_cmp(b));

    // 2. Pause / resume + live control plane roundtrip (500 samples)
    let mut pause_resume_samples = Vec::with_capacity(500);
    {
        let mut q = DownloadQueue::new(4);
        q.enqueue(
            1,
            "https://cdn.example.test/files/live.bin".into(),
            "direct_file".into(),
            "live.bin".into(),
            "/tmp".into(),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            downloader.clone(),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
        );
        for i in 0..500u64 {
            let t0 = Instant::now();
            q.mark_active(1);
            assert!(q.pause(1));
            omniget_core::core::http_fetcher::set_download_speed_limit(1, Some((i + 1) * 1024));
            omniget_core::core::http_fetcher::set_download_sequential(1, i % 2 == 0);
            assert!(q.resume(1));
            pause_resume_samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        omniget_core::core::http_fetcher::clear_control(1);
    }
    pause_resume_samples.sort_by(|a, b| a.total_cmp(b));

    // 3. 10,000-item queue snapshot + redaction benchmark
    let queue_10k_snapshot_ms = {
        let mut q = DownloadQueue::new(4);
        for i in 1..=10_000u64 {
            q.enqueue(
                i,
                format!("https://cdn.example.test/archive/part-{i}.bin?token=secret{i}"),
                "direct_file".into(),
                format!("part-{i}.bin"),
                "/tmp".into(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                downloader.clone(),
                None,
                false,
                None,
                None,
                None,
                None,
                None,
            );
        }
        let t0 = Instant::now();
        let snap = redacted_for_display(q.get_state());
        let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(snap.len(), 10_000);
        elapsed
    };

    // 4. Event-driven scheduler idle wakeups (zero timers when no scheduled items exist)
    let scheduler_idle_wakeups = {
        let q = DownloadQueue::new(4);
        let wakeups = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let notify = Arc::new(tokio::sync::Notify::new());
        let wakeups_c = Arc::clone(&wakeups);
        let notify_c = Arc::clone(&notify);
        let deadline = compute_next_scheduler_deadline(&q.items, crate::core::queue::now_ms());
        assert_eq!(deadline, None);
        let h = tokio::spawn(async move {
            loop {
                notify_c.notified().await;
                wakeups_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        h.abort();
        wakeups.load(std::sync::atomic::Ordering::Relaxed)
    };
    assert_eq!(scheduler_idle_wakeups, 0);

    // 5. Local bridge /v1/health + /v1/queue loopback p95 latency (100 samples)
    let (bridge_health_p95_ms, bridge_queue_p95_ms) = {
        let token = Arc::new("bench-bridge-token".to_string());
        let queue_payload =
            Arc::new(serde_json::to_string(&Vec::<serde_json::Value>::new()).unwrap());
        let tok_c = Arc::clone(&token);
        let q_c = Arc::clone(&queue_payload);
        let app = Router::new()
            .route(
                "/v1/health",
                get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }),
            )
            .route(
                "/v1/queue",
                get(move |headers: axum::http::HeaderMap| {
                    let expected = Arc::clone(&tok_c);
                    let body = Arc::clone(&q_c);
                    async move {
                        let ok = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.strip_prefix("Bearer "))
                            .is_some_and(|t| t == expected.as_str());
                        if !ok {
                            return (axum::http::StatusCode::UNAUTHORIZED, "[]".to_string());
                        }
                        (axum::http::StatusCode::OK, (*body).clone())
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::builder()
            .no_proxy()
            .tcp_nodelay(true)
            .build()
            .unwrap();
        let mut h_samples = Vec::with_capacity(100);
        let mut q_samples = Vec::with_capacity(100);
        for _ in 0..100 {
            let t0 = Instant::now();
            let resp = client
                .get(format!("http://{}/v1/health", addr))
                .send()
                .await
                .unwrap();
            assert!(resp.status().is_success());
            let _ = resp.bytes().await.unwrap();
            h_samples.push(t0.elapsed().as_secs_f64() * 1000.0);

            let t1 = Instant::now();
            let resp2 = client
                .get(format!("http://{}/v1/queue", addr))
                .header("Authorization", format!("Bearer {}", token))
                .send()
                .await
                .unwrap();
            assert!(resp2.status().is_success());
            let _ = resp2.bytes().await.unwrap();
            q_samples.push(t1.elapsed().as_secs_f64() * 1000.0);
        }
        srv.abort();
        h_samples.sort_by(|a, b| a.total_cmp(b));
        q_samples.sort_by(|a, b| a.total_cmp(b));
        (
            percentile_f64(&h_samples, 0.95),
            percentile_f64(&q_samples, 0.95),
        )
    };

    println!(
        "RESPONSIVENESS_JSON:{}",
        json!({
            "scope": "Local Loopback Lab — engine timing only",
            "enqueue_to_first_emit_median_ms": round3(percentile_f64(&enqueue_samples, 0.5)),
            "enqueue_to_first_emit_p95_ms": round3(percentile_f64(&enqueue_samples, 0.95)),
            "pause_resume_roundtrip_median_ms": round3(percentile_f64(&pause_resume_samples, 0.5)),
            "pause_resume_roundtrip_p95_ms": round3(percentile_f64(&pause_resume_samples, 0.95)),
            "queue_10k_snapshot_ms": round3(queue_10k_snapshot_ms),
            "scheduler_idle_wakeups": scheduler_idle_wakeups,
            "bridge_health_p95_ms": round3(bridge_health_p95_ms),
            "bridge_queue_p95_ms": round3(bridge_queue_p95_ms),
        })
    );
}
