use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfinedPathError {
    #[error("invalid root: {0}")]
    InvalidRoot(String),
    #[error("outside root: {0}")]
    OutsideRoot(String),
}

#[derive(Debug, Clone)]
pub struct ConfinedRoot {
    canonical_root: PathBuf,
}

impl ConfinedRoot {
    pub fn new(root: &Path) -> Result<Self, ConfinedPathError> {
        let canonical_root = std::fs::canonicalize(root)
            .map_err(|e| ConfinedPathError::InvalidRoot(format!("{}: {e}", root.display())))?;
        if !canonical_root.is_dir() {
            return Err(ConfinedPathError::InvalidRoot(root.display().to_string()));
        }
        Ok(Self { canonical_root })
    }

    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.canonical_root
    }

    pub fn join(&self, raw: &str) -> Result<PathBuf, ConfinedPathError> {
        let trimmed = raw.trim();
        let candidate = Path::new(trimmed);
        let rel = candidate
            .strip_prefix(&self.canonical_root)
            .unwrap_or(candidate);
        if rel.is_absolute() {
            return Err(ConfinedPathError::OutsideRoot(trimmed.to_string()));
        }
        let mut out = self.canonical_root.clone();
        for comp in rel.components() {
            match comp {
                Component::Normal(c) => out.push(c),
                Component::CurDir => {}
                _ => return Err(ConfinedPathError::OutsideRoot(trimmed.to_string())),
            }
        }
        let mut probe = out.as_path();
        loop {
            match std::fs::symlink_metadata(probe) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    probe = probe
                        .parent()
                        .filter(|p| p.starts_with(&self.canonical_root))
                        .ok_or_else(|| ConfinedPathError::OutsideRoot(trimmed.to_string()))?;
                }
                Err(_) => return Err(ConfinedPathError::OutsideRoot(trimmed.to_string())),
            }
        }
        let real_ancestor = std::fs::canonicalize(probe)
            .map_err(|_| ConfinedPathError::OutsideRoot(trimmed.to_string()))?;
        if !real_ancestor.starts_with(&self.canonical_root) {
            return Err(ConfinedPathError::OutsideRoot(trimmed.to_string()));
        }
        let suffix = out
            .strip_prefix(probe)
            .map_err(|_| ConfinedPathError::OutsideRoot(trimmed.to_string()))?;
        if suffix.as_os_str().is_empty() {
            return Ok(real_ancestor);
        }
        let resolved = real_ancestor.join(suffix);
        Ok(resolved)
    }

    pub fn contains(&self, candidate: &Path) -> bool {
        let Ok(real) = std::fs::canonicalize(candidate) else {
            return false;
        };
        real.starts_with(&self.canonical_root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_valid_relative_and_nonexistent_leaf_inside_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = ConfinedRoot::new(tmp.path()).unwrap();
        let p = root.join("sub/new_file.txt").unwrap();
        assert!(p.starts_with(root.root()));
    }

    #[test]
    fn rejects_parent_traversal_and_absolute_paths_outside_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = ConfinedRoot::new(tmp.path()).unwrap();
        assert!(root.join("../escape.txt").is_err());
        assert!(root.join("a/../../escape.txt").is_err());
        assert!(root.join("/etc/passwd").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape_for_existing_and_nonexistent_leaf() {
        use std::os::unix::fs::symlink;
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "topsecret").unwrap();
        symlink(outside.path(), ws.path().join("link_out")).unwrap();

        let root = ConfinedRoot::new(ws.path()).unwrap();
        assert!(root.join("link_out/secret.txt").is_err());
        assert!(root.join("link_out/nested/brand_new.txt").is_err());
        assert!(!root.contains(&ws.path().join("link_out/secret.txt")));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_dangling_symlink_leaf_and_directory_ancestor() {
        use std::os::unix::fs::symlink;
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        symlink(
            outside.path().join("does_not_exist.txt"),
            ws.path().join("dangling_leaf"),
        )
        .unwrap();
        symlink(
            outside.path().join("nonexistent_dir"),
            ws.path().join("dangling_dir"),
        )
        .unwrap();

        let root = ConfinedRoot::new(ws.path()).unwrap();
        assert!(root.join("dangling_leaf").is_err());
        assert!(root.join("dangling_dir/child.txt").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn handles_uncanonicalized_symlinked_root() {
        use std::os::unix::fs::symlink;
        let base = tempfile::tempdir().unwrap();
        let real_ws = base.path().join("real");
        std::fs::create_dir_all(&real_ws).unwrap();
        let alias = base.path().join("alias");
        symlink(&real_ws, &alias).unwrap();

        let root = ConfinedRoot::new(&alias).unwrap();
        let joined = root.join("sub/file.txt").unwrap();
        assert!(joined.starts_with(root.root()));
    }
}
