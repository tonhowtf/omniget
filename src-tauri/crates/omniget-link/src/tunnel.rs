use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::{LinkError, Result};
use crate::files::Answer;
use crate::net::on_lan;
use crate::proto::BLOB;
use crate::wire::{FrameReader, FrameWriter};

const CONNECT: Duration = Duration::from_secs(8);
const CHUNK: usize = 64 * 1024;

async fn reach(host: &str, port: u16) -> Result<TcpStream> {
    if host.is_empty() || host.len() > 253 || port == 0 {
        return Err(LinkError::Invalid("a host and a port are required".into()));
    }
    let found: Vec<SocketAddr> = if host == "localhost" {
        vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))]
    } else {
        tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| LinkError::NotFound(format!("{host} was not found")))?
            .filter(|a| on_lan(a.ip()))
            .collect()
    };
    if found.is_empty() {
        return Err(LinkError::NotPrivate(host.to_string()));
    }
    let mut last = String::new();
    for addr in found {
        match tokio::time::timeout(CONNECT, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Ok(Err(e)) => last = e.to_string(),
            Err(_) => last = "no answer".into(),
        }
    }
    Err(LinkError::Unreachable(format!("{host}:{port}: {last}")))
}

pub async fn serve(
    reader: FrameReader,
    mut writer: FrameWriter,
    host: &str,
    port: u16,
) -> Result<()> {
    match reach(host, port).await {
        Ok(stream) => {
            writer.json(&Answer::from(Ok(json!({})))).await?;
            pump(reader, writer, stream).await
        }
        Err(e) => {
            writer.json(&Answer::from(Err(e))).await?;
            writer.close().await;
            Ok(())
        }
    }
}

pub async fn pump(
    mut reader: FrameReader,
    mut writer: FrameWriter,
    stream: TcpStream,
) -> Result<()> {
    let (mut from, mut to) = stream.into_split();
    let out = async move {
        let mut buffer = vec![0u8; CHUNK];
        loop {
            let got = from.read(&mut buffer).await.unwrap_or(0);
            writer.frame(BLOB, &[&buffer[..got]]).await?;
            if got == 0 {
                return Ok::<_, LinkError>(writer);
            }
        }
    };
    let back = async move {
        loop {
            match reader.frame().await? {
                (BLOB, bytes) if bytes.is_empty() => {
                    let _ = to.shutdown().await;
                    return Ok::<_, LinkError>(());
                }
                (BLOB, bytes) => to.write_all(&bytes).await?,
                _ => return Err(LinkError::Protocol("unexpected tunnel message".into())),
            }
        }
    };
    let (mut writer, ()) = tokio::try_join!(out, back)?;
    writer.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::tests::linked;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn bytes_cross_both_ways_and_the_end_is_respected() {
        let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = service.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = service.accept().await.unwrap();
            let mut all = Vec::new();
            s.read_to_end(&mut all).await.unwrap();
            all.reverse();
            s.write_all(&all).await.unwrap();
        });
        let (mut a, b) = linked().await;
        tokio::spawn(serve(b.reader, b.writer, "localhost", port));
        let ok: Answer = a.reader.json().await.unwrap();
        ok.into_result().unwrap();
        let local = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = TcpStream::connect(local.local_addr().unwrap())
            .await
            .unwrap();
        let (inner, _) = local.accept().await.unwrap();
        tokio::spawn(pump(a.reader, a.writer, inner));
        client.write_all(b"abcdef").await.unwrap();
        client.shutdown().await.unwrap();
        let mut back = Vec::new();
        client.read_to_end(&mut back).await.unwrap();
        assert_eq!(back, b"fedcba");
    }

    #[tokio::test]
    async fn tunnels_do_not_leave_the_local_network() {
        assert!(matches!(
            reach("8.8.8.8", 53).await,
            Err(LinkError::NotPrivate(_))
        ));
        assert!(reach("", 53).await.is_err());
        assert!(reach("localhost", 0).await.is_err());
    }
}
