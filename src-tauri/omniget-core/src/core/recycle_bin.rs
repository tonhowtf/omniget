// WHY: The Windows shell needs STA, but a reused worker can already be in MTA.
#[cfg(any(windows, test))]
fn isolated_trash<T: Send>(
    operation: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("omniget-recycle".into())
            .spawn_scoped(scope, operation)
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "Recycle Bin operation failed".to_string())?
    })
}

fn trash_operation<T: Send>(
    operation: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
    #[cfg(windows)]
    {
        isolated_trash(operation)
    }
    #[cfg(not(windows))]
    {
        operation()
    }
}

pub fn move_to_trash(path: &std::path::Path) -> Result<(), String> {
    trash_operation(|| trash::delete(path).map_err(|e| e.to_string()))
}

pub fn move_all_to_trash(paths: &[std::path::PathBuf]) -> Result<(), String> {
    trash_operation(|| trash::delete_all(paths).map_err(|e| e.to_string()))
}

#[cfg(any(
    windows,
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
))]
pub fn restore(originals: &[std::path::PathBuf]) -> Result<usize, String> {
    trash_operation(|| {
        let items = trash::os_limited::list().map_err(|e| e.to_string())?;
        let wanted: Vec<_> = items
            .into_iter()
            .filter(|item| originals.contains(&item.original_path()))
            .collect();
        if wanted.is_empty() {
            return Err("not in the Trash anymore".into());
        }
        let n = wanted.len();
        trash::os_limited::restore_all(wanted).map_err(|e| e.to_string())?;
        Ok(n)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_uses_a_fresh_thread_even_if_the_caller_has_an_incompatible_apartment() {
        thread_local! { static MTA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        MTA.set(true);
        let result = isolated_trash(|| {
            assert!(!MTA.get(), "CoInitializeEx: 0x80010106");
            Ok("recycled")
        });
        assert_eq!(result.as_deref(), Ok("recycled"));
        assert!(MTA.get());
    }

    #[test]
    fn trash_preserves_file_errors_and_reports_worker_failures() {
        let denied = isolated_trash::<()>(|| Err("access denied".into()));
        assert_eq!(denied, Err("access denied".into()));
        let crash = isolated_trash::<()>(|| panic!("mock COM failure"));
        assert!(crash.is_err());
    }

    #[test]
    fn only_windows_runs_trash_operations_on_a_separate_thread() {
        let caller = std::thread::current().id();
        let worker = trash_operation(|| Ok(std::thread::current().id())).unwrap();
        assert_eq!(caller != worker, cfg!(windows));
    }
}
