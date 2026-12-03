//! 存网页、复刻整站：浏览器插件交来的文件放进素材库（docs/DESIGN.md 第 8 节「存网页」）。
//!
//! 插件经插件宿主一块一块地写进暂存文件夹 `<data>/incoming/<会话>/`（`put`，宿主一条消息最多 8 MB），
//! 写完发 `import`：宿主转给桌面端，桌面端把文件挪进「文稿 › OmniGet」（设置里改过保存位置就放那里），加进素材库。
//! 素材库里的 `kind`：`page`（存网页，一个 .html）、`site`（复刻整站，一个文件夹，回放见 site.rs）。
//! 整站的 `format` 写页数（`"12"`）：表结构不改，界面和 AI 助手按种类读它（见 DESIGN 第 6 节）。
//!
//! 放进素材库（`import_web_poll`）：桌面端先回话、在后台挪文件（保存位置在另一块盘上时要复制，1 GB、上千个文件的整站要好几分钟，
//! 插件不能一直等着一条回话），插件每秒再问一次，挪完了回素材编号。同一个会话问几次都行：
//! - 开始挪时暂存文件夹先改名成 `<会话>.importing`（同一块盘上改名是一下子的事），挪到一半失败就删掉挪过去的半份、改回原名，等插件重试；
//! - 挪完写一个 `<会话>.done`（里面是素材编号）：插件没收到回话（OmniGet 刚挪完就退出了）再问时照样回这个编号，不会说失败、也不会再放一份；
//! - 插件取消（`cancel`）时删掉暂存、留一个 `<会话>.cancelled`：取消以后才到的块不再把文件夹建回来。
//!
//! 这些标记和没交完的暂存一样，放了一天以上由宿主启动时删掉（`clean_incoming`）。

use crate::library::NewAsset;
use crate::queue::{site_label, Core};
use crate::util::{fit_name, safe_name, unique_path};
use crate::{Event, Paths};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// 暂存文件夹的根
pub fn incoming(paths: &Paths) -> PathBuf {
    paths.data.join("incoming")
}

/// 会话编号是插件生成的 UUID：只许字母、数字和连字符
fn session_dir(paths: &Paths, session: &str) -> Result<PathBuf> {
    if session.len() < 8 || session.len() > 64 || !session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("bad session");
    }
    Ok(incoming(paths).join(session))
}

/// 会话旁边的标记：`<会话>.importing`（正在挪的暂存）、`<会话>.done`（放进素材库了，里面是编号）、`<会话>.cancelled`（取消了）
fn marker(dir: &Path, ext: &str) -> PathBuf {
    let name = dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    dir.with_file_name(format!("{name}.{ext}"))
}

/// 会话里的相对路径：不许绝对路径、`..`、盘符，最长 400 个字符
fn safe_rel(path: &str) -> Result<PathBuf> {
    let p = Path::new(path);
    if path.is_empty() || path.len() > 400 || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("bad path");
    }
    Ok(p.to_path_buf())
}

/// 写一块。append 为假时从头写（同一个文件的第一块）。取消过的会话不再写（取消以后才到的块）
pub fn put(paths: &Paths, session: &str, path: &str, data: &[u8], append: bool) -> Result<()> {
    let dir = session_dir(paths, session)?;
    let f = dir.join(safe_rel(path)?);
    if marker(&dir, "cancelled").exists() {
        bail!("session cancelled");
    }
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut o = std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(&f)?;
    o.write_all(data)?;
    Ok(())
}

/// 插件取消了（录到一半点了「取消」、存网页交给 OmniGet 没成改存到下载文件夹）：暂存的文件马上删掉，留个标记，后到的块不再写。
/// 已经在挪进素材库的（`.importing`）不动
pub fn cancel(paths: &Paths, session: &str) -> Result<()> {
    let d = session_dir(paths, session)?;
    std::fs::create_dir_all(incoming(paths))?;
    std::fs::write(marker(&d, "cancelled"), b"")?;
    if d.exists() {
        std::fs::remove_dir_all(d)?;
    }
    Ok(())
}

/// 一天以前没交完的暂存会话删掉（插件中途被关、取消了的，复刻整站收尾没成、没人重试的），连同会话旁边的标记文件（`.done`、`.cancelled`）。宿主启动时调
pub fn clean_incoming(paths: &Paths) {
    let Ok(rd) = std::fs::read_dir(incoming(paths)) else { return };
    let day = std::time::Duration::from_secs(24 * 3600);
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > day);
        if old {
            let _ = if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
        }
    }
}

