use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{json, Value};

use crate::core::palette::store::write_atomic;

pub type BrandFile = Value;

const MAX_BYTES: usize = 32 * 1024 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LoadOutcome {
    pub data: Value,
    pub moved_aside: Option<String>,
}

pub fn dir() -> Option<PathBuf> {
    crate::core::paths::app_data_dir().map(|d| d.join("branding"))
}

pub fn store_path() -> Option<PathBuf> {
    dir().map(|d| d.join("brands.json"))
}

fn no_dir() -> String {
    "The app data folder could not be found, so brands cannot be saved.".to_string()
}

pub fn empty() -> Value {
    json!({"version": 1, "brands": [], "synced": {}, "tombstones": []})
}

fn valid_shape(data: &Value) -> bool {
    data.get("brands").is_some_and(Value::is_array)
}

fn normalize(mut data: Value) -> Value {
    if !data["synced"].is_object() {
        data["synced"] = json!({});
    }
    if !data["tombstones"].is_array() {
        data["tombstones"] = json!([]);
    }
    data["version"] = json!(1);
    data
}

pub fn load_from(path: &Path) -> Result<LoadOutcome, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadOutcome {
                data: empty(),
                moved_aside: None,
            })
        }
        Err(e) => return Err(format!("Saved brands could not be read: {e}.")),
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(data) if valid_shape(&data) => Ok(LoadOutcome {
            data: normalize(data),
            moved_aside: None,
        }),
        _ => {
            let stamp = chrono::Utc::now().timestamp_millis();
            let aside = path.with_file_name(format!("brands.damaged-{stamp}.json"));
            std::fs::rename(path, &aside).map_err(|e| {
                format!("Saved brands are damaged and could not be moved aside: {e}.")
            })?;
            Ok(LoadOutcome {
                data: empty(),
                moved_aside: Some(aside.to_string_lossy().into_owned()),
            })
        }
    }
}

pub fn save_to(path: &Path, data: &Value) -> Result<(), String> {
    if !valid_shape(data) {
        return Err("The brands are not in the expected shape, so nothing was saved.".to_string());
    }
    let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err(
            "The brands are larger than 32 MB, so nothing was saved. Use smaller logo images."
                .to_string(),
        );
    }
    write_atomic(path, &bytes)
}

pub fn load() -> Result<LoadOutcome, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_from(&store_path().ok_or_else(no_dir)?)
}

pub fn save(data: &Value) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save_to(&store_path().ok_or_else(no_dir)?, data)
}

pub fn update_at<T>(
    path: &Path,
    f: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<T, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut data = load_from(path)?.data;
    let out = f(&mut data)?;
    save_to(path, &data)?;
    Ok(out)
}

pub fn update<T>(f: impl FnOnce(&mut Value) -> Result<T, String>) -> Result<T, String> {
    update_at(&store_path().ok_or_else(no_dir)?, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_empty_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("branding").join("brands.json");
        assert_eq!(load_from(&path).unwrap().data, empty());
        update_at(&path, |d| {
            crate::core::branding::brand::upsert(d, &json!({"nome": "Tonho"}))
        })
        .unwrap();
        let back = load_from(&path).unwrap().data;
        assert_eq!(back["brands"][0]["nome"], "Tonho");
    }

    #[test]
    fn failed_update_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brands.json");
        update_at(&path, |d| {
            crate::core::branding::brand::upsert(d, &json!({"nome": "A"}))
        })
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let r: Result<(), String> = update_at(&path, |d| {
            d["brands"] = json!([]);
            Err("nope".to_string())
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn damaged_file_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brands.json");
        std::fs::write(&path, b"{oops").unwrap();
        let out = load_from(&path).unwrap();
        assert_eq!(out.data, empty());
        assert!(Path::new(&out.moved_aside.unwrap()).exists());
    }
}
