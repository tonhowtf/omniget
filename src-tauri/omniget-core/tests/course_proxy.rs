use omniget_core::core::global_dl::{jobs, Node, Source};
use omniget_core::core::http_client::init_proxy;
use omniget_core::models::settings::ProxySettings;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn a_lesson_goes_through_the_proxy_of_the_app() {
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = proxy.local_addr().unwrap().port();
    let asked = tokio::spawn(async move {
        let (mut socket, _) = proxy.accept().await.unwrap();
        let mut buffer = vec![0; 4096];
        let n = socket.read(&mut buffer).await.unwrap();
        let _ = socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .await;
        String::from_utf8_lossy(&buffer[..n]).into_owned()
    });
    init_proxy(ProxySettings {
        enabled: true,
        proxy_type: "http".into(),
        host: "127.0.0.1".into(),
        port,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let lesson = Node {
        id: "l".into(),
        title: "Lesson".into(),
        kind: "lesson".into(),
        source: Some(Source {
            format: "direct".into(),
            url: Some("http://school.invalid/a.mp4".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let course = Node {
        id: "c".into(),
        title: "Course".into(),
        kind: "folder".into(),
        children: vec![lesson],
        ..Default::default()
    };
    jobs::start(course, None, dir.path().into(), None).unwrap();
    let line = tokio::time::timeout(std::time::Duration::from_secs(20), asked)
        .await
        .expect("the proxy was never asked")
        .unwrap();
    assert!(line.contains("school.invalid"), "{line}");
}
