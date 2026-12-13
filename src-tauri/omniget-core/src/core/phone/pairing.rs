use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

use super::{ct_eq, random_b64, PhoneError, PAIR_MAX_TRIES, PAIR_TTL_MS};

pub const SPAKE_ID_PHONE: &[u8] = b"omniget phone";
pub const SPAKE_ID_DESKTOP: &[u8] = b"omniget desktop";
pub const ROLE_DESKTOP: &[u8] = b"desktop";
pub const ROLE_PHONE: &[u8] = b"phone";
const TRANSCRIPT_LABEL: &[u8] = b"omniget-pair-v1";
const MAX_SPAKE_MESSAGE: usize = 128;

fn transcript_mac(
    key: &[u8],
    role: &[u8],
    fp: &str,
    msg_phone: &[u8],
    msg_desktop: &[u8],
) -> Option<Hmac<Sha256>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
    for part in [
        TRANSCRIPT_LABEL,
        role,
        fp.as_bytes(),
        msg_phone,
        msg_desktop,
    ] {
        mac.update(&(part.len() as u32).to_be_bytes());
        mac.update(part);
    }
    Some(mac)
}

pub fn confirm(key: &[u8], role: &[u8], fp: &str, msg_phone: &[u8], msg_desktop: &[u8]) -> Vec<u8> {
    transcript_mac(key, role, fp, msg_phone, msg_desktop)
        .map(|m| m.finalize().into_bytes().to_vec())
        .unwrap_or_default()
}

pub fn confirm_matches(
    key: &[u8],
    role: &[u8],
    fp: &str,
    msg_phone: &[u8],
    msg_desktop: &[u8],
    got: &[u8],
) -> bool {
    transcript_mac(key, role, fp, msg_phone, msg_desktop)
        .is_some_and(|m| m.verify_slice(got).is_ok())
}

