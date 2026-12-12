use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use aes::cipher::{block_padding::Pkcs7, BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

pub const AI_KEYS: &str = "ai_keys";

pub const SECRETS_DIR_ENV: &str = "OMNIGET_SECRETS_DIR";

const STORE_FILE: &str = "secrets.bin";
const KEY_FILE: &str = "secrets.key";
pub const IV_LEN: usize = 16;
const MAC_LEN: usize = 32;

type Enc = cbc::Encryptor<aes::Aes256>;
type Dec = cbc::Decryptor<aes::Aes256>;
type HmacSha256 = Hmac<Sha256>;

pub trait SecretStore: Send + Sync {
    fn get(&self, namespace: &str, account: &str) -> Result<Option<String>, String>;
    fn set(&self, namespace: &str, account: &str, value: &str) -> Result<(), String>;
    fn delete(&self, namespace: &str, account: &str) -> Result<(), String>;
}

static STORE: OnceLock<Arc<dyn SecretStore>> = OnceLock::new();

pub fn install(store: Arc<dyn SecretStore>) {
    let _ = STORE.set(store);
}

pub fn installed() -> Option<Arc<dyn SecretStore>> {
    STORE.get().cloned()
}

pub fn get(namespace: &str, account: &str) -> Result<Option<String>, String> {
    match installed() {
        Some(store) => store.get(namespace, account),
        None => FileSecretStore::default_store().get(namespace, account),
    }
}

pub fn set(namespace: &str, account: &str, value: &str) -> Result<(), String> {
    match installed() {
        Some(store) => store.set(namespace, account, value),
        None => FileSecretStore::default_store().set(namespace, account, value),
    }
}

pub fn delete(namespace: &str, account: &str) -> Result<(), String> {
    match installed() {
        Some(store) => store.delete(namespace, account),
        None => FileSecretStore::default_store().delete(namespace, account),
    }
}

pub fn put_or_delete(namespace: &str, account: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        delete(namespace, account)
    } else {
        set(namespace, account, value)
    }
}

// WHY: Meetings was removed; its credentials (Vexa key, Teams webhook, Microsoft 365 token) can no longer be seen or revoked, so they go at startup. Recordings stay.
pub fn forget_removed_meetings_credentials() {
    let Some(data) = crate::core::paths::app_data_dir() else {
        return;
    };
    let graph = data.join("msgraph.json");
    let prefs = data.join("meetings").join("settings.json");
    if !graph.exists() && !prefs.exists() {
        return;
    }
    for account in ["meetings:vexa", "meetings:teams-webhook"] {
        let _ = delete(AI_KEYS, account);
    }
    let _ = FileSecretStore::default_store().delete("shared", "msgraph:refresh");
    let _ = std::fs::remove_file(graph);
    let _ = std::fs::remove_file(prefs);
}

pub struct FileSecretStore {
    root: PathBuf,
}

impl FileSecretStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn default_store() -> Self {
        Self::new(default_root())
    }

    fn dir(&self, namespace: &str) -> PathBuf {
        self.root.join(namespace)
    }

    fn load(&self, namespace: &str) -> Result<HashMap<String, String>, String> {
        let dir = self.dir(namespace);
        let blob = match std::fs::read(dir.join(STORE_FILE)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(e) => return Err(format!("secrets: could not read the secret store: {}", e)),
        };
        let Some(key) = read_key(&dir, false)? else {
            return Ok(HashMap::new());
        };
        let plain = decrypt_store(&key, &blob)?;
        serde_json::from_slice(&plain)
            .map_err(|e| format!("secrets: the secret store is corrupt: {}", e))
    }

    fn save(&self, namespace: &str, map: &HashMap<String, String>) -> Result<(), String> {
        let dir = self.dir(namespace);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("secrets: could not create the secret store dir: {}", e))?;
        let key = read_key(&dir, true)?
            .ok_or_else(|| "secrets: could not create the store key".to_string())?;
        let plain = serde_json::to_vec(map)
            .map_err(|e| format!("secrets: could not encode the secret store: {}", e))?;
        write_private(&dir.join(STORE_FILE), &encrypt_store(&key, &plain)?)
    }
}

