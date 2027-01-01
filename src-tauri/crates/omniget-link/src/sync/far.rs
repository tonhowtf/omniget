use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::git::{self, Follow, GitInfo, Mark};
use super::plan::{Copy, Removal};
use super::scan::{asked_root, really_gone, scan, stays_inside, Entry, Rules, Tree, MAX_FILES};
use super::store::Store;
use super::tree::{remove, stream_in, stream_out, Ground, Landed};
use super::watch::Watch;
use crate::error::{LinkError, Result};
use crate::files::Answer;
use crate::proto::{Open, Permission, BLOB};
use crate::service::Service;
use crate::wire::{Conn, FrameReader, FrameWriter};

pub const BATCH: usize = 2_000;
const LONG: Duration = Duration::from_secs(900);
const PART: Duration = Duration::from_secs(60);
const CHUNK: usize = 512 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Ask {
    Scan {
        root: String,
        rules: Rules,
        repo: bool,
        create: bool,
    },
    Gone {
        root: String,
        paths: Vec<String>,
    },
    Get {
        root: String,
        files: Vec<Copy>,
    },
    Put {
        root: String,
        normalize: bool,
        run: String,
    },
    Remove {
        root: String,
        files: Vec<Removal>,
        run: String,
    },
    Contains {
        root: String,
        head: String,
        older: String,
    },
    GitGet {
        root: String,
        to: Mark,
        all: bool,
        have: Vec<String>,
    },
    GitPut {
        root: String,
        follow: Follow,
    },
    Ignore {
        root: String,
        ignores: Vec<String>,
    },
    Watch {
        root: String,
        rules: Rules,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub root: String,
    pub entries: usize,
    pub notes: Vec<String>,
    pub git: GitInfo,
    pub normalize: bool,
    pub windows: bool,
}

pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| LinkError::Io(e.to_string()))?
}

pub async fn survey(
    store: &Arc<Store>,
    root: &Path,
    rules: &Rules,
    normalize: bool,
) -> Result<Tree> {
    let (store, root, rules) = (store.clone(), root.to_path_buf(), rules.clone());
    blocking(move || {
        let known = store.known(&root)?;
        let tree = scan(&root, &rules, normalize, &known)?;
        store.remember(&root, &known, &tree.entries, normalize)?;
        Ok(tree)
    })
    .await
}

async fn list(
    store: &Arc<Store>,
    root: &str,
    rules: &Rules,
    repo: bool,
    create: bool,
) -> Result<(Listing, Vec<Entry>)> {
    let root = asked_root(root)?;
    if create {
        tokio::fs::create_dir_all(&root).await?;
    }
    if !root.is_dir() {
        return Err(LinkError::NotFound(format!(
            "the folder {} is not there",
            root.display()
        )));
    }
    let git = git::look(&root).await;
    let normalize = repo || git.repo;
    let tree = survey(store, &root, rules, normalize).await?;
    let (keeper, place) = (store.clone(), root.clone());
    tokio::task::spawn_blocking(move || keeper.sweep_versions(&place));
    Ok((
        Listing {
            root: root.display().to_string(),
            entries: tree.entries.len(),
            notes: tree.notes,
            git,
            normalize,
            windows: cfg!(windows),
        },
        tree.entries,
    ))
}

pub fn versions(store: &Store, root: &Path, run: &str) -> PathBuf {
    let safe = !run.is_empty()
        && run.len() <= 40
        && run
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ' '))
        && run.chars().any(|c| c.is_ascii_digit());
    if safe {
        store.versions_home(root).join(run)
    } else {
        store.versions_now(root)
    }
}

async fn send_file(writer: &mut FrameWriter, path: Option<&Path>) -> Result<()> {
    let size = match path {
        Some(path) => tokio::fs::metadata(path).await?.len(),
        None => 0,
    };
    writer.json(&json!({ "size": size })).await?;
    let Some(path) = path else { return Ok(()) };
    let mut file = tokio::fs::File::open(path).await?;
    let mut buffer = vec![0u8; CHUNK];
    let mut left = size;
    while left > 0 {
        let want = left.min(CHUNK as u64) as usize;
        let got = file.read(&mut buffer[..want]).await?;
        if got == 0 {
            return Err(LinkError::Io("the history file was cut short".into()));
        }
        writer.frame(BLOB, &[&buffer[..got]]).await?;
        left -= got as u64;
    }
    Ok(())
}

async fn receive_file(reader: &mut FrameReader) -> Result<Option<tempfile::TempPath>> {
    let head: Value = reader.json_within(LONG).await?;
    let mut left = head["size"].as_u64().unwrap_or(0);
    if left == 0 {
        return Ok(None);
    }
    let (file, path) = tempfile::Builder::new()
        .prefix("omniget-")
        .suffix(".bundle")
        .tempfile()?
        .into_parts();
    let mut file = tokio::fs::File::from_std(file);
    while left > 0 {
        let (kind, bytes) = reader.frame().await?;
        if kind != BLOB || bytes.is_empty() || bytes.len() as u64 > left {
            return Err(LinkError::Protocol("unexpected history data".into()));
        }
        file.write_all(&bytes).await?;
        left -= bytes.len() as u64;
    }
    file.flush().await?;
    Ok(Some(path))
}

