use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ring::hmac;
use serde::Serialize;
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::book::{decode, encode, now_ms, random, stretch, Verifier};
use crate::error::{LinkError, Result};
use crate::proto::{Card, Gate, Permissions};
use crate::says;
use crate::wire::{FrameReader, FrameWriter};

pub const ASK_WAIT: Duration = Duration::from_secs(90);
const TYPE_WAIT: Duration = Duration::from_secs(180);
const STEP: Duration = Duration::from_secs(15);
const TRIES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(600);
const TOTP_STEP: u64 = 30;

fn framed(parts: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for part in parts {
        bytes.extend_from_slice(&(part.len() as u32).to_be_bytes());
        bytes.extend_from_slice(part);
    }
    bytes
}

fn mac(key: &[u8], parts: &[&[u8]]) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), &framed(parts))
}

fn commitment(nonce: &[u8], host: &str, viewer: &str) -> String {
    let tag = mac(
        b"omniget-link commitment",
        &[nonce, host.as_bytes(), viewer.as_bytes()],
    );
    encode(tag.as_ref())
}

fn number(host_nonce: &[u8], viewer_nonce: &[u8], host: &str, viewer: &str) -> String {
    let tag = mac(
        b"omniget-link number",
        &[host_nonce, viewer_nonce, host.as_bytes(), viewer.as_bytes()],
    );
    let mut first = [0u8; 8];
    first.copy_from_slice(&tag.as_ref()[..8]);
    format!("{:06}", u64::from_be_bytes(first) % 1_000_000)
}

fn nonce() -> Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    random(&mut bytes)?;
    Ok(bytes)
}

fn nonce_from(text: &str) -> Result<Vec<u8>> {
    decode(text)
        .ok()
        .filter(|n| n.len() == 32)
        .ok_or_else(|| LinkError::Protocol("invalid nonce".into()))
}

pub async fn agree_as_host(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    host: &str,
    viewer: &str,
    password: bool,
) -> Result<String> {
    let mine = nonce()?;
    writer
        .json(&Gate::Commit {
            hash: commitment(&mine, host, viewer),
            password,
        })
        .await?;
    let theirs = match reader.json_within(STEP).await? {
        Gate::Nonce { nonce } => nonce_from(&nonce)?,
        _ => return Err(LinkError::Protocol("expected a nonce".into())),
    };
    writer
        .json(&Gate::Reveal {
            nonce: encode(&mine),
        })
        .await?;
    Ok(number(&mine, &theirs, host, viewer))
}

async fn agree_as_viewer(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    hash: &str,
    host: &str,
    viewer: &str,
) -> Result<String> {
    let mine = nonce()?;
    writer
        .json(&Gate::Nonce {
            nonce: encode(&mine),
        })
        .await?;
    let theirs = match reader.json_within(STEP).await? {
        Gate::Reveal { nonce } => nonce_from(&nonce)?,
        _ => return Err(LinkError::Protocol("expected the revealed nonce".into())),
    };
    if commitment(&theirs, host, viewer) != hash {
        return Err(LinkError::Protocol(says::NUMBER_CHANGED.into()));
    }
    Ok(number(&theirs, &mine, host, viewer))
}

fn proof(key: &[u8], role: &[u8], viewer_message: &[u8], host_message: &[u8]) -> hmac::Tag {
    mac(key, &[role, viewer_message, host_message])
}

fn proof_matches(
    key: &[u8],
    role: &[u8],
    viewer_message: &[u8],
    host_message: &[u8],
    got: &str,
) -> bool {
    let Ok(got) = decode(got) else { return false };
    let message = framed(&[role, viewer_message, host_message]);
    hmac::verify(&hmac::Key::new(hmac::HMAC_SHA256, key), &message, &got).is_ok()
}

fn exchange_failed<E>(_: E) -> LinkError {
    LinkError::Protocol("the password exchange failed".into())
}

pub struct Codes<'a> {
    pub secret: Option<&'a str>,
    pub used: &'a Mutex<u64>,
    pub attempt: &'a (dyn Fn() -> Result<()> + Send + Sync),
}