impl SecretStore for FileSecretStore {
    fn get(&self, namespace: &str, account: &str) -> Result<Option<String>, String> {
        Ok(self.load(namespace)?.remove(account))
    }

    fn set(&self, namespace: &str, account: &str, value: &str) -> Result<(), String> {
        let mut map = self.load(namespace)?;
        map.insert(account.to_string(), value.to_string());
        self.save(namespace, &map)
    }

    fn delete(&self, namespace: &str, account: &str) -> Result<(), String> {
        let mut map = self.load(namespace)?;
        if map.remove(account).is_some() {
            self.save(namespace, &map)?;
        }
        Ok(())
    }
}

fn default_root() -> PathBuf {
    if let Some(dir) = std::env::var(SECRETS_DIR_ENV)
        .ok()
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
    {
        return PathBuf::from(dir);
    }
    crate::core::paths::app_data_dir()
        .map(|d| d.join("secrets"))
        .unwrap_or_else(|| std::env::temp_dir().join("omniget-secrets"))
}

fn read_key(dir: &Path, create: bool) -> Result<Option<[u8; 32]>, String> {
    let path = dir.join(KEY_FILE);
    match std::fs::read(&path) {
        Ok(bytes) if bytes.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            Ok(Some(key))
        }
        Ok(_) => Err("secrets: the store key file has the wrong size".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Ok(None);
            }
            let key: [u8; 32] = rand::random();
            write_private(&path, &key)?;
            Ok(Some(key))
        }
        Err(e) => Err(format!("secrets: could not read the store key: {}", e)),
    }
}

pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let io = |e: std::io::Error| format!("secrets: could not write {}: {}", path.display(), e);
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).mode(0o600);
        let mut file = match opts.clone().create_new(true).open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                    .map_err(io)?;
                opts.truncate(true).open(path).map_err(io)?
            }
            Err(e) => return Err(io(e)),
        };
        file.write_all(bytes).map_err(io)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(path, bytes).map_err(io)
    }
}

fn derive(key: &[u8; 32], label: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(key);
    hasher.update(label);
    hasher.finalize().into()
}

fn mac_of(key: &[u8; 32]) -> Result<HmacSha256, String> {
    HmacSha256::new_from_slice(&derive(key, b"mac"))
        .map_err(|_| "secrets: invalid authentication key".to_string())
}

pub fn encrypt_store(key: &[u8; 32], plain: &[u8]) -> Result<Vec<u8>, String> {
    let enc_key = derive(key, b"enc");
    let iv: [u8; IV_LEN] = rand::random();
    let mut buf = vec![0u8; plain.len() + 16];
    buf[..plain.len()].copy_from_slice(plain);
    let ct_len = Enc::new(&enc_key.into(), &iv.into())
        .encrypt_padded::<Pkcs7>(&mut buf, plain.len())
        .map(|ct| ct.len())
        .map_err(|_| "secrets: encryption failed".to_string())?;
    buf.truncate(ct_len);
    let mut out = Vec::with_capacity(IV_LEN + buf.len() + MAC_LEN);
    out.extend_from_slice(&iv);
    out.extend_from_slice(&buf);
    let mut mac = mac_of(key)?;
    mac.update(&out);
    out.extend_from_slice(&mac.finalize().into_bytes());
    Ok(out)
}