pub fn random_digits() -> String {
    const LIMIT: u32 = u32::MAX - (u32::MAX % 1_000_000);
    loop {
        let mut buf = [0u8; 4];
        rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
        let v = u32::from_be_bytes(buf);
        if v < LIMIT {
            return format!("{:06}", v % 1_000_000);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairView {
    pub digits: String,
    pub expires_at_ms: i64,
    pub attempts_left: u32,
    pub void: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpakeReply {
    pub session: String,
    pub msg: Vec<u8>,
    pub confirm: Vec<u8>,
}

struct Session {
    id: String,
    key: Vec<u8>,
    fp: String,
    msg_phone: Vec<u8>,
    msg_desktop: Vec<u8>,
}

struct Round {
    qr_code: String,
    digits: String,
    expires_at_ms: i64,
    attempts: u32,
    void: bool,
    sessions: Vec<Session>,
}

impl Round {
    fn left(&self) -> u32 {
        if self.void {
            0
        } else {
            PAIR_MAX_TRIES.saturating_sub(self.attempts)
        }
    }
}

#[derive(Default)]
pub struct Pairing {
    round: Option<Round>,
}

impl Pairing {
    pub fn open(&mut self, now_ms: i64) -> PairView {
        self.open_with(random_b64(24), random_digits(), now_ms)
    }

    pub fn open_with(&mut self, qr_code: String, digits: String, now_ms: i64) -> PairView {
        let round = Round {
            qr_code,
            digits,
            expires_at_ms: now_ms + PAIR_TTL_MS,
            attempts: 0,
            void: false,
            sessions: Vec::new(),
        };
        let view = PairView {
            digits: round.digits.clone(),
            expires_at_ms: round.expires_at_ms,
            attempts_left: round.left(),
            void: false,
        };
        self.round = Some(round);
        view
    }

    pub fn close(&mut self) {
        self.round = None;
    }

    pub fn view(&self, now_ms: i64) -> Option<PairView> {
        self.round
            .as_ref()
            .filter(|r| now_ms < r.expires_at_ms)
            .map(|r| PairView {
                digits: r.digits.clone(),
                expires_at_ms: r.expires_at_ms,
                attempts_left: r.left(),
                void: r.void,
            })
    }

    pub fn qr_code(&self) -> Option<&str> {
        self.round.as_ref().map(|r| r.qr_code.as_str())
    }

    fn live(&mut self, now_ms: i64) -> Result<&mut Round, PhoneError> {
        let round = self.round.as_mut().ok_or(PhoneError::PairClosed)?;
        if now_ms >= round.expires_at_ms {
            round.sessions.clear();
            return Err(PhoneError::PairExpired);
        }
        if round.void {
            return Err(PhoneError::PairVoid);
        }
        Ok(round)
    }

    pub fn claim_qr(&mut self, code: &str, now_ms: i64) -> Result<(), PhoneError> {
        let round = self.live(now_ms)?;
        if ct_eq(round.qr_code.as_bytes(), code.trim().as_bytes()) {
            self.round = None;
            return Ok(());
        }
        round.attempts += 1;
        if round.attempts >= PAIR_MAX_TRIES {
            round.void = true;
            round.sessions.clear();
            return Err(PhoneError::PairVoid);
        }
        Err(PhoneError::PairWrong { left: round.left() })
    }

    pub fn spake_start(
        &mut self,
        msg_phone: &[u8],
        fp: &str,
        now_ms: i64,
    ) -> Result<SpakeReply, PhoneError> {
        let round = self.live(now_ms)?;
        if round.attempts >= PAIR_MAX_TRIES {
            round.void = true;
            round.sessions.clear();
            return Err(PhoneError::PairVoid);
        }
        round.attempts += 1;
        if msg_phone.is_empty() || msg_phone.len() > MAX_SPAKE_MESSAGE {
            return Err(PhoneError::BadRequest("bad pairing message".into()));
        }
        let (state, msg_desktop) = Spake2::<Ed25519Group>::start_b(
            &Password::new(round.digits.as_bytes()),
            &Identity::new(SPAKE_ID_PHONE),
            &Identity::new(SPAKE_ID_DESKTOP),
        );
        let key = state
            .finish(msg_phone)
            .map_err(|_| PhoneError::BadRequest("bad pairing message".into()))?;
        let reply = SpakeReply {
            session: random_b64(16),
            confirm: confirm(&key, ROLE_DESKTOP, fp, msg_phone, &msg_desktop),
            msg: msg_desktop.clone(),
        };
        round.sessions.push(Session {
            id: reply.session.clone(),
            key,
            fp: fp.to_string(),
            msg_phone: msg_phone.to_vec(),
            msg_desktop,
        });
        Ok(reply)
    }

    pub fn spake_finish(
        &mut self,
        session: &str,
        phone_confirm: &[u8],
        now_ms: i64,
    ) -> Result<(), PhoneError> {
        let round = self.live(now_ms)?;
        let Some(at) = round
            .sessions
            .iter()
            .position(|s| ct_eq(s.id.as_bytes(), session.as_bytes()))
        else {
            return Err(PhoneError::PairExpired);
        };
        let s = round.sessions.remove(at);
        if confirm_matches(
            &s.key,
            ROLE_PHONE,
            &s.fp,
            &s.msg_phone,
            &s.msg_desktop,
            phone_confirm,
        ) {
            self.round = None;
            return Ok(());
        }
        if round.attempts >= PAIR_MAX_TRIES && round.sessions.is_empty() {
            round.void = true;
            return Err(PhoneError::PairVoid);
        }
        Err(PhoneError::PairWrong { left: round.left() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "fingerprint-of-the-desktop-certificate";

    #[test]
    fn v1_confirmations_match_both_legacy_roles() {
        let key: Vec<u8> = (0..32).collect();
        for (role, tag) in [
            (
                ROLE_DESKTOP,
                "1b6f6158bff97eacc349f5d7b9c2523bf867291532ce3f80f4d1821fcfb235e3",
            ),
            (
                ROLE_PHONE,
                "a426f08162830f960d3dd2507459886a96f87ee536990308d2da66a84d407d3b",
            ),
        ] {
            let expected = hex::decode(tag).unwrap();
            assert_eq!(confirm(&key, role, FP, b"hello", b"reply"), expected);
            assert!(confirm_matches(
                &key, role, FP, b"hello", b"reply", &expected
            ));
        }
    }

    fn phone_start(digits: &str) -> (Spake2<Ed25519Group>, Vec<u8>) {
        Spake2::<Ed25519Group>::start_a(
            &Password::new(digits.as_bytes()),
            &Identity::new(SPAKE_ID_PHONE),
            &Identity::new(SPAKE_ID_DESKTOP),
        )
    }

    fn opened(now: i64) -> Pairing {
        let mut p = Pairing::default();
        p.open_with("qr-secret".into(), "123456".into(), now);
        p
    }

    #[test]
    fn random_digits_are_six_ascii_digits() {
        for _ in 0..50 {
            let d = random_digits();
            assert_eq!(d.len(), 6);
            assert!(d.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    #[test]
    fn open_generates_a_long_qr_code_apart_from_the_digits() {
        let mut p = Pairing::default();
        let view = p.open(1_000);
        let qr = p.qr_code().unwrap().to_string();
        assert!(crate::core::phone::unb64(&qr).unwrap().len() >= 16);
        assert_ne!(qr, view.digits);
        assert_eq!(view.expires_at_ms, 1_000 + PAIR_TTL_MS);
        assert_eq!(view.attempts_left, PAIR_MAX_TRIES);
    }

    #[test]
    fn qr_claim_without_a_round_is_closed() {
        let mut p = Pairing::default();
        assert_eq!(p.claim_qr("x", 0), Err(PhoneError::PairClosed));
    }

    #[test]
    fn qr_claim_succeeds_once() {
        let mut p = opened(0);
        assert_eq!(p.claim_qr("qr-secret", 10), Ok(()));
        assert_eq!(p.claim_qr("qr-secret", 11), Err(PhoneError::PairClosed));
        assert!(p.view(11).is_none());
    }

    #[test]
    fn qr_claim_expires_after_five_minutes() {
        let mut p = opened(0);
        assert_eq!(
            p.claim_qr("qr-secret", PAIR_TTL_MS),
            Err(PhoneError::PairExpired)
        );
        assert_eq!(
            p.claim_qr("qr-secret", PAIR_TTL_MS + 1),
            Err(PhoneError::PairExpired)
        );
        assert!(p.view(PAIR_TTL_MS + 1).is_none());
        p.close();
        assert_eq!(
            p.claim_qr("qr-secret", PAIR_TTL_MS + 2),
            Err(PhoneError::PairClosed)
        );
    }

    #[test]
    fn wrong_qr_codes_count_down_and_void_the_round() {
        let mut p = opened(0);
        for left in (1..PAIR_MAX_TRIES).rev() {
            assert_eq!(p.claim_qr("nope", 1), Err(PhoneError::PairWrong { left }));
        }
        assert_eq!(p.claim_qr("nope", 1), Err(PhoneError::PairVoid));
        assert_eq!(p.claim_qr("qr-secret", 1), Err(PhoneError::PairVoid));
        let view = p.view(1).unwrap();
        assert_eq!(view.attempts_left, 0);
        assert!(view.void);
    }

    #[test]
    fn spake_pairs_a_phone_that_knows_the_digits() {
        let mut p = opened(0);
        let (state, msg_phone) = phone_start("123456");
        let reply = p.spake_start(&msg_phone, FP, 5).unwrap();
        let key = state.finish(&reply.msg).unwrap();
        assert!(confirm_matches(
            &key,
            ROLE_DESKTOP,
            FP,
            &msg_phone,
            &reply.msg,
            &reply.confirm
        ));
        let mine = confirm(&key, ROLE_PHONE, FP, &msg_phone, &reply.msg);
        assert_eq!(p.spake_finish(&reply.session, &mine, 6), Ok(()));
        assert!(p.view(6).is_none());
        assert_eq!(
            p.spake_finish(&reply.session, &mine, 7),
            Err(PhoneError::PairClosed)
        );
    }

    #[test]
    fn spake_confirmation_is_bound_to_the_certificate_fingerprint() {
        let mut p = opened(0);
        let (state, msg_phone) = phone_start("123456");
        let reply = p.spake_start(&msg_phone, FP, 5).unwrap();
        let key = state.finish(&reply.msg).unwrap();
        assert!(!confirm_matches(
            &key,
            ROLE_DESKTOP,
            "another-certificate",
            &msg_phone,
            &reply.msg,
            &reply.confirm
        ));
        let forged = confirm(
            &key,
            ROLE_PHONE,
            "another-certificate",
            &msg_phone,
            &reply.msg,
        );
        assert_eq!(
            p.spake_finish(&reply.session, &forged, 6),
            Err(PhoneError::PairWrong {
                left: PAIR_MAX_TRIES - 1
            })
        );
    }

    #[test]
    fn spake_with_wrong_digits_fails_both_confirmations() {
        let mut p = opened(0);
        let (state, msg_phone) = phone_start("000000");
        let reply = p.spake_start(&msg_phone, FP, 5).unwrap();
        let key = state.finish(&reply.msg).unwrap();
        assert!(!confirm_matches(
            &key,
            ROLE_DESKTOP,
            FP,
            &msg_phone,
            &reply.msg,
            &reply.confirm
        ));
        let mine = confirm(&key, ROLE_PHONE, FP, &msg_phone, &reply.msg);
        assert_eq!(
            p.spake_finish(&reply.session, &mine, 6),
            Err(PhoneError::PairWrong {
                left: PAIR_MAX_TRIES - 1
            })
        );
        assert_eq!(
            p.spake_finish(&reply.session, &mine, 7),
            Err(PhoneError::PairExpired)
        );
    }

    #[test]
    fn every_spake_start_is_an_attempt_and_the_sixth_voids_the_round() {
        let mut p = opened(0);
        let mut last = None;
        for _ in 0..PAIR_MAX_TRIES {
            let (state, msg_phone) = phone_start("123456");
            let reply = p.spake_start(&msg_phone, FP, 5).unwrap();
            last = Some((state, msg_phone, reply));
        }
        assert_eq!(p.view(5).unwrap().attempts_left, 0);
        let (_, msg) = phone_start("123456");
        assert_eq!(p.spake_start(&msg, FP, 5), Err(PhoneError::PairVoid));
        let (state, msg_phone, reply) = last.unwrap();
        let key = state.finish(&reply.msg).unwrap();
        let mine = confirm(&key, ROLE_PHONE, FP, &msg_phone, &reply.msg);
        assert_eq!(
            p.spake_finish(&reply.session, &mine, 6),
            Err(PhoneError::PairVoid)
        );
        assert_eq!(p.claim_qr("qr-secret", 6), Err(PhoneError::PairVoid));
    }

    #[test]
    fn the_fifth_spake_attempt_can_still_finish() {
        let mut p = opened(0);
        let mut last = None;
        for _ in 0..PAIR_MAX_TRIES {
            let (state, msg_phone) = phone_start("123456");
            let reply = p.spake_start(&msg_phone, FP, 5).unwrap();
            last = Some((state, msg_phone, reply));
        }
        let (state, msg_phone, reply) = last.unwrap();
        let key = state.finish(&reply.msg).unwrap();
        let mine = confirm(&key, ROLE_PHONE, FP, &msg_phone, &reply.msg);
        assert_eq!(p.spake_finish(&reply.session, &mine, 6), Ok(()));
    }

    #[test]
    fn malformed_spake_messages_are_rejected_and_counted() {
        let mut p = opened(0);
        assert!(matches!(
            p.spake_start(b"garbage", FP, 1),
            Err(PhoneError::BadRequest(_))
        ));
        assert!(matches!(
            p.spake_start(&[], FP, 1),
            Err(PhoneError::BadRequest(_))
        ));
        assert_eq!(p.view(1).unwrap().attempts_left, PAIR_MAX_TRIES - 2);
    }

    #[test]
    fn spake_start_respects_expiry_and_closed_rounds() {
        let (_, msg) = phone_start("123456");
        let mut closed = Pairing::default();
        assert_eq!(closed.spake_start(&msg, FP, 0), Err(PhoneError::PairClosed));
        let mut p = opened(0);
        assert_eq!(
            p.spake_start(&msg, FP, PAIR_TTL_MS + 5),
            Err(PhoneError::PairExpired)
        );
    }
}
