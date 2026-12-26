use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};

use omniget_core::core::peer::tls::is_private_ip;

use crate::error::{LinkError, Result};
use crate::proto::DEFAULT_PORT;
use crate::says;

const MAX_NICS: usize = 16;
const ELSEWHERE: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

const MADE_UP: [&str; 24] = [
    "bridge1",
    "vmnet",
    "vnic",
    "vboxnet",
    "utun",
    "tun",
    "tap",
    "wg",
    "docker",
    "br-",
    "veth",
    "virbr",
    "lxc",
    "lxd",
    "podman",
    "cni",
    "flannel",
    "zt",
    "virtualbox",
    "vmware",
    "hyper-v",
    "openvpn",
    "wireguard",
    "zerotier",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nic {
    pub name: String,
    pub ip: Ipv4Addr,
    pub broadcast: Ipv4Addr,
    pub mac: Option<[u8; 6]>,
}

pub fn on_lan(ip: IpAddr) -> bool {
    is_private_ip(ip) && !overlay(ip)
}

fn overlay(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 100 && (64..128).contains(&o[1])
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => overlay(IpAddr::V4(v4)),
            None => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        },
    }
}

fn broadcast_of(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let host = u32::MAX.checked_shr(u32::from(prefix)).unwrap_or(0);
    Ipv4Addr::from(u32::from(ip) | host)
}

pub fn nics() -> Vec<Nic> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut found: Vec<Nic> = Vec::new();
    for (name, data) in networks.list() {
        let mac = Some(data.mac_address().0).filter(|m| m.iter().any(|b| *b != 0));
        for net in data.ip_networks() {
            let IpAddr::V4(ip) = net.addr else { continue };
            if ip.is_loopback() || !on_lan(net.addr) || found.iter().any(|n| n.ip == ip) {
                continue;
            }
            found.push(Nic {
                name: name.clone(),
                ip,
                broadcast: broadcast_of(ip, net.prefix),
                mac,
            });
        }
    }
    found.sort_by_key(|n| (n.ip.is_link_local(), n.ip));
    found.truncate(MAX_NICS);
    found
}

impl Nic {
    pub fn real(&self) -> bool {
        !made_up(&self.name)
    }
}

fn made_up(name: &str) -> bool {
    let name = name.to_lowercase();
    MADE_UP.iter().any(|m| name.starts_with(m)) || name.contains("host-only")
}

