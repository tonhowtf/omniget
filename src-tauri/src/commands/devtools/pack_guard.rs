use std::path::{Path, PathBuf};

use omniget_devtools::devtools::pack::keeps_secrets;
use serde_json::{json, Value};

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Open,
    Ask(PathBuf),
}

pub(crate) fn refused(code: &str, message: String, next_step: &str) -> String {
    let detail = json!({ "message": message, "retryable": false, "next_step": next_step });
    format!("{code}: {detail}")
}

pub(crate) fn inside(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .any(|root| path.starts_with(root))
}

pub(crate) fn real_target(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if at.symlink_metadata().is_ok() {
            let mut real = std::fs::canonicalize(at).ok()?;
            real.extend(missing.iter().rev());
            return Some(real);
        }
        missing.push(at.file_name()?);
        at = at.parent()?;
    }
}

pub fn check(a: &mut Value, open: &[PathBuf], writable: &[PathBuf]) -> Result<Verdict, String> {
    let Some(path) = a["path"].as_str().map(PathBuf::from) else {
        return Ok(Verdict::Open);
    };
    let Ok(real) = std::fs::canonicalize(&path) else {
        return Err(refused(
            "READ_FAILED",
            format!("cannot read {}", path.display()),
            "check that the path exists and is readable",
        ));
    };
    if keeps_secrets(&real) {
        return Err(refused(
            "PRIVATE_FOLDER",
            format!(
                "{} keeps passwords or keys and is never packed",
                path.display()
            ),
            "choose a project folder; nothing was read",
        ));
    }
    if let Some(output) = a["output"].as_str().map(PathBuf::from) {
        let target = real_target(&output).filter(|t| inside(t, writable));
        let Some(target) = target else {
            return Err(refused(
                "OUTPUT_NOT_ALLOWED",
                format!("{} is outside the folders a pack can be saved in", output.display()),
                "omit output to get a new file in the temp folder, or choose a path inside the OmniGet download folder",
            ));
        };
        a["output"] = json!(target.to_string_lossy());
    }
    a["path"] = json!(real.to_string_lossy());
    Ok(if inside(&real, open) {
        Verdict::Open
    } else {
        Verdict::Ask(real)
    })
}

pub fn world_folders() -> Vec<PathBuf> {
    let store = crate::canvas::doc::host().store().clone();
    let mut folders = Vec::new();
    for summary in store.workspaces() {
        let ws = summary.workspace;
        folders.extend(ws.working_directory.map(PathBuf::from));
        folders.extend(
            ws.floors
                .into_iter()
                .filter_map(|f| f.path)
                .map(PathBuf::from),
        );
    }
    folders.retain(|f| f.is_absolute());
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(dir: &tempfile::TempDir) -> PathBuf {
        std::fs::canonicalize(dir.path()).unwrap()
    }

    #[test]
    fn a_folder_open_in_the_world_is_packed_without_a_question() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("src");
        std::fs::create_dir(&sub).unwrap();
        let mut a = json!({ "op": "plan", "path": sub });
        let open = [dir.path().to_path_buf()];
        assert_eq!(check(&mut a, &open, &[]), Ok(Verdict::Open));
    }

    #[test]
    fn any_other_folder_waits_for_the_owner() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let open = [dir.path().to_path_buf()];
        let mut a = json!({ "op": "plan", "path": other.path() });
        assert_eq!(check(&mut a, &open, &[]), Ok(Verdict::Ask(real(&other))));
        let mut up = json!({ "op": "plan", "path": dir.path().join("..") });
        assert!(matches!(check(&mut up, &open, &[]), Ok(Verdict::Ask(_))));
    }

    #[test]
    fn folders_of_keys_are_refused_even_when_open_in_the_world() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = dir.path().join(".ssh");
        std::fs::create_dir(&ssh).unwrap();
        let open = [dir.path().to_path_buf()];
        let error = check(&mut json!({ "op": "plan", "path": ssh }), &open, &[]).unwrap_err();
        assert!(error.starts_with("PRIVATE_FOLDER"));
        #[cfg(unix)]
        {
            let link = dir.path().join("notes");
            std::os::unix::fs::symlink(&ssh, &link).unwrap();
            let error = check(&mut json!({ "op": "plan", "path": link }), &open, &[]).unwrap_err();
            assert!(error.starts_with("PRIVATE_FOLDER"));
        }
    }

    #[test]
    fn a_build_only_writes_inside_the_allowed_folders() {
        let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let open = [dir.path().to_path_buf()];
        let writable = [out.path().to_path_buf()];
        let ask = |output: PathBuf| {
            let mut a = json!({ "op": "build", "path": dir.path(), "output": output });
            check(&mut a, &open, &writable).map(|_| a["output"].as_str().unwrap().to_string())
        };
        let kept = ask(out.path().join("new/pack.txt")).unwrap();
        assert_eq!(PathBuf::from(kept), real(&out).join("new/pack.txt"));
        for bad in [
            dir.path().join("pack.txt"),
            out.path().join("../pack.txt"),
            out.path().join("missing/../../pack.txt"),
            PathBuf::from("pack.txt"),
        ] {
            let error = ask(bad.clone()).unwrap_err();
            assert!(error.starts_with("OUTPUT_NOT_ALLOWED"), "{}", bad.display());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), out.path().join("door")).unwrap();
            assert!(ask(out.path().join("door/pack.txt")).is_err());
        }
    }
}
