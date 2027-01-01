use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpListener, UdpSocket};

use crate::error::{LinkError, Result};
use crate::net::{nics, on_lan};
use crate::proto::{Card, DISCOVERY_PORT};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 43);
const MAGIC: &str = "omniget-link-1";
const MAX_PACKET: usize = 1400;
pub const ONLINE: Duration = Duration::from_secs(9);
const ECHO: Duration = Duration::from_millis(400);
const MAX_SEEN: usize = 256;
const MAX_ROADS: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Beacon {
    magic: String,
    pub card: Card,
    #[serde(default)]
    pub ask: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
}

impl Beacon {
    pub fn new(card: &Card, ask: bool, call: Option<String>) -> Self {
        Self {
            magic: MAGIC.into(),
            card: card.clone(),
            ask,
            call,
        }
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut beacon: Self = serde_json::from_slice(bytes).ok()?;
        if beacon.magic != MAGIC || beacon.call.as_ref().is_some_and(|c| c.len() > 64) {
            return None;
        }
        beacon.card = beacon.card.tidy();
        (beacon.card.pin.len() == 44).then_some(beacon)
    }
}

#[derive(Debug, Clone)]
struct Road {
    addr: SocketAddr,
    radio: SocketAddr,
    at: Instant,
    answered: Option<Instant>,
    called: Option<(String, Instant)>,
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub card: Card,
    pub at: Instant,
    roads: Vec<Road>,
}

impl Seen {
    pub fn online(&self, now: Instant) -> bool {
        now.duration_since(self.at) < ONLINE
    }

    pub fn address(&self, now: Instant) -> Option<IpAddr> {
        self.roads
            .iter()
            .find(|r| now.duration_since(r.at) < ONLINE)
            .or(self.roads.first())
            .map(|r| r.addr.ip())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    pub news: bool,
    pub answer: bool,
    pub call: bool,
}

#[derive(Default)]
pub struct Nearby(HashMap<String, Seen>);

impl Nearby {
    pub fn hear(&mut self, beacon: &Beacon, from: SocketAddr, now: Instant) -> Option<Heard> {
        let pin = &beacon.card.pin;
        if self.0.len() >= MAX_SEEN && !self.0.contains_key(pin) {
            self.0.retain(|_, s| s.online(now));
            if self.0.len() >= MAX_SEEN && !self.make_room(from.ip()) {
                return None;
            }
        }
        let before = self
            .0
            .get(pin)
            .filter(|s| s.online(now))
            .map(|s| (s.card.clone(), s.address(now)));
        let seen = self.0.entry(pin.clone()).or_insert_with(|| Seen {
            card: beacon.card.clone(),
            at: now,
            roads: Vec::new(),
        });
        seen.card.clone_from(&beacon.card);
        seen.at = now;
        let at = match seen.roads.iter().position(|r| r.addr.ip() == from.ip()) {
            Some(at) => at,
            None => {
                if seen.roads.len() >= MAX_ROADS {
                    let quietest = (0..MAX_ROADS).min_by_key(|i| seen.roads[*i].at);
                    seen.roads.remove(quietest.unwrap_or(0));
                }
                seen.roads.push(Road {
                    addr: from,
                    radio: from,
                    at: now,
                    answered: None,
                    called: None,
                });
                seen.roads.len() - 1
            }
        };
        let road = &mut seen.roads[at];
        road.addr = SocketAddr::new(from.ip(), beacon.card.port);
        road.radio = from;
        road.at = now;
        let quiet = |last: Option<Instant>| last.is_none_or(|t| now.duration_since(t) >= ECHO);
        let answer = beacon.ask && quiet(road.answered);
        if answer {
            road.answered = Some(now);
        }
        let call = beacon.call.as_ref().is_some_and(|nonce| {
            road.called
                .as_ref()
                .is_none_or(|(last, at)| last != nonce && quiet(Some(*at)))
        });
        if call {
            road.called = beacon.call.clone().map(|nonce| (nonce, now));
        }
        let news = before != Some((seen.card.clone(), seen.address(now)));
        Some(Heard { news, answer, call })
    }

    // WHY: one device can announce any number of made-up computers, so the address with the most of them gives up a place.
    fn make_room(&mut self, newcomer: IpAddr) -> bool {
        let mut crowd: HashMap<IpAddr, usize> = HashMap::new();
        for road in self.0.values().filter_map(|s| s.roads.first()) {
            *crowd.entry(road.addr.ip()).or_default() += 1;
        }
        let here = crowd.get(&newcomer).copied().unwrap_or(0);
        let Some((loudest, count)) = crowd.into_iter().max_by_key(|(_, count)| *count) else {
            return false;
        };
        if count <= here + 1 {
            return false;
        }
        let oldest = self
            .0
            .iter()
            .filter(|(_, s)| s.roads.first().is_some_and(|r| r.addr.ip() == loudest))
            .min_by_key(|(_, s)| s.at)
            .map(|(pin, _)| pin.clone());
        oldest.is_some_and(|pin| self.0.remove(&pin).is_some())
    }

    pub fn get(&self, pin: &str) -> Option<&Seen> {
        self.0.get(pin)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Seen)> {
        self.0.iter()
    }

