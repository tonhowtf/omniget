use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::watch;

use super::tls::is_private_ip;
use super::types::{DiscoveredPeer, HostAnnounce, PeerError};

pub const DISCOVERY_PORT: u16 = 47741;
const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 40);
const MAGIC_PROBE: &str = "omniget-peer-probe-v1";
const MAGIC_REPLY: &str = "omniget-peer-reply-v1";
const MAX_PACKET: usize = 1024;

#[derive(Serialize, Deserialize)]
struct ProbePacket {
    magic: String,
    nonce: String,
}

#[derive(Serialize, Deserialize)]
struct ReplyPacket {
    magic: String,
    nonce: String,
    hostname: String,
    os: String,
    arch: String,
    port: u16,
    pin: String,
    version: String,
}

fn bind_responder_socket() -> std::io::Result<UdpSocket> {
    let std_sock =
        std::net::UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT))?;
    let _ = std_sock.join_multicast_v4(&MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
    std_sock.set_nonblocking(true)?;
    UdpSocket::from_std(std_sock)
}

pub fn spawn_responder(announce: HostAnnounce, mut stop: watch::Receiver<bool>) {
    tokio::spawn(async move {
        let sock = match bind_responder_socket() {
            Ok(s) => s,
            Err(e) => {
                tracing::debug!("[peer-discovery] responder bind skipped: {e}");
                return;
            }
        };
        let mut buf = [0u8; MAX_PACKET];
        loop {
            tokio::select! {
                _ = stop.changed() => {
                    if *stop.borrow() {
                        break;
                    }
                }
                res = sock.recv_from(&mut buf) => {
                    let Ok((n, from)) = res else {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    };
                    if !is_private_ip(from.ip()) {
                        continue;
                    }
                    let Ok(probe) = serde_json::from_slice::<ProbePacket>(&buf[..n]) else {
                        continue;
                    };
                    if probe.magic != MAGIC_PROBE || probe.nonce.len() > 64 {
                        continue;
                    }
                    let reply = ReplyPacket {
                        magic: MAGIC_REPLY.into(),
                        nonce: probe.nonce,
                        hostname: announce.hostname.clone(),
                        os: announce.os.clone(),
                        arch: announce.arch.clone(),
                        port: announce.port,
                        pin: announce.pin.clone(),
                        version: announce.version.clone(),
                    };
                    if let Ok(bytes) = serde_json::to_vec(&reply) {
                        let _ = sock.send_to(&bytes, from).await;
                    }
                }
            }
        }
    });
}

pub async fn discover_lan(
    timeout_ms: u64,
    ignore_pin: Option<&str>,
) -> Result<Vec<DiscoveredPeer>, PeerError> {
    let wait = Duration::from_millis(timeout_ms.clamp(250, 5000));
    let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .await
        .map_err(|e| PeerError::Transport(format!("discovery bind: {e}")))?;
    let _ = sock.set_broadcast(true);
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let probe = serde_json::to_vec(&ProbePacket {
        magic: MAGIC_PROBE.into(),
        nonce: nonce.clone(),
    })
    .map_err(|e| PeerError::Transport(e.to_string()))?;

    let targets = [
        SocketAddr::V4(SocketAddrV4::new(MULTICAST_ADDR, DISCOVERY_PORT)),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT)),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT)),
    ];
    for t in targets {
        let _ = sock.send_to(&probe, t).await;
    }

    let deadline = tokio::time::Instant::now() + wait;
    let mut found: HashMap<String, DiscoveredPeer> = HashMap::new();
    let mut buf = [0u8; MAX_PACKET];
    while tokio::time::Instant::now() < deadline {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if !is_private_ip(from.ip()) {
                    continue;
                }
                let Ok(rep) = serde_json::from_slice::<ReplyPacket>(&buf[..n]) else {
                    continue;
                };
                if rep.magic != MAGIC_REPLY || rep.nonce != nonce {
                    continue;
                }
                if ignore_pin.is_some_and(|mine| mine == rep.pin) {
                    continue;
                }
                let ip = from.ip();
                let base_url = match ip {
                    IpAddr::V4(v4) => format!("https://{v4}:{}", rep.port),
                    IpAddr::V6(v6) => format!("https://[{v6}]:{}", rep.port),
                };
                found.entry(rep.pin.clone()).or_insert(DiscoveredPeer {
                    hostname: rep.hostname,
                    os: rep.os,
                    arch: rep.arch,
                    ip: ip.to_string(),
                    port: rep.port,
                    base_url,
                    pin: rep.pin,
                    version: rep.version,
                });
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }
    let mut out: Vec<DiscoveredPeer> = found.into_values().collect();
    out.sort_by(|a, b| a.hostname.cmp(&b.hostname));
    Ok(out)
}
