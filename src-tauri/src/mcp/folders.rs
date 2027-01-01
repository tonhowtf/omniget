//! Where a tool may write or read when the caller names the path: the OmniGet download folder and
//! the folders granted to that connection. App data, keys and saved credentials stay out.

use super::policy::Principal;
use crate::commands::devtools::pack_guard::{inside, real_target, refused};
use omniget_core::core::clitools::exec::strip_verbatim;
use omniget_devtools::devtools::pack::keeps_secrets;
use omniget_devtools::transfer::paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const PRIVATE_EXTENSIONS: &[&str] = &[
    "pem", "key", "ppk", "p12", "pfx", "jks", "keystore", "kdbx", "kdb",
];
const PRIVATE_NAMES: &[&str] = &[
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".git-credentials",
    ".htpasswd",
    "credentials",
    "credentials.json",
    "cookies.txt",
    "cookies.sqlite",
    "cookies",
    "login data",
    "logins.json",
    "key3.db",
    "key4.db",
];
const SUBTITLES: &str = "media_subtitle_translate";
const PRIVATE_PREFIXES: &[&str] = &[".env", "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];

#[derive(Debug, Clone, Default)]
pub struct Folders {
    granted: Vec<PathBuf>,
    temp: Option<PathBuf>,
    data: Option<PathBuf>,
}

fn private_name(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // WHY: Windows drops the dots and spaces at the end of a name when it opens the file.
    let name = name.trim_end_matches(['.', ' ']);
    let extension = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    PRIVATE_NAMES.contains(&name)
        || PRIVATE_EXTENSIONS.contains(&extension.as_str())
        || PRIVATE_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// The argument of `name` that holds a local path, and whether the temp folder is open to it.
pub fn chosen(name: &str) -> Option<(&'static str, bool)> {
    Some(match name {
        "transfer_get" => ("saveTo", false),
        "transfer_put" => ("localPath", false),
        "dev_http" => ("saveBodyTo", true),
        "dev_crawl" => ("output", true),
        "research_call" => ("saveTo", true),
        SUBTITLES => ("output_path", false),
        n if n.ends_with("_audience_export") => ("path", false),
        _ => return None,
    })
}

impl Folders {
    pub fn of(app: &tauri::AppHandle, p: &Principal) -> Result<Self, String> {
        let mut granted = super::artifacts::granted_folders(p)?;
        granted.push(
            crate::storage::config::load_settings(app)
                .download
                .default_output_dir,
        );
        Ok(Self {
            granted,
            temp: Some(std::env::temp_dir()),
            data: omniget_core::core::paths::app_data_dir(),
        })
    }

    fn private(&self, real: &Path) -> bool {
        let Some(data) = self.data.as_ref().and_then(|d| d.canonicalize().ok()) else {
            return keeps_secrets(real) || private_name(real);
        };
        // WHY: A portable install may keep its download folder inside the data folder.
        let own_folder = || {
            self.granted
                .iter()
                .filter_map(|g| g.canonicalize().ok())
                .any(|g| g != data && g.starts_with(&data) && real.starts_with(&g))
        };
        keeps_secrets(real) || private_name(real) || (real.starts_with(&data) && !own_folder())
    }

    fn allow(&self, raw: &str, key: &str, extra: &[PathBuf]) -> Result<PathBuf, String> {
        let mut open = self.granted.clone();
        open.extend_from_slice(extra);
        let real = real_target(Path::new(raw)).filter(|real| inside(real, &open));
        let Some(real) = real else {
            return Err(refused(
                "FOLDER_NOT_ALLOWED",
                format!("{key} is outside the folders open to this connection"),
                "use a path inside the OmniGet download folder, or ask the person to create a connection with a folder of their choice",
            ));
        };
        if self.private(&real) {
            return Err(refused(
                "PRIVATE_FILE",
                format!("{key} points to app data, keys or saved credentials"),
                "choose another file; nothing was read or written",
            ));
        }
        Ok(strip_verbatim(real))
    }

    fn set(&self, a: &mut Value, key: &str, extra: &[PathBuf]) -> Result<(), String> {
        if let Some(raw) = a[key].as_str().filter(|raw| !raw.trim().is_empty()) {
            let path = self.allow(raw, key, extra)?;
            a[key] = json!(path.to_string_lossy());
        }
        Ok(())
    }

    /// Checks the path the caller chose for `name` and replaces it with the resolved one.
    pub fn guard(&self, name: &str, a: &mut Value) -> Result<(), String> {
        match chosen(name) {
            Some(_) if name == SUBTITLES => self.subtitle(a),
            Some(_) if name == "dev_crawl" && a["op"] == "status" => Ok(()),
            Some((key, true)) => {
                let temp: Vec<PathBuf> = self.temp.iter().cloned().collect();
                self.set(a, key, &temp)
            }
            Some((key, false)) => {
                self.set(a, key, &[])?;
                if name == "transfer_get" {
                    self.name_in_folder(a, key)?;
                }
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// A download into a folder takes the remote name, so the finished path is checked too.
    fn name_in_folder(&self, a: &mut Value, key: &str) -> Result<(), String> {
        let (Some(folder), Some(remote)) = (a[key].as_str(), a["path"].as_str()) else {
            return Ok(());
        };
        let target = paths::normalize(remote)
            .and_then(|remote| paths::local_target(Path::new(folder), &remote))
            .map_err(|e| e.wire())?;
        a[key] = json!(target.to_string_lossy());
        self.set(a, key, &[])
    }

    fn subtitle(&self, a: &mut Value) -> Result<(), String> {
        let is_subtitle = |path: &Path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("srt") || e.eq_ignore_ascii_case("vtt"))
        };
        for key in ["input_path", "output_path"] {
            if a[key].as_str().is_some_and(|p| !is_subtitle(Path::new(p))) {
                return Err(format!("INVALID_ARGUMENT: {key} must end in .srt or .vtt"));
            }
        }
        let Some(input) = a["input_path"]
            .as_str()
            .and_then(|p| real_target(Path::new(p)))
        else {
            return Err("INVALID_ARGUMENT: input_path must be an absolute path".into());
        };
        let beside: Vec<PathBuf> = input.parent().map(Path::to_path_buf).into_iter().collect();
        self.set(a, "input_path", &beside)?;
        self.set(a, "output_path", &beside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place {
        _dir: tempfile::TempDir,
        root: PathBuf,
        folders: Folders,
    }

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = strip_verbatim(dir.path().canonicalize().unwrap());
        for name in ["downloads", "temp", "data", "other"] {
            std::fs::create_dir(root.join(name)).unwrap();
        }
        Place {
            folders: Folders {
                granted: vec![root.join("downloads")],
                temp: Some(root.join("temp")),
                data: Some(root.join("data")),
            },
            root,
            _dir: dir,
        }
    }

    fn outcome(place: &Place, name: &str, key: &str, path: &str) -> Result<PathBuf, String> {
        let mut a = json!({ key: place.root.join(path) });
        place
            .folders
            .guard(name, &mut a)
            .map(|()| PathBuf::from(a[key].as_str().unwrap()))
    }

    const CHOSEN: &[(&str, &str)] = &[
        ("transfer_get", "saveTo"),
        ("transfer_put", "localPath"),
        ("dev_http", "saveBodyTo"),
        ("dev_crawl", "output"),
        ("research_call", "saveTo"),
        ("x_audience_export", "path"),
        ("gh_audience_export", "path"),
    ];

    #[test]
    fn a_chosen_path_stays_inside_the_open_folders() {
        let place = place();
        for (name, key) in CHOSEN {
            let kept = outcome(&place, name, key, "downloads/new/file.csv").unwrap();
            assert_eq!(kept, place.root.join("downloads/new/file.csv"), "{name}");
            for bad in [
                "other/file.csv",
                "file.csv",
                "downloads/../other/file.csv",
                "downloads/missing/../../file.csv",
                "data/file.csv",
            ] {
                let error = outcome(&place, name, key, bad).unwrap_err();
                assert!(error.starts_with("FOLDER_NOT_ALLOWED"), "{name} {bad}");
            }
            let mut relative = json!({ *key: "file.csv" });
            assert!(place.folders.guard(name, &mut relative).is_err(), "{name}");
        }
        assert!(outcome(&place, "dev_http", "saveBodyTo", "temp/a.bin").is_ok());
        assert!(outcome(&place, "transfer_get", "saveTo", "temp/a.bin").is_err());
        assert!(outcome(&place, "transfer_put", "localPath", "temp/a.bin").is_err());
    }

    #[test]
    fn keys_credentials_and_app_data_stay_out_of_an_open_folder() {
        let mut place = place();
        place.folders.granted.push(place.root.clone());
        std::fs::create_dir(place.root.join("downloads/.ssh")).unwrap();
        for bad in [
            "data/settings.json",
            "downloads/.ssh/config",
            "downloads/id_ed25519",
            "downloads/server.pem",
            "downloads/.env.local",
            "downloads/cookies.txt",
            "downloads/cookies.txt.",
            "downloads/server.pem. .",
        ] {
            for (name, key) in [("transfer_put", "localPath"), ("transfer_get", "saveTo")] {
                let error = outcome(&place, name, key, bad).unwrap_err();
                assert!(error.starts_with("PRIVATE_FILE"), "{name} {bad}: {error}");
            }
        }
        assert!(outcome(&place, "transfer_put", "localPath", "other/a.nro").is_ok());
    }

    #[test]
    fn a_download_into_a_folder_checks_the_remote_name() {
        let place = place();
        let ask = |remote: &str| {
            let mut a = json!({ "saveTo": place.root.join("downloads"), "path": remote });
            let result = place.folders.guard("transfer_get", &mut a);
            result.map(|()| PathBuf::from(a["saveTo"].as_str().unwrap()))
        };
        assert_eq!(ask("/a/b.nro"), Ok(place.root.join("downloads/b.nro")));
        assert_eq!(ask("b.nro"), Ok(place.root.join("downloads/b.nro")));
        for bad in ["/.env", "/a/id_rsa", "keys/server.pem/", "/a/./.npmrc/."] {
            assert!(ask(bad).unwrap_err().starts_with("PRIVATE_FILE"), "{bad}");
        }
        assert!(ask("/a/..").is_err());
    }

    #[test]
    fn a_download_folder_inside_the_data_folder_still_works() {
        let mut place = place();
        place.folders.granted = vec![place.root.join("data/downloads")];
        std::fs::create_dir(place.root.join("data/downloads")).unwrap();
        assert!(outcome(&place, "transfer_get", "saveTo", "data/downloads/a.bin").is_ok());
        assert!(outcome(&place, "transfer_get", "saveTo", "data/a.bin").is_err());
    }

    #[test]
    fn a_translated_subtitle_stays_beside_its_source_or_in_an_open_folder() {
        let place = place();
        std::fs::write(place.root.join("other/film.srt"), "x").unwrap();
        let ask = |output: &str| {
            let mut a = json!({
                "input_path": place.root.join("other/film.srt"),
                "target_lang": "pt",
                "output_path": place.root.join(output),
            });
            place.folders.guard("media_subtitle_translate", &mut a)
        };
        assert_eq!(ask("other/film.pt.srt"), Ok(()));
        assert_eq!(ask("downloads/film.VTT"), Ok(()));
        assert!(ask("data/film.srt").is_err());
        assert!(ask("film.srt").is_err());
        assert!(ask("other/film.pt.cmd").is_err());
        assert!(ask("other/film").is_err());
        let mut source = json!({"input_path": place.root.join("other/notes.txt")});
        assert!(place
            .folders
            .guard("media_subtitle_translate", &mut source)
            .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_lead_out_of_an_open_folder() {
        let place = place();
        std::os::unix::fs::symlink(place.root.join("other"), place.root.join("downloads/door"))
            .unwrap();
        assert!(outcome(&place, "transfer_get", "saveTo", "downloads/door/a.bin").is_err());
    }
}