    fn roads(&self, pin: &str) -> Vec<&Road> {
        let mut roads: Vec<&Road> = self
            .0
            .get(pin)
            .map_or(Vec::new(), |s| s.roads.iter().collect());
        roads.sort_by_key(|r| std::cmp::Reverse(r.at));
        roads
    }

    pub fn addresses(&self, pin: &str) -> Vec<SocketAddr> {
        self.roads(pin).iter().map(|r| r.addr).collect()
    }

    pub fn radios(&self, pin: &str) -> Vec<SocketAddr> {
        let mut out = Vec::new();
        for road in self.roads(pin) {
            for to in [road.radio, SocketAddr::new(road.radio.ip(), DISCOVERY_PORT)] {
                if !out.contains(&to) {
                    out.push(to);
                }
            }
        }
        out
    }
}

pub struct Radio {
    socket: UdpSocket,
}

impl Radio {
    pub fn open() -> Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_reuse_address(true)?;
        #[cfg(unix)]
        socket.set_reuse_port(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT).into())?;
        let socket = UdpSocket::from_std(socket.into())?;
        socket.set_broadcast(true)?;
        let _ = socket.set_multicast_loop_v4(true);
        let _ = socket.join_multicast_v4(GROUP, Ipv4Addr::UNSPECIFIED);
        for nic in nics() {
            let _ = socket.join_multicast_v4(GROUP, nic.ip);
        }
        Ok(Self { socket })
    }

    pub async fn hear(&self) -> Result<(Beacon, SocketAddr)> {
        let mut buf = [0u8; MAX_PACKET];
        loop {
            match self.socket.recv_from(&mut buf).await {
                Ok((n, from)) => {
                    if !on_lan(from.ip()) {
                        continue;
                    }
                    if let Some(beacon) = Beacon::parse(&buf[..n]) {
                        return Ok((beacon, from));
                    }
                }
                // WHY: Windows reports an ICMP port-unreachable from an earlier send here.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    pub async fn tell(&self, beacon: &Beacon, to: SocketAddr) {
        if let Ok(bytes) = serde_json::to_vec(beacon) {
            let _ = self.socket.send_to(&bytes, to).await;
        }
    }

    pub async fn shout(&self, beacon: &Beacon) -> bool {
        let Ok(bytes) = serde_json::to_vec(beacon) else {
            return false;
        };
        let send = |ip| {
            self.socket
                .send_to(&bytes, SocketAddrV4::new(ip, DISCOVERY_PORT))
        };
        for ip in [GROUP, Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
            let _ = send(ip).await;
        }
        let mut sent = Vec::new();
        for nic in tokio::task::spawn_blocking(nics).await.unwrap_or_default() {
            let done = send(nic.broadcast).await;
            if nic.real() && !nic.ip.is_link_local() {
                sent.push(done);
            }
        }
        kept_out(&sent)
    }
}

// WHY: without the Local Network permission, macOS has no route even to the network it is on.
fn kept_out(sent: &[std::io::Result<usize>]) -> bool {
    let no_route = |e: &std::io::Error| e.kind() == std::io::ErrorKind::HostUnreachable;
    cfg!(target_os = "macos")
        && !sent.is_empty()
        && sent.iter().all(|s| s.as_ref().is_err_and(no_route))
}

pub fn listen(port: u16) -> Result<(TcpListener, u16)> {
    let mut last = None;
    let ports = (port..=port.saturating_add(9)).chain(std::iter::once(0));
    for port in ports {
        match bind(port) {
            Ok(listener) => {
                let port = listener.local_addr()?.port();
                return Ok((listener, port));
            }
            Err(e) => last = Some(e),
        }
    }
    Err(LinkError::Io(format!(
        "no port could be opened: {}",
        last.map(|e| e.to_string()).unwrap_or_default()
    )))
}

fn bind(port: u16) -> std::io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port).into())?;
    socket.listen(64)?;
    TcpListener::from_std(socket.into())
}