fn main_address() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((ELSEWHERE, 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

fn worth_showing(nics: &[Nic], main: Option<Ipv4Addr>) -> Vec<&Nic> {
    let mut real: Vec<&Nic> = nics.iter().filter(|n| n.real()).collect();
    real.sort_by_key(|n| Some(n.ip) != main);
    if real.is_empty() {
        real = nics.iter().filter(|n| Some(n.ip) == main).collect();
    }
    if real.is_empty() {
        real = nics.iter().collect();
    }
    real
}

pub fn my_addresses() -> Vec<String> {
    worth_showing(&nics(), main_address())
        .iter()
        .map(|n| n.ip.to_string())
        .collect()
}

pub fn my_macs() -> Vec<String> {
    worth_showing(&nics(), main_address())
        .iter()
        .filter_map(|n| n.mac.as_ref().map(mac_text))
        .collect()
}

pub fn mac_text(mac: &[u8; 6]) -> String {
    mac.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

pub fn mac_from(text: &str) -> Option<[u8; 6]> {
    let bytes: Vec<u8> = text
        .split([':', '-'])
        .map(|part| (part.len() == 2).then(|| u8::from_str_radix(part, 16).ok())?)
        .collect::<Option<_>>()?;
    bytes.try_into().ok()
}

pub fn wake(macs: &[String]) -> Result<()> {
    let targets: Vec<[u8; 6]> = macs.iter().filter_map(|m| mac_from(m)).collect();
    if targets.is_empty() {
        return Err(LinkError::NotFound(says::CARD_UNKNOWN.into()));
    }
    let socket = std::net::UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let mut to = vec![Ipv4Addr::BROADCAST];
    to.extend(nics().into_iter().map(|n| n.broadcast));
    let mut sent = false;
    for mac in targets {
        let packet = magic(mac);
        for ip in &to {
            for port in [9, 7] {
                sent |= socket
                    .send_to(&packet, SocketAddrV4::new(*ip, port))
                    .is_ok();
            }
        }
    }
    sent.then_some(())
        .ok_or_else(|| LinkError::Io(crate::says::NO_WAKE.into()))
}

fn magic(mac: [u8; 6]) -> Vec<u8> {
    let mut packet = vec![0xFF; 6];
    for _ in 0..16 {
        packet.extend_from_slice(&mac);
    }
    packet
}

pub fn parse_address(raw: &str) -> Result<Vec<SocketAddr>> {
    let text = raw.trim().trim_end_matches('/');
    let text = text.rsplit("://").next().unwrap_or(text);
    if text.is_empty() || text.len() > 253 || text.contains(char::is_whitespace) {
        return Err(LinkError::Invalid(says::ADDRESS.into()));
    }
    let with_port = match text.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => {
            text.to_string()
        }
        _ => format!("{text}:{DEFAULT_PORT}"),
    };
    let found: Vec<SocketAddr> = with_port
        .to_socket_addrs()
        .map_err(|_| LinkError::Unreachable(format!("{text} was not found on this network")))?
        .filter(SocketAddr::is_ipv4)
        .collect();
    let lan: Vec<SocketAddr> = found.iter().copied().filter(|a| on_lan(a.ip())).collect();
    if lan.is_empty() {
        return Err(LinkError::NotPrivate(text.to_string()));
    }
    Ok(lan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_local_network_counts() {
        for ip in [
            "127.0.0.1",
            "192.168.0.20",
            "10.0.0.4",
            "172.20.1.1",
            "169.254.3.4",
        ] {
            assert!(on_lan(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.100.1.1", "172.32.0.1", "fd7a:115c:a1e0::1"] {
            assert!(!on_lan(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn broadcast_follows_the_prefix() {
        let ip = Ipv4Addr::new(192, 168, 1, 7);
        assert_eq!(broadcast_of(ip, 24), Ipv4Addr::new(192, 168, 1, 255));
        assert_eq!(broadcast_of(ip, 22), Ipv4Addr::new(192, 168, 3, 255));
        assert_eq!(broadcast_of(ip, 32), ip);
    }

    #[test]
    fn adapters_of_virtual_machines_stay_out_of_sight() {
        let nic = |name: &str, last: u8| Nic {
            name: name.into(),
            ip: Ipv4Addr::new(192, 168, last, 2),
            broadcast: Ipv4Addr::new(192, 168, last, 255),
            mac: None,
        };
        let shown = |nics: &[Nic], main: Option<u8>| -> Vec<u8> {
            worth_showing(nics, main.map(|m| Ipv4Addr::new(192, 168, m, 2)))
                .iter()
                .map(|n| n.ip.octets()[2])
                .collect()
        };
        let mac = [nic("bridge100", 1), nic("en0", 2), nic("en7", 3)];
        assert_eq!(shown(&mac, Some(3)), [3, 2]);
        assert_eq!(shown(&mac, None), [2, 3]);
        assert_eq!(shown(&mac, Some(1)), [2, 3]);
        let windows = [
            nic("vEthernet (WSL)", 4),
            nic("VMware Network Adapter VMnet8", 5),
            nic("Wi-Fi", 6),
        ];
        assert_eq!(shown(&windows, Some(6)), [6]);
        let switched = [nic("vEthernet (WSL)", 4), nic("vEthernet (LAN)", 7)];
        assert_eq!(shown(&switched, Some(7)), [7]);
        assert_eq!(shown(&switched, None), [4, 7]);
        assert!(shown(&[], None).is_empty());
    }

    #[test]
    fn the_wake_packet_repeats_the_card_sixteen_times() {
        let mac = mac_from("a4:83:E7-01:02:03").unwrap();
        assert_eq!(mac_text(&mac), "a4:83:e7:01:02:03");
        let packet = magic(mac);
        assert_eq!(packet.len(), 102);
        assert_eq!(&packet[..6], &[0xFF; 6]);
        assert_eq!(&packet[96..], &mac);
        assert!(mac_from("a4:83:e7").is_none());
        assert!(mac_from("a4:83:e7:01:02:zz").is_none());
        assert!(wake(&["nonsense".into()]).is_err());
    }

    #[test]
    fn typed_addresses_get_the_default_port_and_must_be_local() {
        assert_eq!(
            parse_address(" 192.168.1.9 ").unwrap(),
            vec!["192.168.1.9:47742".parse().unwrap()]
        );
        assert_eq!(
            parse_address("https://192.168.1.9:5000/").unwrap(),
            vec!["192.168.1.9:5000".parse().unwrap()]
        );
        assert!(matches!(
            parse_address("8.8.8.8"),
            Err(LinkError::NotPrivate(_))
        ));
        assert!(parse_address("").is_err());
        assert!(parse_address("a b").is_err());
    }
}
