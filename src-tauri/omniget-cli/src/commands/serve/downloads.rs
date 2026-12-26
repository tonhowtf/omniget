use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use omniget_core::models::progress::ProgressUpdate;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::commands::common;
use crate::reporter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub platform: Option<String>,
    pub status: JobStatus,
    pub percent: f64,
    pub speed_bytes_per_sec: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub output_path: Option<String>,
    pub filename: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnqueuePayload {
    pub url: String,
    #[serde(default)]
    pub quality: Option<u32>,
    #[serde(default)]
    pub audio_only: bool,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub subs: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    DownloadUpdated { job: Box<DownloadJob> },
    DownloadRemoved { id: String },
}

pub struct DownloadManager {
    download_dir: PathBuf,
    jobs: Mutex<HashMap<String, DownloadJob>>,
    cancels: Mutex<HashMap<String, CancellationToken>>,
    semaphore: Arc<Semaphore>,
    events: broadcast::Sender<ServerEvent>,
}

impl DownloadManager {
    pub fn new(download_dir: PathBuf, max_concurrent: usize) -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            download_dir,
            jobs: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            semaphore: Arc::new(Semaphore::new(max_concurrent.max(1))),
            events,
        }
    }

    pub fn download_dir(&self) -> &Path {
        &self.download_dir
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.events.subscribe()
    }

    pub fn list(&self) -> Vec<DownloadJob> {
        let Ok(map) = self.jobs.lock() else {
            return Vec::new();
        };
        let mut items: Vec<DownloadJob> = map.values().cloned().collect();
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        items
    }

    pub fn get(&self, id: &str) -> Option<DownloadJob> {
        self.jobs.lock().ok()?.get(id).cloned()
    }

    pub fn enqueue(self: &Arc<Self>, req: EnqueuePayload) -> Result<DownloadJob, String> {
        let url = req.url.trim().to_string();
        if url.is_empty() {
            return Err("url is required".to_string());
        }
        let parsed = url::Url::parse(&url).map_err(|_| "invalid url".to_string())?;
        if !matches!(parsed.scheme(), "http" | "https" | "magnet") {
            return Err("unsupported url scheme".to_string());
        }

        let id = uuid::Uuid::new_v4().to_string();
        let job = DownloadJob {
            id: id.clone(),
            url,
            title: None,
            platform: None,
            status: JobStatus::Queued,
            percent: 0.0,
            speed_bytes_per_sec: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
            output_path: None,
            filename: None,
            error: None,
            created_at: Utc::now().to_rfc3339(),
            finished_at: None,
        };
        let cancel = CancellationToken::new();

        {
            let mut jobs = self.jobs.lock().map_err(|_| "jobs lock poisoned")?;
            jobs.insert(id.clone(), job.clone());
        }
        {
            let mut cancels = self.cancels.lock().map_err(|_| "cancels lock poisoned")?;
            cancels.insert(id.clone(), cancel.clone());
        }
        let _ = self.events.send(ServerEvent::DownloadUpdated {
            job: Box::new(job.clone()),
        });

        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            mgr.run_job(id, req, cancel).await;
        });

        Ok(job)
    }

    async fn run_job(self: Arc<Self>, id: String, req: EnqueuePayload, cancel: CancellationToken) {
        let permit = tokio::select! {
            _ = cancel.cancelled() => {
                self.finish_cancelled(&id);
                return;
            }
            p = self.semaphore.clone().acquire_owned() => match p {
                Ok(p) => p,
                Err(_) => return,
            }
        };

        self.update_job(&id, |j| {
            j.status = JobStatus::Running;
        });

        if let Err(e) = tokio::fs::create_dir_all(&self.download_dir).await {
            self.finish_failed(&id, format!("failed to create download dir: {e}"));
            drop(permit);
            return;
        }

        let registry = common::core_platform_registry();
        let (platform, info) = match common::resolve_media_info(&registry, &req.url).await {
            Ok(resolved) => resolved,
            Err(e) => {
                self.finish_failed(&id, format!("metadata failed: {e}"));
                drop(permit);
                return;
            }
        };

        self.update_job(&id, |j| {
            j.title = Some(info.title.clone());
            j.platform = Some(platform.name().to_string());
        });

        let ytdlp_path = reporter::find_yt_dlp().await.ok();
        let mut opts = common::download_options(
            self.download_dir.clone(),
            req.quality,
            req.audio_only,
            req.subs,
            req.format,
            ytdlp_path,
        );
        opts.cancel_token = cancel.clone();

        let (tx, mut rx) = mpsc::channel::<ProgressUpdate>(100);
        let mgr_progress = Arc::clone(&self);
        let id_progress = id.clone();
        let progress_task = tokio::spawn(async move {
            while let Some(update) = rx.recv().await {
                if update.percent >= 0.0 {
                    mgr_progress.update_job(&id_progress, |j| {
                        j.percent = update.percent.clamp(0.0, 100.0);
                        if let Some(speed) = update.speed_bps {
                            j.speed_bytes_per_sec = speed;
                        }
                        if let Some(dl) = update.downloaded_bytes {
                            j.downloaded_bytes = dl;
                        }
                        if let Some(total) = update.total_bytes {
                            j.total_bytes = Some(total);
                        }
                    });
                }
            }
        });

        let result = common::download(platform.as_ref(), &info, &opts, tx).await;
        let _ = progress_task.await;

        match result {
            Ok(dl_result) => {
                let path = dl_result.file_path;
                let filename = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string);
                self.update_job(&id, |j| {
                    j.status = JobStatus::Completed;
                    j.percent = 100.0;
                    j.output_path = Some(path.to_string_lossy().to_string());
                    j.filename = filename;
                    j.finished_at = Some(Utc::now().to_rfc3339());
                });
            }
            Err(_) if cancel.is_cancelled() => {
                self.finish_cancelled(&id);
            }
            Err(e) => {
                self.finish_failed(&id, e.to_string());
            }
        }

        if let Ok(mut cancels) = self.cancels.lock() {
            cancels.remove(&id);
        }
        drop(permit);
    }

    fn update_job(&self, id: &str, f: impl FnOnce(&mut DownloadJob)) {
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(job) = jobs.get_mut(id) {
                f(job);
                let _ = self.events.send(ServerEvent::DownloadUpdated {
                    job: Box::new(job.clone()),
                });
            }
        }
    }

    fn finish_failed(&self, id: &str, error: String) {
        self.update_job(id, |j| {
            j.status = JobStatus::Failed;
            j.error = Some(error);
            j.finished_at = Some(Utc::now().to_rfc3339());
        });
    }

    fn finish_cancelled(&self, id: &str) {
        self.update_job(id, |j| {
            j.status = JobStatus::Cancelled;
            j.finished_at = Some(Utc::now().to_rfc3339());
        });
    }

    pub fn cancel(&self, id: &str) -> bool {
        if let Ok(cancels) = self.cancels.lock() {
            if let Some(tok) = cancels.get(id) {
                tok.cancel();
                return true;
            }
        }
        false
    }

    pub fn remove(&self, id: &str, delete_file: bool) -> bool {
        self.cancel(id);
        let removed = self.jobs.lock().ok().and_then(|mut m| m.remove(id));
        let Some(job) = removed else {
            return false;
        };
        if delete_file {
            if let Some(path) = job.output_path {
                let _ = std::fs::remove_file(path);
            }
        }
        let _ = self
            .events
            .send(ServerEvent::DownloadRemoved { id: id.to_string() });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_or_unsupported_urls() {
        let mgr = Arc::new(DownloadManager::new(PathBuf::from("/tmp/omniget-test"), 2));
        assert!(mgr
            .enqueue(EnqueuePayload {
                url: "".into(),
                quality: None,
                audio_only: false,
                format: None,
                subs: None,
            })
            .is_err());
        assert!(mgr
            .enqueue(EnqueuePayload {
                url: "file:///etc/passwd".into(),
                quality: None,
                audio_only: false,
                format: None,
                subs: None,
            })
            .is_err());
    }
}