/// 插件交来的说明
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct WebMeta {
    /// 网页标题
    pub title: String,
    /// 网址
    pub url: String,
    /// 正文开头一段（简介、全文检索用）
    pub desc: String,
    /// 文件名（插件按标题起好的，这里再过一遍 safe_name）
    pub name: String,
    /// 复刻整站录了几页
    pub pages: u32,
}

/// 文件夹里所有文件加起来多大
fn dir_size(d: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(d) else { return 0 };
    rd.flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => dir_size(&e.path()),
        Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
        Err(_) => 0,
    }).sum()
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &t)? } else { std::fs::copy(e.path(), &t).map(|_| ())? }
    }
    Ok(())
}

/// 挪文件夹：同一块磁盘直接改名，不同磁盘复制再删。复制到一半失败（盘满了、拔了）时删掉复制过去的半份，原来的不动
fn move_dir(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(e) = copy_dir(from, to) {
        let _ = std::fs::remove_dir_all(to);
        return Err(e).with_context(|| format!("copy {}", from.display()));
    }
    let _ = std::fs::remove_dir_all(from);
    Ok(())
}

/// 同名的文件夹已经有了就加「 (2)」「 (3)」（名字里常有点，不能按扩展名拆）
fn unique_dir(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..).map(|n| parent.join(format!("{name} ({n})"))).find(|c| !c.exists()).unwrap()
}

/// 挪文件：同一块磁盘直接改名，不同磁盘复制再删。复制失败时删掉复制过去的半个
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(e) = std::fs::copy(from, to) {
        let _ = std::fs::remove_file(to);
        return Err(e).with_context(|| format!("copy {}", from.display()));
    }
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// 本机 magpie 的模型网关（各家 coding agent 的模型、账号都在 magpie 里；本机程序不用 key 就能调 OpenAI 格式的接口）。
/// 地址写在 `~/.config/magpie/gateway.json` 的 `addr`（`[::]:3425` 这种）；环境变量 `MAGPIE_ADDR` 优先。
/// 没装、没开时返回 None（插件不出「用 AI 复刻」）
pub fn magpie_gateway() -> Option<String> {
    let addr = std::env::var("MAGPIE_ADDR").ok().filter(|s| !s.is_empty()).or_else(|| {
        let f = directories::BaseDirs::new()?.home_dir().join(".config/magpie/gateway.json");
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(f).ok()?).ok()?;
        v["addr"].as_str().map(str::to_string)
    })?;
    gateway_url(&addr)
}

/// magpie 写的监听地址 → 本机能连的网址：`[::]:3425`、`0.0.0.0:3425`、只写端口（`3425`、`:3425`）都换成 127.0.0.1；
/// IPv6 地址加方括号（`[::1]:3425` → `http://[::1]:3425`）；`http://…/` 去掉前后缀。认不出的返回 None
fn gateway_url(addr: &str) -> Option<String> {
    let a = addr.trim();
    let a = a.strip_prefix("http://").or_else(|| a.strip_prefix("https://")).unwrap_or(a).trim_end_matches('/');
    let (host, port) = if let Some(rest) = a.strip_prefix('[') {
        // [IPv6]:端口
        let (h, p) = rest.split_once("]:")?;
        (h, p)
    } else {
        match a.rsplit_once(':') {
            // 冒号不止一个、又没有方括号：是不带端口的 IPv6 地址，认不出
            Some((h, _)) if h.contains(':') => return None,
            Some((h, p)) => (h, p),
            None => ("", a),
        }
    };
    let port: u16 = port.parse().ok().filter(|&p| p > 0)?;
    let host = match host {
        "" | "0.0.0.0" | "::" | "*" => "127.0.0.1".to_string(),
        h if h.contains(':') => format!("[{h}]"),
        h => h.to_string(),
    };
    Some(format!("http://{host}:{port}"))
}

/// 素材库里的一个复刻的整站（插件的 AI 复刻页列出来选）
#[derive(Debug, Clone, Serialize)]
pub struct SiteItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub pages: u32,
    pub when: String,
    /// AI 复刻的工程已经有了
    pub project: bool,
}

/// AI 写的工程里的一个文件：文字（text）或者二进制（b64）
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ProjectFile {
    pub path: String,
    pub text: Option<String>,
    pub b64: Option<String>,
}

/// 从录下的文件复制到工程里：按原网址找（`recorded_file`），放到 to
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ProjectCopy {
    pub url: String,
    pub to: String,
}

