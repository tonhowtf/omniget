use serde::{Deserialize, Serialize};
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

const SMALLEST_DISK: u64 = 1 << 30;
const MAX_DISKS: usize = 26;
const INTERNAL: [&str; 3] = ["/System/", "/boot", "/snap/"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub name: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub system: String,
    pub user: String,
    pub processor: String,
    pub cores: u32,
    pub memory: u64,
    pub memory_free: u64,
    pub disks: Vec<Disk>,
    pub on_since_ms: i64,
    pub addresses: Vec<String>,
}

pub fn system() -> String {
    System::long_os_version().unwrap_or_default()
}

pub fn user() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default()
}

pub fn this_computer() -> About {
    let machine = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    );
    let mut disks = Vec::new();
    for disk in Disks::new_with_refreshed_list().list() {
        let found = Disk {
            name: disk.mount_point().display().to_string(),
            total: disk.total_space(),
            free: disk.available_space(),
        };
        let internal = INTERNAL.iter().any(|own| found.name.starts_with(own));
        let shown = found.total >= SMALLEST_DISK && !internal && !disks.contains(&found);
        if shown && disks.len() < MAX_DISKS {
            disks.push(found);
        }
    }
    About {
        system: system(),
        user: user(),
        processor: machine
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim().to_string())
            .unwrap_or_default(),
        cores: machine.cpus().len() as u32,
        memory: machine.total_memory(),
        memory_free: machine.available_memory(),
        disks,
        on_since_ms: i64::try_from(System::boot_time()).unwrap_or(0) * 1000,
        addresses: crate::net::my_addresses(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_describes_itself() {
        let about = this_computer();
        assert!(about.cores > 0);
        assert!(about.memory > 0 && about.memory_free <= about.memory);
        assert!(about.on_since_ms > 0);
        for disk in &about.disks {
            assert!(disk.free <= disk.total, "{disk:?}");
        }
    }
}