pub async fn password_as_host(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    verifier: &Verifier,
    codes: Codes<'_>,
    host: &str,
    viewer: &str,
) -> Result<bool> {
    let (salt, rounds) = verifier.salt();
    let (state, mine) = Spake2::<Ed25519Group>::start_b(
        &Password::new(verifier.key()?),
        &Identity::new(viewer.as_bytes()),
        &Identity::new(host.as_bytes()),
    );
    writer
        .json(&Gate::Exchange {
            salt: salt.to_string(),
            rounds,
            message: encode(&mine),
        })
        .await?;
    let (theirs, their_proof) = match reader.json_within(TYPE_WAIT).await? {
        Gate::Proof { message, proof } => (decode(&message)?, proof),
        _ => return Err(LinkError::Protocol("expected the password proof".into())),
    };
    (codes.attempt)()?;
    let key = state.finish(&theirs).map_err(exchange_failed)?;
    if !proof_matches(&key, b"viewer", &theirs, &mine, &their_proof) {
        return Ok(false);
    }
    writer
        .json(&Gate::Confirmed {
            proof: encode(proof(&key, b"host", &theirs, &mine).as_ref()),
            code_needed: codes.secret.is_some(),
        })
        .await?;
    let Some(secret) = codes.secret else {
        return Ok(true);
    };
    match reader.json_within(TYPE_WAIT).await? {
        Gate::Code { code } => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let mut used = codes.used.lock().unwrap_or_else(|e| e.into_inner());
            Ok(accept_code(secret, &code, now, &mut used))
        }
        _ => Err(LinkError::Protocol("expected the six-digit code".into())),
    }
}

pub fn used_before(saved: u64) -> u64 {
    let now = now_ms().max(0) as u64 / 1000;
    saved.min(now / TOTP_STEP + 1)
}

fn hotp(secret: &[u8], counter: u64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &counter.to_be_bytes());
    let digest = tag.as_ref();
    let at = usize::from(digest[19] & 0x0F);
    let value = u32::from_be_bytes([
        digest[at] & 0x7F,
        digest[at + 1],
        digest[at + 2],
        digest[at + 3],
    ]);
    format!("{:06}", value % 1_000_000)
}

fn accept_code(secret: &str, code: &str, now_secs: u64, used: &mut u64) -> bool {
    let Some(secret) = base32_decode(secret) else {
        return false;
    };
    let typed: String = code.chars().filter(char::is_ascii_digit).collect();
    let current = now_secs / TOTP_STEP;
    for counter in current.saturating_sub(1)..=current + 1 {
        if counter > *used && hotp(&secret, counter) == typed {
            *used = counter;
            return true;
        }
    }
    false
}

pub fn code_matches(secret: &str, code: &str) -> bool {
    accept_code(secret, code, now_ms().max(0) as u64 / 1000, &mut 0)
}

pub fn new_code_secret() -> Result<String> {
    let mut bytes = [0u8; 20];
    random(&mut bytes)?;
    Ok(base32_encode(&bytes))
}

