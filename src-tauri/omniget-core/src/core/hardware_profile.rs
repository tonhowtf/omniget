use std::path::Path;
use std::sync::OnceLock;

use sysinfo::{DiskKind, Disks, MemoryRefreshKind, RefreshKind, System};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageKind {
    Ssd,
    Hdd,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareProfile {
    pub total_ram_gib: u64,
    pub cpu_cores: usize,
    pub default_storage: StorageKind,
}

const MIB: usize = 1024 * 1024;
const KIB: usize = 1024;

pub fn write_buffer_bytes_for(storage: StorageKind, total_ram_gib: u64) -> usize {
    match storage {
        StorageKind::Hdd => {
            if total_ram_gib >= 8 {
                2 * MIB
            } else {
                512 * KIB
            }
        }
        StorageKind::Ssd => {
            if total_ram_gib >= 16 {
                MIB
            } else {
                256 * KIB
            }
        }
        StorageKind::Unknown => 256 * KIB,
    }
}

pub fn connection_budget_for(storage: StorageKind, total_ram_gib: u64) -> u32 {
    match storage {
        StorageKind::Hdd => 10,
        StorageKind::Ssd if total_ram_gib >= 16 => 24,
        StorageKind::Ssd => 16,
        StorageKind::Unknown => 24,
    }
}

fn map_disk_kind(kind: DiskKind) -> StorageKind {
    match kind {
        DiskKind::SSD => StorageKind::Ssd,
        DiskKind::HDD => StorageKind::Hdd,
        DiskKind::Unknown(_) => StorageKind::Unknown,
    }
}

pub fn storage_kind_for_path(path: &Path) -> StorageKind {
    let disks = Disks::new_with_refreshed_list();
    let mut best: Option<(usize, StorageKind)> = None;
    for disk in disks.list() {
        let mount = disk.mount_point();
        if path.starts_with(mount) {
            let len = mount.as_os_str().len();
            if best.is_none_or(|(best_len, _)| len > best_len) {
                best = Some((len, map_disk_kind(disk.kind())));
            }
        }
    }
    best.map(|(_, k)| k).unwrap_or(StorageKind::Unknown)
}

pub fn detect() -> HardwareProfile {
    static PROFILE: OnceLock<HardwareProfile> = OnceLock::new();
    *PROFILE.get_or_init(|| {
        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        let total_ram_gib = sys.total_memory() / (1024 * 1024 * 1024);
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        let default_storage = crate::core::paths::app_data_dir()
            .map(|p| storage_kind_for_path(&p))
            .unwrap_or(StorageKind::Unknown);
        HardwareProfile {
            total_ram_gib,
            cpu_cores,
            default_storage,
        }
    })
}

pub fn write_buffer_bytes_for_path(path: &Path) -> usize {
    let profile = detect();
    let storage = storage_kind_for_path(path);
    let effective = if storage == StorageKind::Unknown {
        profile.default_storage
    } else {
        storage
    };
    write_buffer_bytes_for(effective, profile.total_ram_gib)
}

pub fn global_connection_budget() -> u32 {
    let profile = detect();
    connection_budget_for(profile.default_storage, profile.total_ram_gib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_ram_ssd_uses_1mib_buffer_and_24_connections() {
        assert_eq!(write_buffer_bytes_for(StorageKind::Ssd, 24), 1024 * 1024);
        assert_eq!(connection_budget_for(StorageKind::Ssd, 24), 24);
    }

    #[test]
    fn low_ram_ssd_bounds_memory_and_connections() {
        assert_eq!(write_buffer_bytes_for(StorageKind::Ssd, 8), 256 * 1024);
        assert_eq!(connection_budget_for(StorageKind::Ssd, 8), 16);
    }

    #[test]
    fn hdd_uses_large_sequential_buffer_and_low_concurrency() {
        assert_eq!(
            write_buffer_bytes_for(StorageKind::Hdd, 16),
            2 * 1024 * 1024
        );
        assert_eq!(connection_budget_for(StorageKind::Hdd, 16), 10);
    }
}