fn answer<T: Serialize>(result: Result<T>) -> Answer {
    Answer::from(result.and_then(|value| Ok(serde_json::to_value(value)?)))
}

pub async fn serve(service: &Arc<Service>, conn: &mut Conn) -> Result<()> {
    let store = service.store()?;
    let guest = service.guest(conn);
    let mut noted = String::new();
    loop {
        let ask: Ask = match conn.reader.json().await {
            Ok(ask) => ask,
            Err(LinkError::Closed) => return Ok(()),
            Err(e) => return Err(e),
        };
        if let Err(e) = service.may(&conn.pin, Permission::Files) {
            conn.writer.json(&Answer::from(Err(e))).await?;
            return Ok(());
        }
        let (reader, writer) = (&mut conn.reader, &mut conn.writer);
        match ask {
            Ask::Scan {
                root,
                rules,
                repo,
                create,
            } => {
                if noted != root {
                    service.noted(&guest, "sync", root.clone());
                    noted.clone_from(&root);
                }
                match list(&store, &root, &rules, repo, create).await {
                    Ok((listing, entries)) => {
                        writer.json(&answer(Ok(listing))).await?;
                        for part in entries.chunks(BATCH) {
                            writer.json(&part).await?;
                        }
                    }
                    Err(e) => writer.json(&Answer::from(Err(e))).await?,
                }
            }
            Ask::Gone { root, paths } => {
                let done = blocking(move || {
                    let root = asked_root(&root)?;
                    Ok(paths
                        .iter()
                        .map(|p| really_gone(&root, p))
                        .collect::<Vec<_>>())
                })
                .await;
                writer.json(&answer(done)).await?;
            }
            Ask::Get { root, files } => {
                let root = asked_root(&root);
                writer
                    .json(&answer(root.as_ref().map(|_| ()).map_err(again)))
                    .await?;
                if let Ok(root) = root {
                    stream_out(writer, &root, &files, &|_, _| {}).await?;
                }
            }
            Ask::Put {
                root,
                normalize,
                run,
            } => {
                let root = asked_root(&root)?;
                let ground = Ground {
                    root: &root,
                    versions: &versions(&store, &root, &run),
                    normalize,
                };
                let landed = stream_in(reader, &ground, None, &|_, _| {}).await?;
                writer.json(&answer(Ok(landed))).await?;
            }
            Ask::Remove { root, files, run } => {
                let keeper = store.clone();
                let done = blocking(move || {
                    let root = asked_root(&root)?;
                    Ok(remove(&root, &versions(&keeper, &root, &run), &files))
                })
                .await;
                writer.json(&answer(done)).await?;
            }
            Ask::Contains { root, head, older } => {
                let done = match asked_root(&root) {
                    Ok(root) => Ok(git::contains(&root, &head, &older).await),
                    Err(e) => Err(e),
                };
                writer.json(&answer(done)).await?;
            }
            Ask::GitGet {
                root,
                to,
                all,
                have,
            } => {
                let pack = match asked_root(&root) {
                    Ok(root) => git::bundle(&root, &to, all, &have).await,
                    Err(e) => Err(e),
                };
                writer
                    .json(&answer(pack.as_ref().map(|_| ()).map_err(again)))
                    .await?;
                if let Ok(pack) = pack {
                    send_file(writer, pack.as_deref()).await?;
                }
            }
            Ask::GitPut { root, follow } => {
                let pack = receive_file(reader).await?;
                let done = match asked_root(&root) {
                    Ok(root) => git::follow(&root, pack.as_deref(), &follow).await,
                    Err(e) => Err(e),
                };
                writer.json(&answer(done)).await?;
            }
            Ask::Ignore { root, ignores } => {
                let done = match asked_root(&root) {
                    Ok(root) => git::ignore_too(&root, &ignores).await,
                    Err(e) => Err(e),
                };
                writer.json(&answer(done)).await?;
            }
            Ask::Watch { root, rules } => {
                let watch = blocking(move || Watch::start(&asked_root(&root)?, &rules)).await;
                writer
                    .json(&answer(watch.as_ref().map(|_| ()).map_err(again)))
                    .await?;
                let Ok(watch) = watch else { continue };
                loop {
                    tokio::select! {
                        () = watch.changed() => writer.json(&answer(Ok(()))).await?,
                        _ = reader.frame() => return Ok(()),
                    }
                }
            }
        }
    }
}

fn again(e: &LinkError) -> LinkError {
    match e {
        LinkError::NotFound(text) => LinkError::NotFound(text.clone()),
        LinkError::Conflict(text) => LinkError::Conflict(text.clone()),
        LinkError::Invalid(text) => LinkError::Invalid(text.clone()),
        other => LinkError::Io(other.to_string()),
    }
}

pub struct Far {
    pub conn: Conn,
    pub root: String,
}