const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(BASE32[((buffer >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(BASE32[((buffer << (5 - bits)) & 31) as usize]));
    }
    out
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|b| *b != b'=' && *b != b' ') {
        let value = BASE32.iter().position(|b| *b == c.to_ascii_uppercase())?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[derive(Default)]
pub struct Guard {
    failures: Mutex<HashMap<String, (u32, Instant)>>,
}

impl Guard {
    const STRANGERS: &'static str = "*";
    const STRANGERS_TRIES: u32 = 20;

    pub fn check(&self, who: &str, known: bool) -> Result<()> {
        self.count(who, known, 0)
    }

    pub fn attempt(&self, who: &str, known: bool) -> Result<()> {
        self.count(who, known, 1)
    }

    fn count(&self, who: &str, known: bool, more: u32) -> Result<()> {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures.retain(|_, (_, at)| at.elapsed() < LOCKOUT);
        let mut counters = vec![(who, TRIES)];
        if !known {
            counters.push((Self::STRANGERS, Self::STRANGERS_TRIES));
        }
        let full = |(who, limit): &(&str, u32)| failures.get(*who).is_some_and(|(n, _)| n >= limit);
        if counters.iter().any(full) {
            return Err(LinkError::Refused(says::TOO_MANY_PASSWORDS.into()));
        }
        if more > 0 {
            for (who, _) in counters {
                let entry = failures
                    .entry(who.to_string())
                    .or_insert((0, Instant::now()));
                entry.0 += more;
                entry.1 = Instant::now();
            }
        }
        Ok(())
    }

    pub fn passed(&self, who: &str, known: bool) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures.remove(who);
        if known {
            return;
        }
        if let Some((count, _)) = failures.get_mut(Self::STRANGERS) {
            *count = count.saturating_sub(1);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Step {
    Asking { number: String, password: bool },
    Password { again: bool },
    Code,
}

pub trait Prompt: Send + Sync {
    fn step(&self, step: Step) -> futures::future::BoxFuture<'_, Option<String>>;
}

pub struct Admitted {
    pub session: String,
    pub grant: Permissions,
    pub info: Box<crate::proto::HostInfo>,
}

pub async fn enter(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    me: &Card,
    host: &Card,
    prompt: &dyn Prompt,
    must_prove: bool,
) -> Result<Admitted> {
    let mut proved = false;
    let mut again = false;
    let mut agreed = false;
    loop {
        match reader.json_within(ASK_WAIT + STEP).await? {
            // WHY: a second number would let someone in the middle try until both screens match.
            Gate::Commit { .. } if agreed => {
                return Err(LinkError::Protocol(says::NUMBER_CHANGED.into()));
            }
            Gate::Commit { hash, password } => {
                agreed = true;
                let number = agree_as_viewer(reader, writer, &hash, &host.pin, &me.pin).await?;
                prompt.step(Step::Asking { number, password }).await;
            }
            Gate::Exchange {
                salt,
                rounds,
                message,
            } => {
                let salt = decode(&salt)?;
                let theirs = decode(&message)?;
                let typed = prompt
                    .step(Step::Password { again })
                    .await
                    .ok_or(LinkError::Closed)?;
                let key = tokio::task::spawn_blocking(move || stretch(&typed, &salt, rounds))
                    .await
                    .map_err(|e| LinkError::Io(e.to_string()))??;
                let (state, mine) = Spake2::<Ed25519Group>::start_a(
                    &Password::new(key),
                    &Identity::new(me.pin.as_bytes()),
                    &Identity::new(host.pin.as_bytes()),
                );
                let shared = state.finish(&theirs).map_err(exchange_failed)?;
                writer
                    .json(&Gate::Proof {
                        message: encode(&mine),
                        proof: encode(proof(&shared, b"viewer", &mine, &theirs).as_ref()),
                    })
                    .await?;
                match reader.json_within(STEP).await? {
                    Gate::Confirmed { proof, code_needed } => {
                        if !proof_matches(&shared, b"host", &mine, &theirs, &proof) {
                            return Err(LinkError::Protocol(says::PASSWORD_UNKNOWN.into()));
                        }
                        proved = true;
                        again = false;
                        if code_needed {
                            let code = prompt.step(Step::Code).await.ok_or(LinkError::Closed)?;
                            writer.json(&Gate::Code { code }).await?;
                        }
                    }
                    Gate::Again => again = true,
                    Gate::Denied { reason } => return Err(LinkError::Refused(reason)),
                    _ => return Err(LinkError::Protocol("unexpected answer".into())),
                }
            }
            Gate::Again => again = true,
            // WHY: whoever answers at a typed address may not be the computer the person meant.
            Gate::Ready { .. } if must_prove && !proved => {
                return Err(LinkError::Protocol(says::PASSWORD_UNKNOWN.into()));
            }
            Gate::Ready {
                session,
                grant,
                info,
            } => {
                return Ok(Admitted {
                    session,
                    grant,
                    info,
                })
            }
            Gate::Denied { reason } => return Err(LinkError::Refused(reason)),
            _ => return Err(LinkError::Protocol("unexpected answer".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_depends_on_both_keys_and_both_nonces() {
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let base = number(&a, &b, "host", "viewer");
        assert_eq!(base.len(), 6);
        assert_eq!(base, number(&a, &b, "host", "viewer"));
        assert_ne!(base, number(&a, &b, "host", "other"));
        assert_ne!(base, number(&a, &b, "other", "viewer"));
        assert_ne!(base, number(&b, &a, "host", "viewer"));
        assert_ne!(
            commitment(&a, "host", "viewer"),
            commitment(&a, "host", "other")
        );
    }

    #[test]
    fn codes_follow_the_standard_and_work_once() {
        let secret = base32_encode(b"12345678901234567890");
        assert_eq!(secret, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32_decode(&secret).unwrap(), b"12345678901234567890");
        assert_eq!(hotp(b"12345678901234567890", 1), "287082");
        let mut used = 0;
        assert!(accept_code(&secret, "287 082", 59, &mut used));
        assert!(!accept_code(&secret, "287082", 59, &mut used));
        assert!(!accept_code(&secret, "000000", 59, &mut used));
        assert!(!accept_code("not base32 !", "287082", 59, &mut 0));
    }

    #[test]
    fn a_new_secret_is_long_and_random() {
        let (a, b) = (new_code_secret().unwrap(), new_code_secret().unwrap());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[test]
    fn guessing_locks_one_key_and_then_every_stranger() {
        let guard = Guard::default();
        for _ in 0..TRIES {
            guard.check("p1", false).unwrap();
            guard.attempt("p1", false).unwrap();
        }
        assert!(guard.check("p1", false).is_err());
        assert!(guard.attempt("p1", false).is_err());
        guard.check("p2", false).unwrap();
        for i in 0..Guard::STRANGERS_TRIES - TRIES {
            guard.attempt(&format!("new-key-{i}"), false).unwrap();
        }
        assert!(guard.attempt("p2", false).is_err());
        guard.attempt("known", true).unwrap();
        guard.passed("known", true);
        assert!(guard.attempt("p2", false).is_err());
    }

    #[test]
    fn a_right_password_gives_the_try_back() {
        let guard = Guard::default();
        for _ in 0..3 * TRIES {
            guard.attempt("me", true).unwrap();
            guard.passed("me", true);
            guard.attempt("new", false).unwrap();
            guard.passed("new", false);
        }
        guard.check("me", true).unwrap();
        guard.check("new", false).unwrap();
    }

    #[tokio::test]
    async fn guesses_held_back_and_sent_together_do_not_pass_the_limit() {
        let secret = "the password of this computer";
        let verifier = Verifier::new(secret).unwrap();
        let guard = std::sync::Arc::new(Guard::default());
        let mut held = Vec::new();
        for _ in 0..2 * TRIES {
            let ((mut hr, mut hw), (mut vr, vw)) = crate::wire::memory_pair();
            let (verifier, guard) = (verifier.clone(), guard.clone());
            guard.check("viewer", true).unwrap();
            let host = tokio::spawn(async move {
                let used = Mutex::new(0);
                let codes = Codes {
                    secret: None,
                    used: &used,
                    attempt: &|| guard.attempt("viewer", true),
                };
                password_as_host(&mut hr, &mut hw, &verifier, codes, "host", "viewer").await
            });
            let message = match vr.json::<Gate>().await.unwrap() {
                Gate::Exchange { message, .. } => decode(&message).unwrap(),
                other => panic!("{other:?}"),
            };
            let (state, mine) = Spake2::<Ed25519Group>::start_a(
                &Password::new(b"a wrong key"),
                &Identity::new(b"viewer"),
                &Identity::new(b"host"),
            );
            let shared = state.finish(&message).unwrap();
            let guess = Gate::Proof {
                message: encode(&mine),
                proof: encode(proof(&shared, b"viewer", &mine, &message).as_ref()),
            };
            held.push((host, vr, vw, guess));
        }
        for (_, _, writer, guess) in &mut held {
            writer.json(guess).await.unwrap();
        }
        let mut looked_at = 0;
        for (host, ..) in held {
            match host.await.unwrap() {
                Ok(passed) => {
                    assert!(!passed);
                    looked_at += 1;
                }
                Err(e) => assert!(matches!(e, LinkError::Refused(_))),
            }
        }
        assert_eq!(looked_at, TRIES);
    }

    #[tokio::test]
    async fn the_number_is_agreed_only_once() {
        struct Quiet;
        impl Prompt for Quiet {
            fn step(&self, _: Step) -> futures::future::BoxFuture<'_, Option<String>> {
                Box::pin(async { None })
            }
        }
        let ((mut hr, mut hw), (mut vr, mut vw)) = crate::wire::memory_pair();
        let card = |pin: &str| Card {
            pin: pin.into(),
            name: pin.into(),
            os: String::new(),
            arch: String::new(),
            version: String::new(),
            port: 0,
        };
        let viewer = tokio::spawn(async move {
            enter(
                &mut vr,
                &mut vw,
                &card("viewer"),
                &card("host"),
                &Quiet,
                false,
            )
            .await
            .map(|_| ())
        });
        agree_as_host(&mut hr, &mut hw, "host", "viewer", false)
            .await
            .unwrap();
        let second = agree_as_host(&mut hr, &mut hw, "host", "viewer", false).await;
        assert!(second.is_err());
        assert!(matches!(
            viewer.await.unwrap(),
            Err(LinkError::Protocol(text)) if text == says::NUMBER_CHANGED
        ));
    }

    #[tokio::test]
    async fn a_host_that_skips_the_password_is_not_believed() {
        struct Quiet;
        impl Prompt for Quiet {
            fn step(&self, _: Step) -> futures::future::BoxFuture<'_, Option<String>> {
                Box::pin(async { None })
            }
        }
        let card = |pin: &str| Card {
            pin: pin.into(),
            name: pin.into(),
            os: String::new(),
            arch: String::new(),
            version: String::new(),
            port: 0,
        };
        for must_prove in [true, false] {
            let ((_hr, mut hw), (mut vr, mut vw)) = crate::wire::memory_pair();
            let ready = Gate::Ready {
                session: "x".into(),
                grant: Permissions::ALL,
                info: Box::new(crate::proto::HostInfo {
                    card: card("host"),
                    user: String::new(),
                    os_version: String::new(),
                    displays: Vec::new(),
                    audio: false,
                    block_input: false,
                    privacy: false,
                    macs: Vec::new(),
                    door: None,
                }),
            };
            hw.json(&ready).await.unwrap();
            let (me, host) = (card("viewer"), card("host"));
            let entered = enter(&mut vr, &mut vw, &me, &host, &Quiet, must_prove).await;
            assert_eq!(entered.is_err(), must_prove);
        }
    }

    #[test]
    fn rounds_from_the_network_have_a_ceiling() {
        assert!(stretch("x", b"salt", 0).is_err());
        assert!(stretch("x", b"salt", 100).is_err());
        assert!(stretch("x", b"salt", u32::MAX).is_err());
    }

    #[test]
    fn a_code_is_not_accepted_again_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.json");
        let secret = "JBSWY3DPEHPK3PXP";
        let now = now_ms() as u64 / 1000;
        let code = hotp(&base32_decode(secret).unwrap(), now / TOTP_STEP);
        let mut used = 0;
        assert!(accept_code(secret, &code, now, &mut used));
        let book = crate::book::Book::open(path.clone());
        book.write(|c| {
            c.used_code = used;
            Ok(())
        })
        .unwrap();
        let mut again = used_before(crate::book::Book::open(path).read(|c| c.used_code));
        assert!(!accept_code(secret, &code, now, &mut again));
        assert!(
            used_before(u64::MAX) <= now / TOTP_STEP + 2,
            "a wrong clock heals itself"
        );
    }
}