/// 把一个文件或文件夹移进系统的废纸篓（回收站）。桌面端启动时交进来（`trash` 只在桌面端，见 library_cmds.rs），错误是给人看的一句话
pub type Trasher = Arc<dyn Fn(&Path) -> std::result::Result<(), String> + Send + Sync>;
static TRASHER: OnceLock<Trasher> = OnceLock::new();

/// 桌面端启动时调一次
pub fn set_trasher(f: Trasher) {
    let _ = TRASHER.set(f);
}

/// 移进废纸篓。没有交进来（测试、命令行）时改名留在旁边（`project-old-<时间>`），也不删
fn to_trash(p: &Path) -> Result<()> {
    match TRASHER.get() {
        Some(f) => f(p).map_err(|e| anyhow!(e)),
        None => {
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let to = unique_dir(p.with_file_name(format!("{name}-old-{}", crate::util::now_ms())));
            std::fs::rename(p, &to)?;
            Ok(())
        }
    }
}

/// 放进素材库的结果：挪完了（素材编号），还在挪
#[derive(Debug, Clone, PartialEq)]
pub enum WebImport {
    Done(i64),
    Pending,
}

/// 正在挪进素材库的会话 → 挪的结果（还在挪是 None；失败了留着那句话，插件下次问时回给它，回完就忘）
fn imports() -> &'static Mutex<HashMap<String, Option<std::result::Result<i64, String>>>> {
    static S: OnceLock<Mutex<HashMap<String, Option<std::result::Result<i64, String>>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

impl Core {
    /// 素材库里所有复刻的整站，最新的在前
    pub fn sites(&self) -> Result<Vec<SiteItem>> {
        let (items, _) = self.lib.query(&crate::library::Query { kind: Some("site".into()), limit: Some(500), ..Default::default() })?;
        Ok(items
            .into_iter()
            .map(|a| SiteItem { project: a.path.join("project/index.html").is_file(), pages: a.fmt.parse().unwrap_or(1), when: a.when, url: a.page, title: a.title, id: a.id })
            .collect())
    }

    /// 复刻的整站的文件夹
    fn site_dir(&self, id: i64) -> Result<PathBuf> {
        let a = self.lib.get(id)?.ok_or_else(|| anyhow!(crate::tr!("素材库里没有这一条")))?;
        if a.kind != "site" {
            bail!("not a site");
        }
        Ok(a.path)
    }

    /// AI 复刻的工程（`<整站文件夹>/project/`）在不在：在就返回它的文件夹
    pub fn site_project_dir(&self, id: i64) -> Result<Option<PathBuf>> {
        let d = self.site_dir(id)?.join("project");
        Ok(d.join("index.html").is_file().then_some(d))
    }

    /// 复刻的整站里第一页的定格版（存网页那样的单个 .html）：按清单里各页的顺序，第一个真有这个文件的；都没存成是 None
    pub fn site_snapshot(&self, id: i64) -> Result<Option<PathBuf>> {
        let dir = self.site_dir(id)?;
        let m = crate::site::Manifest::load(&dir)?;
        Ok(m.pages.iter().filter(|p| !p.snapshot.is_empty()).filter_map(|p| safe_rel(&p.snapshot).ok()).map(|r| dir.join(r)).find(|f| f.is_file()))
    }

    /// 写 AI 复刻的工程。fresh：一次新的复刻写第一轮，已有的 project/ 整个移进废纸篓（不删）；
    /// clear：同一次复刻里后面几轮，先清空这次写的 project/。files 写进去，copies 从录下的文件复制（图片、字体）。返回复制成了几个
    pub fn write_site_project(&self, id: i64, fresh: bool, clear: bool, files: &[ProjectFile], copies: &[ProjectCopy]) -> Result<usize> {
        let dir = self.site_dir(id)?;
        let out = dir.join("project");
        if fresh && out.exists() {
            to_trash(&out)?;
        } else if clear && out.exists() {
            std::fs::remove_dir_all(&out)?;
        }
        std::fs::create_dir_all(&out)?;
        for f in files {
            let to = out.join(safe_rel(&f.path)?);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            let data = match (&f.text, &f.b64) {
                (Some(t), _) => t.as_bytes().to_vec(),
                (None, Some(b)) => {
                    use base64::Engine;
                    base64::engine::general_purpose::STANDARD.decode(b).context("bad base64")?
                }
                _ => Vec::new(),
            };
            std::fs::write(to, data)?;
        }
        let m = crate::site::Manifest::load(&dir)?;
        let mut n = 0;
        for c in copies {
            let (Some(from), Ok(rel)) = (crate::site::recorded_file(&dir, &m, &c.url), safe_rel(&c.to)) else { continue };
            let to = out.join(rel);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            if std::fs::copy(&from, &to).is_ok() {
                n += 1;
            }
        }
        Ok(n)
    }