pub fn decrypt_store(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < IV_LEN + MAC_LEN {
        return Err("secrets: the secret store is truncated".to_string());
    }
    let (body, tag) = blob.split_at(blob.len() - MAC_LEN);
    let mut mac = mac_of(key)?;
    mac.update(body);
    mac.verify_slice(tag)
        .map_err(|_| "secrets: the secret store failed its integrity check".to_string())?;
    let (iv, ct) = body.split_at(IV_LEN);
    let enc_key = derive(key, b"enc");
    let iv_arr: [u8; IV_LEN] = iv
        .try_into()
        .map_err(|_| "secrets: invalid IV".to_string())?;
    let mut buf = ct.to_vec();
    Dec::new(&enc_key.into(), &iv_arr.into())
        .decrypt_padded::<Pkcs7>(&mut buf)
        .map(|pt| pt.to_vec())
        .map_err(|_| "secrets: the secret store could not be decrypted".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_store_accepts_a_full_block_of_pkcs7_padding() {
        let key = std::array::from_fn(|i| i as u8);
        let plain = br#"{"test":"value"}"#;
        let legacy = hex::decode(concat!(
            "101112131415161718191a1b1c1d1e1f",
            "25f3cd50fe202f4614738ea55ea3e60701ea6f29e5ff1593e9635fdf5233ff46",
            "aa42e1016a53998db240fcf3fcf6c579101594c2e8e49d3cc801e3da7f1c74b3",
        ))
        .unwrap();
        assert_eq!(decrypt_store(&key, &legacy).unwrap(), plain);
        let mut written = encrypt_store(&key, plain).unwrap();
        assert_eq!(written.len(), legacy.len());
        assert_eq!(decrypt_store(&key, &written).unwrap(), plain);
        written[0] ^= 1;
        assert!(decrypt_store(&key, &written).is_err());
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omniget-core-secrets-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_file_store_round_trips_and_keeps_namespaces_apart() {
        let root = temp_dir("roundtrip");
        let store = FileSecretStore::new(&root);

        assert_eq!(store.get(AI_KEYS, "openai:1").unwrap(), None);
        store.set(AI_KEYS, "openai:1", "sk-secret").unwrap();
        store.set("other", "openai:1", "other-secret").unwrap();
        assert_eq!(
            store.get(AI_KEYS, "openai:1").unwrap().as_deref(),
            Some("sk-secret")
        );
        assert_eq!(
            store.get("other", "openai:1").unwrap().as_deref(),
            Some("other-secret")
        );

        let blob = std::fs::read(root.join(AI_KEYS).join(STORE_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&blob).contains("sk-secret"));

        store.delete(AI_KEYS, "openai:1").unwrap();
        assert_eq!(store.get(AI_KEYS, "openai:1").unwrap(), None);
        assert_eq!(
            store.get("other", "openai:1").unwrap().as_deref(),
            Some("other-secret")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tampered_store_fails_its_integrity_check() {
        let key = rand::random();
        let mut blob = encrypt_store(&key, b"{\"a\":\"b\"}").unwrap();
        let n = blob.len();
        blob[n - 1] ^= 0xff;
        assert!(decrypt_store(&key, &blob).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_0600() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_dir("modes");
        let path = root.join("a.bak");
        write_private(&path, b"secret").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {:o}", mode);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"secret2").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {:o}", mode);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn forgets_the_removed_meetings_credentials_but_keeps_recordings() {
        let root = temp_dir("meetings-leftovers");
        let g = crate::core::test_env::exclusive();
        g.set("OMNIGET_DATA_DIR", Some(root.as_os_str()));
        g.set(SECRETS_DIR_ENV, Some(root.join("secrets").as_os_str()));
        let store = FileSecretStore::new(root.join("secrets"));
        store.set(AI_KEYS, "meetings:vexa", "vx").unwrap();
        store.set(AI_KEYS, "openai:1", "sk").unwrap();
        store.set("shared", "msgraph:refresh", "rt").unwrap();
        std::fs::create_dir_all(root.join("meetings").join("m1")).unwrap();
        std::fs::write(root.join("meetings").join("settings.json"), "{}").unwrap();
        std::fs::write(root.join("meetings").join("m1").join("audio.wav"), "x").unwrap();
        std::fs::write(root.join("msgraph.json"), "{}").unwrap();

        forget_removed_meetings_credentials();

        assert_eq!(store.get(AI_KEYS, "meetings:vexa").unwrap(), None);
        assert_eq!(
            store.get(AI_KEYS, "openai:1").unwrap().as_deref(),
            Some("sk")
        );
        assert_eq!(store.get("shared", "msgraph:refresh").unwrap(), None);
        assert!(!root.join("msgraph.json").exists());
        assert!(!root.join("meetings").join("settings.json").exists());
        assert!(root.join("meetings").join("m1").join("audio.wav").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
