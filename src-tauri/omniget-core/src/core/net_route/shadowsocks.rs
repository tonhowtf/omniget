use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{AeadInOut, KeyInit};
use aes_gcm::{Aes128Gcm, Aes256Gcm};
use anyhow::{anyhow, bail, Context};
use chacha20poly1305::ChaCha20Poly1305;
use rand::RngExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};

use super::route::Route;
use super::tunnel::{socks_addr, Target};

const TAG: usize = 16;
const PIPE: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Algo {
    Aes128,
    Aes256,
    Chacha,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Flavor {
    Aead,
    Ss2022,
}

#[derive(Clone, Copy, Debug)]
struct Method {
    algo: Algo,
    flavor: Flavor,
    key_len: usize,
}

fn method(name: &str) -> anyhow::Result<Method> {
    let (algo, flavor, key_len) = match name {
        "aes-128-gcm" => (Algo::Aes128, Flavor::Aead, 16),
        "aes-256-gcm" => (Algo::Aes256, Flavor::Aead, 32),
        "chacha20-ietf-poly1305" | "chacha20-poly1305" => (Algo::Chacha, Flavor::Aead, 32),
        "2022-blake3-aes-128-gcm" => (Algo::Aes128, Flavor::Ss2022, 16),
        "2022-blake3-aes-256-gcm" => (Algo::Aes256, Flavor::Ss2022, 32),
        "2022-blake3-chacha20-poly1305" => (Algo::Chacha, Flavor::Ss2022, 32),
        other => bail!("Shadowsocks cipher {other} is not supported (use an AEAD or 2022 cipher)"),
    };
    Ok(Method {
        algo,
        flavor,
        key_len,
    })
}

pub fn supported(cipher: &str) -> bool {
    method(cipher).is_ok()
}

enum Aead {
    A128(Box<Aes128Gcm>),
    A256(Box<Aes256Gcm>),
    Chacha(Box<ChaCha20Poly1305>),
}

struct Cipher {
    aead: Aead,
    nonce: [u8; 12],
}

impl Cipher {
    fn new(algo: Algo, key: &[u8]) -> anyhow::Result<Self> {
        let aead = match algo {
            Algo::Aes128 => Aead::A128(Box::new(
                Aes128Gcm::new_from_slice(key).map_err(|_| anyhow!("key"))?,
            )),
            Algo::Aes256 => Aead::A256(Box::new(
                Aes256Gcm::new_from_slice(key).map_err(|_| anyhow!("key"))?,
            )),
            Algo::Chacha => Aead::Chacha(Box::new(
                ChaCha20Poly1305::new_from_slice(key).map_err(|_| anyhow!("key"))?,
            )),
        };
        Ok(Self {
            aead,
            nonce: [0; 12],
        })
    }

    fn bump(&mut self) {
        for b in self.nonce.iter_mut() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                break;
            }
        }
    }

    fn seal(&mut self, data: &[u8], out: &mut Vec<u8>) -> anyhow::Result<()> {
        let mut buf = data.to_vec();
        let nonce = (&self.nonce).into();
        let data = buf.as_mut_slice().into();
        let tag = match &self.aead {
            Aead::A128(c) => c.encrypt_inout_detached(nonce, &[], data),
            Aead::A256(c) => c.encrypt_inout_detached(nonce, &[], data),
            Aead::Chacha(c) => c.encrypt_inout_detached(nonce, &[], data),
        }
        .map_err(|_| anyhow!("encrypt"))?;
        self.bump();
        out.extend_from_slice(&buf);
        out.extend_from_slice(&tag);
        Ok(())
    }

    fn open(&mut self, sealed: &mut [u8]) -> anyhow::Result<usize> {
        let (data, tag) = sealed
            .split_last_chunk_mut::<TAG>()
            .ok_or_else(|| anyhow!("short chunk"))?;
        let len = data.len();
        let nonce = (&self.nonce).into();
        let tag = (&*tag).into();
        let data = data.into();
        match &self.aead {
            Aead::A128(c) => c.decrypt_inout_detached(nonce, &[], data, tag),
            Aead::A256(c) => c.decrypt_inout_detached(nonce, &[], data, tag),
            Aead::Chacha(c) => c.decrypt_inout_detached(nonce, &[], data, tag),
        }
        .map_err(|_| anyhow!("Shadowsocks decryption failed: wrong password or cipher"))?;
        self.bump();
        Ok(len)
    }
}