    /// 网页、整站存到哪：设置里改过保存位置就放那里，没改过放「文稿 › OmniGet」
    pub fn web_dir(&self) -> PathBuf {
        let s = self.settings();
        if s.save_dir.is_empty() { self.paths.documents.clone() } else { PathBuf::from(s.save_dir) }
    }

    /// 起一个复刻的整站的回放服务（site.rs）：地址、访问令牌、第一页的路径
    pub async fn serve_site(&self, id: i64) -> Result<crate::site::Opened> {
        let a = self.lib.get(id)?.ok_or_else(|| anyhow!(crate::tr!("素材库里没有这一条")))?;
        if a.kind != "site" {
            bail!("not a site");
        }
        crate::site::serve(&a.path).await
    }

    /// 打开一个复刻的整站：起回放服务，返回打开第一页用的入口地址（带访问令牌）
    pub async fn open_site(&self, id: i64) -> Result<String> {
        Ok(self.serve_site(id).await?.start_url())
    }

    /// 插件的「放进素材库」：没开始挪就在后台开始挪，最多等 wait 看挪没挪完；挪完了回素材编号，还在挪回 Pending（插件过一会儿再问）。
    /// 同一个会话问几次都行；上一次挪失败了（暂存已经改回原名）回那次的错，下次再问重新挪
    pub async fn import_web_poll(&self, session: &str, kind: &str, meta: &WebMeta, wait: std::time::Duration) -> Result<WebImport> {
        let dir = session_dir(&self.paths, session)?;
        let start = {
            let mut m = imports().lock().unwrap();
            match m.get(session) {
                Some(None) => false,
                Some(Some(_)) => match m.remove(session).flatten() {
                    Some(Ok(id)) => return Ok(WebImport::Done(id)),
                    Some(Err(e)) => bail!(e),
                    None => false,
                },
                None => {
                    // 早先挪完了（这次 OmniGet 启动以前、或者结果已经回过了）
                    if let Some(id) = done_id(&dir) {
                        return Ok(WebImport::Done(id));
                    }
                    m.insert(session.to_string(), None);
                    true
                }
            }
        };
        if start {
            let (core, s, kind, meta) = (self.clone(), session.to_string(), kind.to_string(), meta.clone());
            tokio::spawn(async move {
                let s2 = s.clone();
                let r = tokio::task::spawn_blocking(move || core.import_web(&s2, &kind, &meta)).await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
                if let Err(e) = &r {
                    tracing::warn!("网页、整站没放进素材库（{s}）：{e}");
                }
                imports().lock().unwrap().insert(s, Some(r));
            });
        }
        let t0 = std::time::Instant::now();
        loop {
            {
                let mut m = imports().lock().unwrap();
                if matches!(m.get(session), Some(Some(_))) {
                    return match m.remove(session).flatten() {
                        Some(Ok(id)) => Ok(WebImport::Done(id)),
                        Some(Err(e)) => Err(anyhow!(e)),
                        None => Ok(WebImport::Pending),
                    };
                }
            }
            if t0.elapsed() >= wait {
                return Ok(WebImport::Pending);
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// 插件交来的一次存网页 / 复刻整站放进素材库，返回素材编号（在这个线程里挪完；插件那边经 `import_web_poll` 调）。
    /// 已经放进去过的会话（`.done`）直接回原来的编号；挪到一半失败时暂存改回原名，可以再来一次
    pub fn import_web(&self, session: &str, kind: &str, meta: &WebMeta) -> Result<i64> {
        let dir = session_dir(&self.paths, session)?;
        if let Some(id) = done_id(&dir) {
            return Ok(id);
        }
        let busy = marker(&dir, "importing");
        if dir.is_dir() {
            std::fs::rename(&dir, &busy).with_context(|| format!("rename {}", dir.display()))?;
        } else if !busy.is_dir() {
            // 上次挪到一半 OmniGet 退出了：.importing 还在，接着用它
            bail!("no such session");
        }
        match self.import_from(&busy, kind, meta) {
            Ok(id) => {
                let _ = std::fs::write(marker(&dir, "done"), id.to_string());
                let _ = std::fs::remove_dir_all(&busy);
                self.emit(Event::Library);
                Ok(id)
            }
            Err(e) => {
                // 暂存改回原名，插件可以重试（目标文件夹有了就不改，留着 .importing 下次接着用）
                if busy.is_dir() && !dir.exists() {
                    let _ = std::fs::rename(&busy, &dir);
                }
                Err(e)
            }
        }
    }

    /// 从暂存文件夹 dir 挪进保存位置、加进素材库
    fn import_from(&self, dir: &Path, kind: &str, meta: &WebMeta) -> Result<i64> {
        let out_dir = self.web_dir();
        std::fs::create_dir_all(&out_dir)?;
        std::fs::create_dir_all(&self.paths.thumbs)?;
        let name = safe_name(if meta.name.trim().is_empty() { &meta.title } else { &meta.name });
        let title = if meta.title.trim().is_empty() { name.clone() } else { meta.title.trim().to_string() };
        // 先挪正文，挪成了再挪缩略图（挪失败了暂存原样留着，重试时缩略图还在）
        let (path, format, thumb_src) = match kind {
            "page" => {
                let src = dir.join("page.html");
                if !src.is_file() {
                    bail!("page.html missing");
                }
                let to = unique_path(out_dir.join(format!("{name}.html")));
                move_file(&src, &to)?;
                (to, "HTML".to_string(), dir.join("thumb.jpg"))
            }
            "site" => {
                if !dir.join(crate::site::MANIFEST).is_file() {
                    bail!("{} missing", crate::site::MANIFEST);
                }
                // 文件夹名：网页标题 + 日期。name 已经过了 safe_name，日期接在后面、只截标题（整个再过一遍 safe_name 的话，中文长标题会把日期截掉）
                let day = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc()).date();
                let to = unique_dir(out_dir.join(fit_name(&name, &format!(" {day}"))));
                move_dir(dir, &to)?;
                let thumb = to.join("thumb.jpg");
                (to, meta.pages.max(1).to_string(), thumb)
            }
            _ => return Err(anyhow!("unknown kind {kind}")),
        };
        let thumb = if thumb_src.is_file() {
            let t = self.paths.thumbs.join(format!("web-{}.jpg", crate::util::now_ms()));
            move_file(&thumb_src, &t).ok().map(|_| t)
        } else {
            None
        };
        let size = if path.is_dir() { dir_size(&path) } else { std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) };
        let a = NewAsset {
            kind: kind.into(),
            title,
            description: meta.desc.chars().take(4000).collect(),
            source_url: meta.url.clone(),
            page_url: meta.url.clone(),
            site: site_label(&meta.url, None, None),
            path,
            format,
            size,
            thumb,
            ..Default::default()
        };
        Ok(self.lib.add(&a)?)
    }
}

/// 已经放进素材库的会话的编号（`<会话>.done`）
fn done_id(dir: &Path) -> Option<i64> {
    std::fs::read_to_string(marker(dir, "done")).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_paths() {
        let d = tempfile::tempdir().unwrap();
        let p = Paths::portable(d.path());
        assert!(put(&p, "../x", "a.html", b"x", false).is_err());
        assert!(put(&p, "abcdefgh-1234", "../a.html", b"x", false).is_err());
        assert!(put(&p, "abcdefgh-1234", "/etc/a", b"x", false).is_err());
        put(&p, "abcdefgh-1234", "files/a.css", b"ab", false).unwrap();
        put(&p, "abcdefgh-1234", "files/a.css", b"cd", true).unwrap();
        assert_eq!(std::fs::read(incoming(&p).join("abcdefgh-1234/files/a.css")).unwrap(), b"abcd");
        put(&p, "abcdefgh-1234", "files/a.css", b"z", false).unwrap();
        assert_eq!(std::fs::read(incoming(&p).join("abcdefgh-1234/files/a.css")).unwrap(), b"z");
    }

    #[tokio::test]
    async fn imports_a_page() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::portable(d.path());
        paths.ensure().unwrap();
        let core = Core::open(crate::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        let s = "0f3c9a1e-aaaa-bbbb-cccc-1234567890ab";
        put(&paths, s, "page.html", "<!DOCTYPE html><title>你好</title>".as_bytes(), false).unwrap();
        put(&paths, s, "thumb.jpg", b"\xff\xd8\xff", false).unwrap();
        let meta = WebMeta { title: "你好 / 世界".into(), url: "https://example.com/a?b=1".into(), desc: "正文".into(), name: "你好 / 世界".into(), ..Default::default() };
        let id = core.import_web(s, "page", &meta).unwrap();
        let a = core.lib.get(id).unwrap().unwrap();
        assert_eq!(a.kind, "page");
        assert_eq!(a.title, "你好 / 世界");
        assert!(a.path.ends_with("你好 _ 世界.html"), "{:?}", a.path);
        assert!(std::path::Path::new(&a.path).starts_with(&paths.documents));
        assert!(a.thumb.is_some());
        assert!(!incoming(&paths).join(s).exists());
        // 同名再存一份（另一个会话）：不覆盖
        let s2 = "0f3c9a1e-aaaa-bbbb-cccc-1234567890ac";
        put(&paths, s2, "page.html", b"<p>2</p>", false).unwrap();
        let id2 = core.import_web(s2, "page", &meta).unwrap();
        assert!(core.lib.get(id2).unwrap().unwrap().path.ends_with("你好 _ 世界 (2).html"));
    }

    #[tokio::test]
    async fn imports_a_site_and_opens_it() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::portable(d.path());
        paths.ensure().unwrap();
        let core = Core::open(crate::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        let s = "1f3c9a1e-aaaa-bbbb-cccc-1234567890ab";
        let m = serde_json::json!({"version": 1, "origin": "https://ex.com", "start": "https://ex.com/a?b=1", "title": "Ex",
            "pages": [{"url": "https://ex.com/a?b=1", "title": "Ex", "snapshot": "", "shot": ""}],
            "entries": [{"m": "GET", "u": "https://ex.com/a?b=1", "s": 200, "t": "text/html", "f": "files/ex.com/a/index.html"}]});
        put(&paths, s, "files/ex.com/a/index.html", b"<p>a</p>", false).unwrap();
        put(&paths, s, crate::site::MANIFEST, m.to_string().as_bytes(), false).unwrap();
        put(&paths, s, "thumb.jpg", b"\xff\xd8\xff", false).unwrap();
        let meta = WebMeta { title: "Ex.com · 首页".into(), url: "https://ex.com/a?b=1".into(), name: "Ex.com · 首页".into(), pages: 3, ..Default::default() };
        let id = core.import_web(s, "site", &meta).unwrap();
        let a = core.lib.get(id).unwrap().unwrap();
        assert_eq!((a.kind.as_str(), a.fmt.as_str(), a.bytes > 0), ("site", "3", true));
        assert!(a.path.is_dir() && a.path.join("files/ex.com/a/index.html").is_file() && !a.path.join("thumb.jpg").exists());
        assert!(a.path.file_name().unwrap().to_string_lossy().starts_with("Ex.com · 首页 20"), "{:?}", a.path);
        assert!(a.thumb.is_some() && !incoming(&paths).join(s).exists());
        // 同名再复刻一次（另一个会话）：加 (2)，不按点拆
        let s2 = "1f3c9a1e-aaaa-bbbb-cccc-1234567890ac";
        put(&paths, s2, crate::site::MANIFEST, m.to_string().as_bytes(), false).unwrap();
        let id2 = core.import_web(s2, "site", &meta).unwrap();
        assert!(core.lib.get(id2).unwrap().unwrap().path.file_name().unwrap().to_string_lossy().ends_with(" (2)"));
        // 打开：回放服务的入口地址，带着令牌和第一页的路径、参数
        let url = core.open_site(id).await.unwrap();
        assert!(url.starts_with("http://127.0.0.1:") && url.contains("/__omniget/enter?t=") && url.ends_with("&to=%2Fa%3Fb%3D1"), "{url}");
        let o = core.serve_site(id).await.unwrap();
        assert_eq!((o.start_url(), o.start.as_str()), (url, "/a?b=1"));
        assert!(core.open_site(9999).await.is_err());
        // 取消：暂存的马上删
        let s3 = "1f3c9a1e-aaaa-bbbb-cccc-1234567890ad";
        put(&paths, s3, "files/x", b"x", false).unwrap();
        cancel(&paths, s3).unwrap();
        assert!(!incoming(&paths).join(s3).exists());
        // 整站列表、AI 复刻的工程
        let list = core.sites().unwrap();
        assert_eq!((list.len(), list[0].pages, list[0].project), (2, 3, false));
        assert!(core.site_project_dir(id).unwrap().is_none());
        let files = vec![ProjectFile { path: "index.html".into(), text: Some("<p>新</p>".into()), b64: None }, ProjectFile { path: "assets/s1.svg".into(), text: Some("<svg/>".into()), b64: None }];
        let copies = vec![ProjectCopy { url: "https://ex.com/a?b=1".into(), to: "assets/a.html".into() }, ProjectCopy { url: "https://none.example/x".into(), to: "assets/x".into() }];
        assert_eq!(core.write_site_project(id, true, false, &files, &copies).unwrap(), 1);
        let pd = core.site_project_dir(id).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(pd.join("assets/a.html")).unwrap(), "<p>a</p>");
        assert!(core.write_site_project(id, false, false, &[ProjectFile { path: "../x".into(), text: Some("x".into()), b64: None }], &[]).is_err());
        assert!(core.sites().unwrap().iter().any(|s| s.id == id && s.project));
        // 同一次复刻的下一轮、先清空：上一轮的文件不留
        core.write_site_project(id, false, true, &[ProjectFile { path: "index.html".into(), text: Some("<p>2</p>".into()), b64: None }], &[]).unwrap();
        assert!(!pd.join("assets").exists());
        // 一次新的复刻：已有的工程整个移走（桌面端移进废纸篓；测试里没有废纸篓，改名留在旁边），不删
        core.write_site_project(id, true, false, &[ProjectFile { path: "index.html".into(), text: Some("<p>3</p>".into()), b64: None }], &[]).unwrap();
        assert_eq!(std::fs::read_to_string(pd.join("index.html")).unwrap(), "<p>3</p>");
        let site_dir = pd.parent().unwrap();
        let old: Vec<_> = std::fs::read_dir(site_dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("project-old-")).collect();
        assert_eq!(old.len(), 1);
        assert_eq!(std::fs::read_to_string(old[0].path().join("index.html")).unwrap(), "<p>2</p>");
        // 第一页的定格版：清单里没有、写了但文件不在都不给；有了才给
        assert!(core.site_snapshot(id).unwrap().is_none());
        let mut m2 = m.clone();
        m2["pages"][0]["snapshot"] = "snapshots/p01.html".into();
        std::fs::write(site_dir.join(crate::site::MANIFEST), m2.to_string()).unwrap();
        assert!(core.site_snapshot(id).unwrap().is_none());
        std::fs::create_dir_all(site_dir.join("snapshots")).unwrap();
        std::fs::write(site_dir.join("snapshots/p01.html"), "<p>定格</p>").unwrap();
        assert_eq!(core.site_snapshot(id).unwrap(), Some(site_dir.join("snapshots/p01.html")));
    }

