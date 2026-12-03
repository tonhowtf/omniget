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
            "policy_active_1000_ms": (policy_active_ms * 100.0).round() / 100.0,
            "artifact_auth_1600_ms": (artifact_auth_1600_ms * 100.0).round() / 100.0,
            "media_library_list_20x200_ms": (media_library_list_20x200_ms * 100.0).round() / 100.0,
            "download_journal_1000_ms": (download_journal_1000_ms * 100.0).round() / 100.0,
            "mcp_catalog_validate_100_ms": (mcp_catalog_validate_100_ms * 100.0).round() / 100.0,
        })
    );
}
