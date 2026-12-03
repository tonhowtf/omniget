use serde_json::{json, Map, Value};

const MAX_ERROR_CHARS: usize = 300;
const BYTES_PER_MB: f64 = 1_000_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Queue,
    Run,
    Pause,
    Done,
    Failed,
}

impl JobState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Run => "run",
            Self::Pause => "pause",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct JobInput {
    pub id: u64,
    pub url: String,
    pub platform: String,
    pub title: String,
    pub state: JobState,
    pub error: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: f64,
    pub thumbnail_url: Option<String>,
    pub format: Option<String>,
    pub audio_only: bool,
    pub duration_seconds: Option<f64>,
    pub merging: bool,
    pub finished_at_ms: Option<u64>,
    pub from: Option<String>,
    pub asset_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct AssetInput {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub source_url: String,
    pub source_site: String,
    pub format: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_secs: Option<f64>,
    pub size_bytes: i64,
    pub tags: Vec<String>,
    pub created_at: i64,
    pub is_live: bool,
    pub exists: bool,
    pub has_thumb: bool,
}

pub fn http_url(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw.trim()).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.to_string())
}

fn host_of(raw: &str) -> String {
    url::Url::parse(raw.trim())
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
        .unwrap_or_default()
}

fn is_path_start(prev: Option<char>, rest: &str) -> bool {
    let boundary = prev.is_none_or(|c| c.is_whitespace() || "\"'`(=[<:,;".contains(c));
    if !boundary {
        return false;
    }
    let mut chars = rest.chars();
    let (a, b, c) = (chars.next(), chars.next(), chars.next());
    match (a, b, c) {
        (Some('/'), Some(n), _) => n.is_alphanumeric() || "._~".contains(n),
        (Some('~'), Some('/' | '\\'), _) => true,
        (Some('\\'), Some('\\'), _) => true,
        (Some(d), Some(':'), Some('\\' | '/')) => d.is_ascii_alphabetic(),
        _ => false,
    }
}

pub fn scrub_paths(text: &str) -> String {
    let mut prev: Option<char> = None;
    let mut cut = text.len();
    for (at, ch) in text.char_indices() {
        let rest = &text[at..];
        let url_slashes = ch == '/' && prev == Some(':') && rest.starts_with("//");
        let file_url = rest
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("file:"));
        if file_url || (!url_slashes && is_path_start(prev, rest)) {
            cut = at;
            break;
        }
        prev = Some(ch);
    }
    let kept = text[..cut].trim_end();
    let mut out: String = kept.chars().take(MAX_ERROR_CHARS).collect();
    if cut < text.len() || kept.chars().count() > MAX_ERROR_CHARS {
        out.push('…');
    }
    out
}

pub fn clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return String::new();
    }
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn megabytes(bytes: f64) -> f64 {
    if bytes.is_finite() && bytes > 0.0 {
        bytes / BYTES_PER_MB
    } else {
        0.0
    }
}

pub fn job_json(job: &JobInput) -> Value {
    let title = scrub_paths(job.title.trim());
    let untitled = title.is_empty() || title == job.url.trim();
    let phase = match job.state {
        JobState::Run if job.merging => "merge",
        JobState::Run => "dl",
        JobState::Done => "done",
        _ => "",
    };
    let mut out = Map::new();
    out.insert("id".into(), json!(job.id));
    out.insert("title".into(), json!(title));
    out.insert("untitled".into(), json!(untitled));
    out.insert("src".into(), json!(host_of(&job.url)));
    out.insert("url".into(), json!(job.url));
    out.insert("plat".into(), json!(job.platform));
    out.insert("eng".into(), json!(""));
    out.insert(
        "fmt".into(),
        json!(job.format.as_deref().unwrap_or_default()),
    );
    out.insert(
        "dur".into(),
        json!(job.duration_seconds.map(clock).unwrap_or_default()),
    );
    out.insert("audio".into(), json!(job.audio_only));
    out.insert("state".into(), json!(job.state.as_str()));
    out.insert("phase".into(), json!(phase));
    out.insert(
        "size".into(),
        json!(megabytes(job.total_bytes.unwrap_or(0) as f64)),
    );
    out.insert("got".into(), json!(megabytes(job.downloaded_bytes as f64)));
    out.insert("speed".into(), json!(megabytes(job.speed_bytes_per_sec)));
    out.insert("merge".into(), json!(0.0));
    if let Some(thumb) = job.thumbnail_url.as_deref().and_then(http_url) {
        out.insert("thumb".into(), json!(thumb));
    }
    if let Some(err) = job.error.as_deref().filter(|e| !e.trim().is_empty()) {
        if job.state == JobState::Failed {
            out.insert("err".into(), json!(scrub_paths(err.trim())));
        }
    }
    if let Some(at) = job.finished_at_ms {
        out.insert("doneAt".into(), json!(at));
    }
    if let Some(from) = job.from.as_deref().filter(|f| !f.is_empty()) {
        out.insert("from".into(), json!(from));
    }
    if let Some(asset) = job.asset_id {
        out.insert("assetId".into(), json!(asset));
    }
    Value::Object(out)
}