impl Far {
    pub async fn open(service: &Arc<Service>, pin: &str, root: &str) -> Result<Self> {
        let mut conn = service.open(pin, &Open::Sync).await?;
        conn.reader
            .json_within::<Answer>(Duration::from_secs(10))
            .await?
            .into_result()?;
        Ok(Self {
            conn,
            root: root.to_string(),
        })
    }

    async fn heard<T: DeserializeOwned>(&mut self) -> Result<T> {
        let answer: Answer = self.conn.reader.json_within(LONG).await?;
        Ok(serde_json::from_value(answer.into_result()?)?)
    }

    async fn ask<T: DeserializeOwned>(&mut self, ask: &Ask) -> Result<T> {
        self.conn.writer.json(ask).await?;
        self.heard().await
    }

    pub async fn list(
        &mut self,
        rules: &Rules,
        repo: bool,
        create: bool,
    ) -> Result<(Listing, Vec<Entry>)> {
        let listing: Listing = self
            .ask(&Ask::Scan {
                root: self.root.clone(),
                rules: rules.clone(),
                repo,
                create,
            })
            .await?;
        if listing.entries > MAX_FILES {
            return Err(LinkError::Protocol("that file list is too long".into()));
        }
        let mut entries = Vec::with_capacity(listing.entries);
        while entries.len() < listing.entries {
            let part: Vec<Entry> = self.conn.reader.json_within(PART).await?;
            let odd = part
                .iter()
                .any(|e| !stays_inside(&e.path) || e.id.len() > 64);
            if odd || part.is_empty() || part.len() > listing.entries - entries.len() {
                return Err(LinkError::Protocol("that file list is broken".into()));
            }
            entries.extend(part);
        }
        Ok((listing, entries))
    }

    pub async fn gone(&mut self, paths: &[String]) -> Result<HashSet<String>> {
        let mut gone = HashSet::new();
        for part in paths.chunks(BATCH) {
            let answers: Vec<bool> = self
                .ask(&Ask::Gone {
                    root: self.root.clone(),
                    paths: part.to_vec(),
                })
                .await?;
            gone.extend(
                part.iter()
                    .zip(answers)
                    .filter(|(_, gone)| *gone)
                    .map(|(path, _)| path.clone()),
            );
        }
        Ok(gone)
    }

    pub async fn get(
        &mut self,
        files: &[Copy],
        ground: &Ground<'_>,
        moved: super::tree::Moved<'_>,
    ) -> Result<Landed> {
        self.ask::<()>(&Ask::Get {
            root: self.root.clone(),
            files: files.to_vec(),
        })
        .await?;
        let olds = files
            .iter()
            .map(|f| (f.path.clone(), f.replaces.clone()))
            .collect();
        stream_in(&mut self.conn.reader, ground, Some(&olds), moved).await
    }

    pub async fn put(
        &mut self,
        root: &Path,
        files: &[Copy],
        normalize: bool,
        run: &str,
        moved: super::tree::Moved<'_>,
    ) -> Result<Landed> {
        self.conn
            .writer
            .json(&Ask::Put {
                root: self.root.clone(),
                normalize,
                run: run.to_string(),
            })
            .await?;
        stream_out(&mut self.conn.writer, root, files, moved).await?;
        self.heard().await
    }

    pub async fn remove(&mut self, files: &[Removal], run: &str) -> Result<Landed> {
        self.ask(&Ask::Remove {
            root: self.root.clone(),
            files: files.to_vec(),
            run: run.to_string(),
        })
        .await
    }

    pub async fn contains(&mut self, head: &str, older: &str) -> Result<bool> {
        self.ask(&Ask::Contains {
            root: self.root.clone(),
            head: head.into(),
            older: older.into(),
        })
        .await
    }

    pub async fn history(
        &mut self,
        to: &Mark,
        all: bool,
        have: &[String],
    ) -> Result<Option<tempfile::TempPath>> {
        self.ask::<()>(&Ask::GitGet {
            root: self.root.clone(),
            to: to.clone(),
            all,
            have: have.to_vec(),
        })
        .await?;
        receive_file(&mut self.conn.reader).await
    }

    pub async fn follow(&mut self, pack: Option<&Path>, follow: &Follow) -> Result<Mark> {
        self.conn
            .writer
            .json(&Ask::GitPut {
                root: self.root.clone(),
                follow: follow.clone(),
            })
            .await?;
        send_file(&mut self.conn.writer, pack).await?;
        self.heard().await
    }

    pub async fn ignore(&mut self, ignores: Vec<String>) -> Result<()> {
        self.ask(&Ask::Ignore {
            root: self.root.clone(),
            ignores,
        })
        .await
    }

    pub async fn watch(&mut self, rules: &Rules) -> Result<()> {
        self.ask(&Ask::Watch {
            root: self.root.clone(),
            rules: rules.clone(),
        })
        .await
    }

    pub async fn news(&mut self) -> Result<()> {
        let answer: Answer = self.conn.reader.json().await?;
        answer.into_result().map(|_| ())
    }
}