fn evp_bytes_to_key(password: &[u8], key_len: usize) -> Vec<u8> {
    use md5::{Digest, Md5};
    let mut key = Vec::with_capacity(key_len + 16);
    let mut prev: Vec<u8> = Vec::new();
    while key.len() < key_len {
        let mut h = Md5::new();
        h.update(&prev);
        h.update(password);
        prev = h.finalize().to_vec();
        key.extend_from_slice(&prev);
    }
    key.truncate(key_len);
    key
}

fn session_key(m: Method, master: &[u8], salt: &[u8]) -> anyhow::Result<Vec<u8>> {
    match m.flavor {
        Flavor::Aead => {
            let hk = hkdf::Hkdf::<sha1::Sha1>::new(Some(salt), master);
            let mut okm = vec![0u8; m.key_len];
            hk.expand(b"ss-subkey", &mut okm)
                .map_err(|_| anyhow!("hkdf"))?;
            Ok(okm)
        }
        Flavor::Ss2022 => {
            let mut material = Vec::with_capacity(master.len() + salt.len());
            material.extend_from_slice(master);
            material.extend_from_slice(salt);
            let k = blake3::derive_key("shadowsocks 2022 session subkey", &material);
            Ok(k[..m.key_len].to_vec())
        }
    }
}

fn master_key(m: Method, password: &str) -> anyhow::Result<Vec<u8>> {
    match m.flavor {
        Flavor::Aead => Ok(evp_bytes_to_key(password.as_bytes(), m.key_len)),
        Flavor::Ss2022 => {
            use base64::Engine;
            let psk = password.rsplit(':').next().unwrap_or(password);
            let key = base64::engine::general_purpose::STANDARD
                .decode(psk.trim())
                .context("SS2022 password must be a base64 key")?;
            anyhow::ensure!(
                key.len() == m.key_len,
                "SS2022 key has the wrong length for this cipher"
            );
            Ok(key)
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn connect<S>(server: S, route: &Route, target: &Target) -> anyhow::Result<DuplexStream>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let password = route.required_password()?;
    let m = method(route.cipher.as_deref().unwrap_or(""))?;
    let master = master_key(m, password)?;
    let mut salt = vec![0u8; m.key_len];
    rand::rng().fill(&mut salt[..]);
    let mut enc = Cipher::new(m.algo, &session_key(m, &master, &salt)?)?;

    let addr = socks_addr(target);
    let mut first = salt.clone();
    match m.flavor {
        Flavor::Aead => {
            let len = (addr.len() as u16).to_be_bytes();
            enc.seal(&len, &mut first)?;
            enc.seal(&addr, &mut first)?;
        }
        Flavor::Ss2022 => {
            let pad_len: u16 = rand::rng().random_range(16..=256);
            let mut var = addr.clone();
            var.extend_from_slice(&pad_len.to_be_bytes());
            var.extend(std::iter::repeat_n(0u8, pad_len as usize));
            let mut fixed = vec![0u8];
            fixed.extend_from_slice(&now_secs().to_be_bytes());
            fixed.extend_from_slice(&(var.len() as u16).to_be_bytes());
            enc.seal(&fixed, &mut first)?;
            enc.seal(&var, &mut first)?;
        }
    }

    let (mut srv_r, mut srv_w) = tokio::io::split(server);
    srv_w
        .write_all(&first)
        .await
        .context("Shadowsocks handshake")?;
    let (ours, theirs) = tokio::io::duplex(PIPE);
    let (mut app_r, mut app_w) = tokio::io::split(theirs);

    let max_chunk = if m.flavor == Flavor::Ss2022 {
        0xffff
    } else {
        0x3fff
    };
    tokio::spawn(async move {
        let mut buf = vec![0u8; max_chunk];
        loop {
            let n = match app_r.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut out = Vec::with_capacity(n + 2 * TAG + 2);
            if enc.seal(&(n as u16).to_be_bytes(), &mut out).is_err()
                || enc.seal(&buf[..n], &mut out).is_err()
            {
                break;
            }
            if srv_w.write_all(&out).await.is_err() {
                break;
            }
        }
        let _ = srv_w.shutdown().await;
    });

    let request_salt = salt;
    tokio::spawn(async move {
        let res: anyhow::Result<()> = async {
            let mut srv_salt = vec![0u8; m.key_len];
            srv_r.read_exact(&mut srv_salt).await?;
            let mut dec = Cipher::new(m.algo, &session_key(m, &master, &srv_salt)?)?;
            if m.flavor == Flavor::Ss2022 {
                let mut fixed = vec![0u8; 1 + 8 + m.key_len + 2 + TAG];
                srv_r.read_exact(&mut fixed).await?;
                let n = dec.open(&mut fixed)?;
                let fixed = &fixed[..n];
                anyhow::ensure!(fixed[0] == 1, "SS2022 bad response type");
                anyhow::ensure!(
                    &fixed[9..9 + m.key_len] == request_salt.as_slice(),
                    "SS2022 salt mismatch"
                );
                let len =
                    u16::from_be_bytes([fixed[9 + m.key_len], fixed[10 + m.key_len]]) as usize;
                let mut body = vec![0u8; len + TAG];
                srv_r.read_exact(&mut body).await?;
                let n = dec.open(&mut body)?;
                app_w.write_all(&body[..n]).await?;
            }
            loop {
                let mut lenb = [0u8; 2 + TAG];
                if srv_r.read_exact(&mut lenb).await.is_err() {
                    break;
                }
                dec.open(&mut lenb)?;
                let len = u16::from_be_bytes([lenb[0], lenb[1]]) as usize;
                let mut body = vec![0u8; len + TAG];
                srv_r.read_exact(&mut body).await?;
                let n = dec.open(&mut body)?;
                app_w.write_all(&body[..n]).await?;
            }
            Ok(())
        }
        .await;
        if let Err(e) = res {
            tracing::debug!("[tg-net] shadowsocks read ended: {e}");
        }
        let _ = app_w.shutdown().await;
    });

    Ok(ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evp_matches_reference() {
        let k = evp_bytes_to_key(b"foobar", 32);
        assert_eq!(hex::encode(&k[..16]), "3858f62230ac3c915f300c664312c63f");
    }

    #[test]
    fn legacy_key_derivation_matches_fixed_bytes() {
        let method = method("aes-256-gcm").unwrap();
        let master = master_key(method, "foobar").unwrap();
        assert_eq!(
            hex::encode(&master),
            "3858f62230ac3c915f300c664312c63f568378529614d22ddb49237d2f60bfdf"
        );
        let session = session_key(method, &master, &[7; 32]).unwrap();
        assert_eq!(
            hex::encode(session),
            "12c15d5c5da58c7347fa413467573c5a217af99ed86867e0be2eebab8f6acf26"
        );
    }

    #[test]
    fn aead_matches_fixed_ciphertexts_and_tags() {
        // Zero key, nonce and plaintext, empty AAD. Reference bytes from OpenSSL.
        for (algo, key_len, expected) in [
            (
                Algo::Aes128,
                16,
                "0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf",
            ),
            (
                Algo::Aes256,
                32,
                "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919",
            ),
            (
                Algo::Chacha,
                32,
                "9f07e7be5551387a98ba977c732d080dc34a88047320f52aa2c6683ef8084d2f",
            ),
        ] {
            let key = [0u8; 32];
            let mut enc = Cipher::new(algo, &key[..key_len]).unwrap();
            let mut sealed = Vec::new();
            enc.seal(&[0; 16], &mut sealed).unwrap();
            assert_eq!(hex::encode(&sealed), expected, "{algo:?}");

            let mut dec = Cipher::new(algo, &key[..key_len]).unwrap();
            let mut tampered = sealed.clone();
            tampered[16] ^= 1;
            assert!(dec.open(&mut tampered).is_err());
            assert_eq!(dec.nonce, [0; 12]);
            let n = dec.open(&mut sealed).unwrap();
            assert_eq!(&sealed[..n], &[0; 16]);
        }
    }

    #[test]
    fn nonce_increments_little_endian() {
        let mut c = Cipher::new(Algo::Aes128, &[0u8; 16]).unwrap();
        for _ in 0..256 {
            c.bump();
        }
        assert_eq!(&c.nonce[..2], &[0, 1]);
    }

    #[tokio::test]
    async fn aead_round_trip_against_ourselves() {
        let m = method("chacha20-ietf-poly1305").unwrap();
        let master = master_key(m, "pw").unwrap();
        let salt = [7u8; 32];
        let key = session_key(m, &master, &salt).unwrap();
        let mut enc = Cipher::new(m.algo, &key).unwrap();
        let mut out = Vec::new();
        enc.seal(&5u16.to_be_bytes(), &mut out).unwrap();
        enc.seal(b"hello", &mut out).unwrap();
        let mut dec = Cipher::new(m.algo, &key).unwrap();
        let (a, b) = out.split_at_mut(2 + TAG);
        dec.open(a).unwrap();
        let n = dec.open(b).unwrap();
        assert_eq!(&b[..n], b"hello");
    }
}
