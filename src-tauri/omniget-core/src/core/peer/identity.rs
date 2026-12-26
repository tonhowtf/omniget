use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};

use super::types::PeerError;

const OID_ED25519: &[u8] = &[0x06, 0x03, 0x2B, 0x65, 0x70];
const OID_CN: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];
const OID_SAN: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x11];
const COMMON_NAME: &[u8] = b"OmniGet Remote";

#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_pkcs8: Vec<u8>,
    pub pin: String,
    pub pin_hex: String,
}

fn der_len(n: usize) -> Vec<u8> {
    if n < 0x80 {
        vec![n as u8]
    } else if n < 0x100 {
        vec![0x81, n as u8]
    } else {
        vec![0x82, (n >> 8) as u8, n as u8]
    }
}

fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    v.extend(der_len(body.len()));
    v.extend_from_slice(body);
    v
}

fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}

fn name(cn: &[u8]) -> Vec<u8> {
    let atv = seq(&[OID_CN.to_vec(), tlv(0x0C, cn)]);
    seq(&[tlv(0x31, &atv)])
}

pub fn spki(public: &[u8]) -> Vec<u8> {
    let mut bits = vec![0u8];
    bits.extend_from_slice(public);
    seq(&[seq(&[OID_ED25519.to_vec()]), tlv(0x03, &bits)])
}

fn pkcs8(seed: &[u8; 32]) -> Vec<u8> {
    seq(&[
        vec![0x02, 0x01, 0x00],
        seq(&[OID_ED25519.to_vec()]),
        tlv(0x04, &tlv(0x04, seed)),
    ])
}

fn random<const N: usize>() -> Result<[u8; N], PeerError> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| PeerError::Io("the system has no random source".into()))?;
    Ok(bytes)
}

fn key_pair(seed: &[u8; 32]) -> Result<Ed25519KeyPair, PeerError> {
    Ed25519KeyPair::from_seed_unchecked(seed).map_err(|e| PeerError::Io(format!("device key: {e}")))
}

fn build_cert(key: &Ed25519KeyPair, cn: &[u8]) -> Result<Vec<u8>, PeerError> {
    let mut serial = random::<16>()?;
    serial[0] = (serial[0] & 0x7F) | 0x01;
    let not_before = (chrono::Utc::now() - chrono::Duration::days(1))
        .format("%y%m%d%H%M%SZ")
        .to_string();
    let validity = seq(&[
        tlv(0x17, not_before.as_bytes()),
        tlv(0x17, b"491231235959Z"),
    ]);
    let san = seq(&[tlv(0x82, b"localhost"), tlv(0x87, &[127, 0, 0, 1])]);
    let ext = seq(&[OID_SAN.to_vec(), tlv(0x04, &san)]);
    let exts = tlv(0xA3, &seq(&[ext]));
    let alg = seq(&[OID_ED25519.to_vec()]);
    let tbs = seq(&[
        vec![0xA0, 0x03, 0x02, 0x01, 0x02],
        tlv(0x02, &serial),
        alg.clone(),
        name(cn),
        validity,
        name(cn),
        spki(key.public_key().as_ref()),
        exts,
    ]);
    let mut bits = vec![0u8];
    bits.extend_from_slice(key.sign(&tbs).as_ref());
    Ok(seq(&[tbs, alg, tlv(0x03, &bits)]))
}

impl Identity {
    pub fn generate() -> Result<([u8; 32], Self), PeerError> {
        let seed = random::<32>()?;
        let cert = build_cert(&key_pair(&seed)?, COMMON_NAME)?;
        Ok((seed, Self::restore(&seed, cert)?))
    }

    pub fn restore(seed: &[u8; 32], cert_der: Vec<u8>) -> Result<Self, PeerError> {
        let digest = Sha256::digest(spki(key_pair(seed)?.public_key().as_ref()));
        Ok(Self {
            cert_der,
            key_pkcs8: pkcs8(seed),
            pin: base64::engine::general_purpose::STANDARD.encode(digest),
            pin_hex: hex::encode(digest),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::peer::tls::pin_of_cert;

    #[test]
    fn the_pin_of_a_certificate_is_the_pin_of_its_key() {
        let (seed, identity) = Identity::generate().unwrap();
        assert_eq!(
            pin_of_cert(&identity.cert_der).as_deref(),
            Some(identity.pin.as_str())
        );
        let again = Identity::restore(&seed, identity.cert_der.clone()).unwrap();
        assert_eq!(again.pin, identity.pin);
        assert_eq!(hex::decode(&identity.pin_hex).unwrap().len(), 32);
    }

    #[test]
    fn a_key_hidden_in_the_name_does_not_borrow_the_pin_of_its_owner() {
        let (_, victim) = Identity::generate().unwrap();
        let seed = random::<32>().unwrap();
        let key = key_pair(&seed).unwrap();
        let victim_spki = {
            let at = victim
                .cert_der
                .windows(12)
                .position(|w| w == &spki(&[0; 32])[..12])
                .unwrap();
            victim.cert_der[at..at + 44].to_vec()
        };
        let forged = build_cert(&key, &victim_spki).unwrap();
        let pin = pin_of_cert(&forged);
        assert_ne!(pin.as_deref(), Some(victim.pin.as_str()));
    }
}