    /// 中文长标题复刻进来：标题截短，日期留着（原来「标题 + 日期」整个再过一遍 safe_name，150 字节的上限会把日期截掉）
    #[tokio::test]
    async fn long_title_keeps_date() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::portable(d.path());
        paths.ensure().unwrap();
        let core = Core::open(crate::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        let s = "1f3c9a1e-aaaa-bbbb-cccc-1234567890ae";
        let m = serde_json::json!({"version": 1, "origin": "https://ex.com", "start": "https://ex.com/", "title": "Ex",
            "pages": [{"url": "https://ex.com/", "title": "Ex", "snapshot": "", "shot": ""}], "entries": []});
        put(&paths, s, crate::site::MANIFEST, m.to_string().as_bytes(), false).unwrap();
        let long = "很长的中文标题".repeat(20);
        let meta = WebMeta { title: long.clone(), url: "https://ex.com/".into(), name: long, pages: 1, ..Default::default() };
        let id = core.import_web(s, "site", &meta).unwrap();
        let name = core.lib.get(id).unwrap().unwrap().path.file_name().unwrap().to_string_lossy().into_owned();
        let day = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc()).date();
        assert!(name.starts_with("很长的中文标题") && name.ends_with(&format!(" {day}")) && name.len() <= 255, "{name}");
    }

    /// 放进素材库：先回话、后台挪；同一个会话问几次都回同一个编号；挪失败了暂存留着（改回原名），补上缺的再问一次就成
    #[tokio::test]
    async fn import_is_idempotent_and_keeps_staging_on_failure() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::portable(d.path());
        paths.ensure().unwrap();
        let core = Core::open(crate::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        let s = "2f3c9a1e-aaaa-bbbb-cccc-1234567890ab";
        put(&paths, s, "files/ex.com/a/index.html", b"<p>a</p>", false).unwrap();
        put(&paths, s, "thumb.jpg", b"\xff\xd8\xff", false).unwrap();
        let meta = WebMeta { title: "Ex".into(), url: "https://ex.com/a".into(), name: "Ex".into(), pages: 1, ..Default::default() };
        let wait = std::time::Duration::from_secs(5);
        // 还没写清单就要放进去：失败，暂存原样留着（没有 .importing），缩略图也还在
        let e = core.import_web_poll(s, "site", &meta, wait).await.unwrap_err();
        assert!(e.to_string().contains(crate::site::MANIFEST), "{e}");
        let dir = incoming(&paths).join(s);
        assert!(dir.join("files/ex.com/a/index.html").is_file() && dir.join("thumb.jpg").is_file());
        assert!(!marker(&dir, "importing").exists());
        // 补上清单再问：成了
        let m = serde_json::json!({"version": 1, "start": "https://ex.com/a", "title": "Ex", "pages": [], "entries": [{"m": "GET", "u": "https://ex.com/a", "s": 200, "t": "text/html", "f": "files/ex.com/a/index.html"}]});
        put(&paths, s, crate::site::MANIFEST, m.to_string().as_bytes(), false).unwrap();
        let mut got = core.import_web_poll(s, "site", &meta, std::time::Duration::ZERO).await.unwrap();
        for _ in 0..100 {
            if got != WebImport::Pending {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            got = core.import_web_poll(s, "site", &meta, std::time::Duration::ZERO).await.unwrap();
        }
        let WebImport::Done(id) = got else { panic!("{got:?}") };
        assert!(core.lib.get(id).unwrap().unwrap().thumb.is_some());
        assert!(!dir.exists() && !marker(&dir, "importing").exists() && marker(&dir, "done").is_file());
        // 插件没收到回话再问（这次 OmniGet 里记的结果回过了，读 .done）：同一个编号，素材库里只有一条
        assert_eq!(core.import_web_poll(s, "site", &meta, wait).await.unwrap(), WebImport::Done(id));
        assert_eq!(core.import_web(s, "site", &meta).unwrap(), id);
        assert_eq!(core.sites().unwrap().len(), 1);
        // 不存在的会话
        assert!(core.import_web_poll("3f3c9a1e-aaaa-bbbb-cccc-1234567890ab", "site", &meta, wait).await.is_err());
        // 取消以后：暂存删掉，后到的块不再写
        let c = "4f3c9a1e-aaaa-bbbb-cccc-1234567890ab";
        put(&paths, c, "files/a", b"x", false).unwrap();
        cancel(&paths, c).unwrap();
        assert!(put(&paths, c, "files/b", b"x", false).is_err());
        assert!(!incoming(&paths).join(c).exists());
        // 一天以前的标记、暂存由宿主启动时删，今天的不删
        clean_incoming(&paths);
        assert!(marker(&dir, "done").is_file() && marker(&incoming(&paths).join(c), "cancelled").is_file());
        let two_days_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        // 文件可写打开才改得了时间（Windows），文件夹只读打开（Unix）
        std::fs::OpenOptions::new().write(true).open(marker(&dir, "done")).unwrap().set_modified(two_days_ago).unwrap();
        let stale = incoming(&paths).join("5f3c9a1e-aaaa-bbbb-cccc-1234567890ab");
        put(&paths, "5f3c9a1e-aaaa-bbbb-cccc-1234567890ab", "files/a", b"x", false).unwrap();
        // 文件夹的时间只在 Unix 上改得了（Windows 上打开文件夹要另带参数）
        #[cfg(unix)]
        std::fs::File::open(&stale).unwrap().set_modified(two_days_ago).unwrap();
        clean_incoming(&paths);
        assert!(!marker(&dir, "done").exists(), "一天以前的 .done 是文件，也要删");
        assert!(marker(&incoming(&paths).join(c), "cancelled").is_file());
        #[cfg(unix)]
        assert!(!stale.exists());
        #[cfg(not(unix))]
        assert!(stale.exists(), "没改时间的不删");
    }

    #[test]
    fn finds_magpie() {
        std::env::set_var("MAGPIE_ADDR", "[::]:3425");
        assert_eq!(magpie_gateway().as_deref(), Some("http://127.0.0.1:3425"));
        std::env::remove_var("MAGPIE_ADDR");
        for (addr, want) in [
            ("[::]:3425", Some("http://127.0.0.1:3425")),
            ("127.0.0.1:4000", Some("http://127.0.0.1:4000")),
            ("0.0.0.0:3425", Some("http://127.0.0.1:3425")),
            // 只写端口：原来这里减法下溢、宿主崩掉
            ("3425", Some("http://127.0.0.1:3425")),
            (":3425", Some("http://127.0.0.1:3425")),
            // IPv6 要加方括号：原来拼成 http://::1:3425
            ("[::1]:3425", Some("http://[::1]:3425")),
            ("http://localhost:3425/", Some("http://localhost:3425")),
            (" https://127.0.0.1:9 ", Some("http://127.0.0.1:9")),
            ("::1", None),
            ("localhost", None),
            ("127.0.0.1:0", None),
            ("127.0.0.1:99999", None),
            ("", None),
        ] {
            assert_eq!(gateway_url(addr).as_deref(), want, "{addr}");
        }
    }
}