pub type SharedRadio = Arc<Radio>;

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card {
        Card {
            pin: "A".repeat(44),
            name: "PC".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            version: "1.0.5".into(),
            port: 47742,
        }
    }

    #[test]
    fn beacons_fit_in_one_packet() {
        let mut card = card();
        card.name = "é".repeat(64);
        let beacon = Beacon::new(&card, true, Some("n".repeat(64)));
        let bytes = serde_json::to_vec(&beacon).unwrap();
        assert!(bytes.len() < MAX_PACKET, "{}", bytes.len());
        let back = Beacon::parse(&bytes).unwrap();
        assert_eq!(back.card, card);
        assert!(back.ask);
    }

    #[test]
    fn only_a_network_that_macos_closed_counts_as_closed() {
        let (no_route, unplugged) = if cfg!(target_os = "macos") {
            (65, 50)
        } else {
            (113, 100)
        };
        let failed = |code| Err(std::io::Error::from_raw_os_error(code));
        let mac = cfg!(target_os = "macos");
        assert_eq!(kept_out(&[failed(no_route), failed(no_route)]), mac);
        assert!(!kept_out(&[failed(no_route), Ok(90)]));
        assert!(!kept_out(&[failed(unplugged)]));
        assert!(!kept_out(&[]));
    }

    #[test]
    fn strange_packets_are_ignored() {
        assert!(Beacon::parse(b"").is_none());
        assert!(Beacon::parse(b"{}").is_none());
        let mut beacon = Beacon::new(&card(), false, None);
        beacon.magic = "other".into();
        assert!(Beacon::parse(&serde_json::to_vec(&beacon).unwrap()).is_none());
        let mut beacon = Beacon::new(&card(), false, None);
        beacon.card.pin = "short".into();
        assert!(Beacon::parse(&serde_json::to_vec(&beacon).unwrap()).is_none());
        let beacon = Beacon::new(&card(), false, Some("n".repeat(65)));
        assert!(Beacon::parse(&serde_json::to_vec(&beacon).unwrap()).is_none());
    }

    #[tokio::test]
    async fn a_busy_port_moves_to_the_next_one() {
        let (_first, port) = listen(0).unwrap();
        let (_second, other) = listen(port).unwrap();
        assert_ne!(port, other);
    }
    fn from(ip: [u8; 4]) -> SocketAddr {
        SocketAddr::from((ip, DISCOVERY_PORT))
    }

    #[test]
    fn every_road_to_a_computer_is_remembered() {
        let (mut nearby, start, card) = (Nearby::default(), Instant::now(), card());
        let (docker, wifi, cable) = ([172, 17, 0, 1], [192, 168, 1, 20], [10, 0, 0, 20]);
        let beacon = Beacon::new(&card, false, None);
        for (i, ip) in [docker, wifi, cable].into_iter().enumerate() {
            let heard = nearby.hear(&beacon, from(ip), start + ECHO * i as u32);
            assert_eq!(heard.unwrap().news, i == 0, "only the first is news");
        }
        let mut dialled = nearby.addresses(&card.pin);
        assert_eq!(dialled.len(), 3);
        assert!(dialled.iter().all(|a| a.port() == card.port));
        dialled.sort();
        assert_eq!(dialled[0].ip(), IpAddr::from(cable));
        assert_eq!(nearby.radios(&card.pin).len(), 3);

        let shown = |nearby: &Nearby, now| nearby.get(&card.pin).unwrap().address(now);
        assert_eq!(shown(&nearby, start + ECHO * 3), Some(docker.into()));
        let later = start + ONLINE + ECHO;
        let heard = nearby.hear(&beacon, from(wifi), later).unwrap();
        assert!(heard.news, "the address on screen changed");
        assert_eq!(shown(&nearby, later), Some(wifi.into()));
        assert!(!nearby.hear(&beacon, from(wifi), later + ECHO).unwrap().news);
        assert_eq!(nearby.addresses(&card.pin)[0].ip(), IpAddr::from(wifi));

        for last in 1..=20 {
            nearby.hear(&beacon, from([10, 1, 1, last]), later + ECHO * 2);
        }
        assert_eq!(nearby.addresses(&card.pin).len(), MAX_ROADS);
    }

    #[test]
    fn made_up_computers_do_not_hide_a_real_one() {
        let (mut nearby, now) = (Nearby::default(), Instant::now());
        let named = |n: usize| Card {
            pin: format!("{n:044}"),
            ..card()
        };
        for n in 0..MAX_SEEN * 2 {
            nearby.hear(
                &Beacon::new(&named(n), false, None),
                from([10, 0, 0, 66]),
                now,
            );
        }
        assert_eq!(nearby.iter().count(), MAX_SEEN);
        let real = named(9_999);
        let heard = nearby.hear(&Beacon::new(&real, false, None), from([10, 0, 0, 7]), now);
        assert!(heard.is_some() && nearby.get(&real.pin).is_some());
        nearby.hear(
            &Beacon::new(&named(5_000), false, None),
            from([10, 0, 0, 66]),
            now,
        );
        assert!(nearby.get(&real.pin).is_some());
        assert_eq!(nearby.iter().count(), MAX_SEEN);
    }

    #[test]
    fn copies_of_a_beacon_are_answered_once_on_each_road() {
        let (mut nearby, now) = (Nearby::default(), Instant::now());
        let beacon = Beacon::new(&card(), true, Some("one".into()));
        let mut hear = |beacon: &Beacon, last: u8, now| {
            let heard = nearby.hear(beacon, from([192, 168, 1, last]), now).unwrap();
            (heard.answer, heard.call)
        };
        assert_eq!(hear(&beacon, 20, now), (true, true));
        assert_eq!(hear(&beacon, 20, now), (false, false));
        assert_eq!(hear(&beacon, 21, now), (true, true));
        assert_eq!(hear(&beacon, 20, now + ECHO), (true, false));
        let other = Beacon::new(&card(), false, Some("two".into()));
        assert_eq!(hear(&other, 20, now + ECHO), (false, true));
        let third = Beacon::new(&card(), false, Some("three".into()));
        assert_eq!(hear(&third, 20, now + ECHO), (false, false));
        assert_eq!(hear(&third, 20, now + ECHO * 2), (false, true));
    }
}
