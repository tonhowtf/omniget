use std::time::Duration;

use omniget_core::core::bootstrap_list::BootstrapList;

const PUBLIC_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.tracker.cl:1337/announce",
    "udp://tracker.openbittorrent.com:6969/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.dler.org:6969/announce",
    "udp://explodie.org:6969/announce",
    "https://tracker.tamersunion.org:443/announce",
    "udp://opentracker.io:6969/announce",
];

const TRACKER_SOURCES: &[&str] = &[
    "https://raw.githubusercontent.com/ngosang/trackerslist/master/trackers_best.txt",
    "https://cf.trackerslist.com/best.txt",
];

const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

fn tracker_list() -> BootstrapList {
    let cache_dir = crate::core::paths::app_data_dir().unwrap_or_else(std::env::temp_dir);
    BootstrapList::new(
        &cache_dir,
        "trackers-cache",
        TRACKER_SOURCES.iter().map(|s| (*s).to_string()).collect(),
        PUBLIC_TRACKERS.iter().map(|s| (*s).to_string()).collect(),
    )
    .with_max_age(CACHE_TTL)
}

pub fn extra_trackers() -> Vec<String> {
    let entries = tracker_list().load_cached_or_bundled();
    if entries.is_empty() {
        PUBLIC_TRACKERS.iter().map(|s| (*s).to_string()).collect()
    } else {
        entries
    }
}

pub async fn extra_trackers_async(client: &reqwest::Client) -> Vec<String> {
    let list = tracker_list();
    let entries = list.get_items(client).await;
    if entries.is_empty() {
        PUBLIC_TRACKERS.iter().map(|s| (*s).to_string()).collect()
    } else {
        entries
    }
}
