use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::FutureExt;
use omniget_link::outbox::outbox;
use omniget_link::proto::{Quality, VIDEO};
use omniget_link::video::{Head, Video, Wanted, BANDS, CHUNK, CONFIG};
use omniget_link::wire::memory_pair;

#[ignore = "captures the real screen of this computer"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pictures_first_then_smooth_video() {
    let (mut near, mut far) = memory_pair();
    let (out, mail) = outbox();
    tokio::spawn(async move { mail.deliver(&mut near.1).await });
    let video = Video::start(
        out,
        Arc::new(|| async { omniget_core::core::dependencies::find_tool("ffmpeg").await }.boxed()),
    );
    let started = Instant::now();
    video.want(Wanted {
        display: 0,
        quality: Quality::Balanced,
        h264: true,
        paused: false,
    });
    let (mut first_picture, mut first_video) = (None, None);
    let (mut pictures, mut frames, mut keys, mut bytes) = (0u32, 0u32, 0u32, 0usize);
    let mut gaps = Vec::new();
    let mut last = Instant::now();
    while started.elapsed() < Duration::from_secs(12) {
        let next = tokio::time::timeout(Duration::from_secs(4), far.0.frame()).await;
        let Ok(Ok((lane, body))) = next else { break };
        if lane != VIDEO {
            println!(
                "{:>6} ms {}",
                started.elapsed().as_millis(),
                String::from_utf8_lossy(&body)
            );
            continue;
        }
        let (head, data) = Head::read(&body).unwrap();
        video.seen(head.seq);
        match head.kind {
            BANDS => {
                pictures += 1;
                first_picture.get_or_insert_with(|| (started.elapsed(), data.len()));
            }
            CONFIG => println!("config {:02x?}", &data[..8]),
            CHUNK => {
                frames += 1;
                keys += u32::from(head.flags & 1);
                bytes += data.len();
                first_video.get_or_insert_with(|| started.elapsed());
                gaps.push(last.elapsed().as_micros());
                last = Instant::now();
            }
            other => panic!("unknown kind {other}"),
        }
    }
    gaps.sort_unstable();
    let video_time = started.elapsed() - first_video.unwrap_or(started.elapsed());
    println!("first picture {first_picture:?}, pictures {pictures}");
    println!(
        "first video {first_video:?}, {frames} frames ({:.1} fps), {keys} keys, {:.1} Mbit/s",
        f64::from(frames) / video_time.as_secs_f64(),
        bytes as f64 * 8.0 / video_time.as_secs_f64() / 1e6
    );
    if let Some(p95) = gaps.get(gaps.len() * 95 / 100) {
        println!(
            "gap p95 {:.1} ms, worst {:.1} ms",
            *p95 as f64 / 1e3,
            *gaps.last().unwrap() as f64 / 1e3
        );
    }
    assert!(first_picture.is_some());
    assert!(frames > 0);
}
