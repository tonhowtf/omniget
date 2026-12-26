use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

const FROM_ONE_ADDRESS: usize = 32;
const TOGETHER: usize = 96;
const STRANGERS: usize = 64;

#[derive(Default)]
pub struct Lobby {
    waiting: Mutex<HashMap<IpAddr, usize>>,
}

pub struct Seat {
    lobby: Arc<Lobby>,
    from: IpAddr,
}

impl Lobby {
    pub fn sit(self: &Arc<Self>, from: IpAddr) -> Option<Seat> {
        self.within(from, TOGETHER)
    }

    // WHY: strangers never fill the room, so a computer this one knows can still come in.
    pub fn sit_stranger(self: &Arc<Self>, from: IpAddr) -> Option<Seat> {
        self.within(from, STRANGERS)
    }

    fn within(self: &Arc<Self>, from: IpAddr, room: usize) -> Option<Seat> {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let here = waiting.get(&from).copied().unwrap_or(0);
        if here >= FROM_ONE_ADDRESS || waiting.values().sum::<usize>() >= room {
            return None;
        }
        waiting.insert(from, here + 1);
        Some(Seat {
            lobby: self.clone(),
            from,
        })
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut waiting = self.lobby.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(here) = waiting.get_mut(&self.from) {
            *here -= 1;
            if *here == 0 {
                waiting.remove(&self.from);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_address_cannot_take_every_seat() {
        let lobby = Arc::new(Lobby::default());
        let ip = |last: u8| IpAddr::from([192, 168, 0, last]);
        let mut crowd: Vec<_> = (0..FROM_ONE_ADDRESS)
            .map(|_| lobby.sit(ip(1)).unwrap())
            .collect();
        assert!(lobby.sit(ip(1)).is_none());
        let other = lobby.sit(ip(2)).unwrap();
        crowd.pop();
        assert!(lobby.sit(ip(1)).is_some());
        drop((crowd, other));
        assert!(lobby.waiting.lock().unwrap().is_empty());
        let everyone: Vec<_> = (0..=u8::MAX).filter_map(|n| lobby.sit(ip(n))).collect();
        assert_eq!(everyone.len(), TOGETHER);
    }

    #[test]
    fn strangers_leave_room_for_known_computers() {
        let lobby = Arc::new(Lobby::default());
        let crowd: Vec<_> = (0..=u8::MAX)
            .filter_map(|n| lobby.sit_stranger([10, 0, 0, n].into()))
            .collect();
        assert_eq!(crowd.len(), STRANGERS);
        assert!(lobby.sit([10, 0, 1, 1].into()).is_some());
    }
}