pub fn asset_json(asset: &AssetInput) -> Value {
    let page = http_url(&asset.source_url).unwrap_or_default();
    json!({
        "id": asset.id,
        "type": asset.kind,
        "title": scrub_paths(asset.title.trim()),
        "desc": asset.description,
        "url": page,
        "page": page,
        "src": asset.source_site,
        "uploader": "",
        "fmt": asset.format,
        "width": asset.width.filter(|w| *w > 0),
        "height": asset.height.filter(|h| *h > 0),
        "durS": asset.duration_secs.filter(|d| d.is_finite() && *d > 0.0),
        "bytes": asset.size_bytes.max(0),
        "tags": asset.tags,
        "created_at": asset.created_at,
        "live": asset.is_live,
        "exists": asset.exists,
        "hasThumb": asset.has_thumb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> JobInput {
        JobInput {
            id: 1_764_547_200_123,
            url: "https://www.example.com/watch?v=abc".into(),
            platform: "youtube".into(),
            title: "A video".into(),
            state: JobState::Run,
            error: None,
            downloaded_bytes: 1_250_000,
            total_bytes: Some(4_500_000),
            speed_bytes_per_sec: 2_000_000.0,
            thumbnail_url: Some("https://i.example.com/t.jpg".into()),
            format: Some("1080p".into()),
            audio_only: false,
            duration_seconds: Some(52.0),
            merging: false,
            finished_at_ms: None,
            from: Some("Ana's iPhone".into()),
            asset_id: None,
        }
    }

    fn asset() -> AssetInput {
        AssetInput {
            id: 9,
            kind: "video".into(),
            title: "Clip".into(),
            description: "about".into(),
            source_url: "https://example.com/v/1".into(),
            source_site: "example".into(),
            format: "mp4".into(),
            width: Some(1920),
            height: Some(1080),
            duration_secs: Some(12.5),
            size_bytes: 1234,
            tags: vec!["a".into()],
            created_at: 1_700_000_000,
            is_live: false,
            exists: true,
            has_thumb: true,
        }
    }

    fn strings(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
            Value::Object(m) => m.values().for_each(|x| strings(x, out)),
            _ => {}
        }
    }

    fn looks_like_path(s: &str) -> bool {
        s.starts_with('/')
            || s.starts_with("~/")
            || s.contains(":\\")
            || s.contains("/Users/")
            || s.contains("/home/")
    }

    #[test]
    fn job_uses_the_phone_shape_and_megabyte_units() {
        let v = job_json(&job());
        assert_eq!(v["id"].as_u64(), Some(1_764_547_200_123));
        assert_eq!(v["state"], "run");
        assert_eq!(v["phase"], "dl");
        assert_eq!(v["title"], "A video");
        assert_eq!(v["untitled"], false);
        assert_eq!(v["src"], "example.com");
        assert_eq!(v["url"], "https://www.example.com/watch?v=abc");
        assert_eq!(v["plat"], "youtube");
        assert_eq!(v["fmt"], "1080p");
        assert_eq!(v["dur"], "0:52");
        assert_eq!(v["size"].as_f64(), Some(4.5));
        assert_eq!(v["got"].as_f64(), Some(1.25));
        assert_eq!(v["speed"].as_f64(), Some(2.0));
        assert_eq!(v["thumb"], "https://i.example.com/t.jpg");
        assert_eq!(v["from"], "Ana's iPhone");
        assert!(v.get("err").is_none());
        assert!(v.get("assetId").is_none());
    }

    #[test]
    fn every_state_maps_to_a_word_the_phone_knows() {
        let words: Vec<&str> = [
            JobState::Queue,
            JobState::Run,
            JobState::Pause,
            JobState::Done,
            JobState::Failed,
        ]
        .into_iter()
        .map(JobState::as_str)
        .collect();
        assert_eq!(words, ["queue", "run", "pause", "done", "failed"]);
    }

    #[test]
    fn job_never_leaks_paths_commands_or_local_thumbnails() {
        let mut j = job();
        j.state = JobState::Failed;
        j.thumbnail_url = Some("/Users/ana/Library/thumbs/1.jpg".into());
        j.error = Some("ffmpeg failed: could not write /Users/ana/Movies/My Clip.mp4".into());
        j.title = "C:\\Users\\ana\\Videos\\clip.mp4".into();
        let v = job_json(&j);
        let obj = v.as_object().unwrap();
        for key in [
            "file_path",
            "filePath",
            "path",
            "command",
            "output_dir",
            "cookies",
        ] {
            assert!(!obj.contains_key(key), "{key} leaked");
        }
        assert!(obj.get("thumb").is_none());
        assert_eq!(v["err"], "ffmpeg failed: could not write…");
        let mut all = Vec::new();
        strings(&v, &mut all);
        for s in all.iter().filter(|s| !s.starts_with("https://")) {
            assert!(!looks_like_path(s), "path-like value leaked: {s}");
        }
    }

    #[test]
    fn scrub_paths_keeps_urls_and_plain_text() {
        assert_eq!(
            scrub_paths("HTTP 403 from https://example.com/a/b"),
            "HTTP 403 from https://example.com/a/b"
        );
        assert_eq!(scrub_paths("rate 3/4 done"), "rate 3/4 done");
        assert_eq!(scrub_paths("open ~/Movies/x failed"), "open…");
        assert_eq!(scrub_paths("read \"/var/tmp/x\""), "read \"…");
        assert_eq!(scrub_paths("saved:/Users/ana/x"), "saved:…");
        assert_eq!(scrub_paths("at file:///Users/ana/x"), "at…");
        assert_eq!(scrub_paths(&"x".repeat(1000)).chars().count(), 301);
    }

    #[test]
    fn done_jobs_carry_finish_time_and_asset() {
        let mut j = job();
        j.state = JobState::Done;
        j.finished_at_ms = Some(77);
        j.asset_id = Some(5);
        let v = job_json(&j);
        assert_eq!(v["state"], "done");
        assert_eq!(v["phase"], "done");
        assert_eq!(v["doneAt"], 77);
        assert_eq!(v["assetId"], 5);
    }

    #[test]
    fn error_text_only_shows_on_failed_jobs() {
        let mut j = job();
        j.error = Some("boom".into());
        assert!(job_json(&j).get("err").is_none());
        j.state = JobState::Failed;
        assert_eq!(job_json(&j)["err"], "boom");
    }

    #[test]
    fn untitled_when_the_title_is_missing_or_the_url() {
        let mut j = job();
        j.title = String::new();
        assert_eq!(job_json(&j)["untitled"], true);
        j.title = j.url.clone();
        assert_eq!(job_json(&j)["untitled"], true);
    }

    #[test]
    fn clock_formats_minutes_and_hours() {
        assert_eq!(clock(52.0), "0:52");
        assert_eq!(clock(754.0), "12:34");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(0.0), "");
        assert_eq!(clock(f64::NAN), "");
    }

    #[test]
    fn asset_uses_the_phone_shape_without_paths() {
        let v = asset_json(&asset());
        let obj = v.as_object().unwrap();
        let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut want = vec![
            "id",
            "type",
            "title",
            "desc",
            "url",
            "page",
            "src",
            "uploader",
            "fmt",
            "width",
            "height",
            "durS",
            "bytes",
            "tags",
            "created_at",
            "live",
            "exists",
            "hasThumb",
        ];
        want.sort_unstable();
        assert_eq!(keys, want);
        assert_eq!(v["id"], 9);
        assert_eq!(v["type"], "video");
        assert_eq!(v["durS"].as_f64(), Some(12.5));
        assert_eq!(v["bytes"], 1234);
        assert_eq!(v["hasThumb"], true);
        let mut all = Vec::new();
        strings(&v, &mut all);
        for s in all.iter().filter(|s| !s.starts_with("https://")) {
            assert!(!looks_like_path(s), "path-like value leaked: {s}");
        }
    }

    #[test]
    fn asset_drops_non_http_sources_and_empty_dimensions() {
        let mut a = asset();
        a.source_url = "file:///Users/ana/Movies/a.mp4".into();
        a.width = Some(0);
        a.duration_secs = None;
        let v = asset_json(&a);
        assert_eq!(v["url"], "");
        assert_eq!(v["page"], "");
        assert!(v["width"].is_null());
        assert!(v["durS"].is_null());
    }
}
