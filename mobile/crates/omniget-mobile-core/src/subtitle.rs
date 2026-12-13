//! 字幕：两条路径。
//! - 平台字幕：yt-dlp `--write-subs --write-auto-subs`，速度快、准确
//! - 本地识别：faster-whisper（参考 Buzz 的做法，以 sidecar 进程运行，模型按需下载）
//!
//! 导出 SRT / VTT / TXT；可选调用 OpenAI 兼容接口（本地 Ollama 或远程）翻译；
//! 烧录见 `ffmpeg::burn_subtitles`。识别出的文字写回素材库，参与全文检索。

use crate::queue::Core;
use crate::tools::Tool;
use crate::tr;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, BufReader};

pub const WHISPER_SCRIPT: &str = include_str!("../../../scripts/omniget_whisper.py");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// 先试平台字幕，没有再本地识别
    #[default]
    Auto,
    Platform,
    Whisper,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct SubOpts {
    pub source: Source,
    /// 语言代码，如 zh / en；None 表示自动
    pub language: Option<String>,
    /// srt / vtt / txt
    pub format: String,
    /// 翻译成哪种语言（要在设置里填「AI 模型」）
    pub translate_to: Option<String>,
    pub model: Option<String>,
}

impl Default for SubOpts {
    fn default() -> Self {
        SubOpts { source: Source::Auto, language: None, format: "srt".into(), translate_to: None, model: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubResult {
    pub path: PathBuf,
    pub source: &'static str,
    pub language: Option<String>,
    pub cues: usize,
    /// 字幕内容本身（烧录时用，不管导出的是什么格式）
    #[serde(skip)]
    pub list: Vec<Cue>,
}

/// 网站上能下载的一条字幕。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// yt-dlp 的语言代码，如 en、zh-Hans、en-orig
    pub code: String,
    /// 界面上显示的名字，如 English、中文（简体）
    pub name: String,
    /// 网站自动生成的字幕
    pub auto: bool,
}

/// B 站的 AI 字幕：yt-dlp 的 B 站提取器照搬 B 站的语言代码 `ai-zh`、`ai-en`，放在人工字幕（`subtitles`）里
pub fn is_ai_code(code: &str) -> bool {
    code.len() > 3 && code[..3].eq_ignore_ascii_case("ai-")
}

/// 字幕代码的语言（不带地区、文字）：`zh-Hans` → `zh`，`en-orig` → `en`，B 站 AI 字幕 `ai-zh` → `zh`（原来取成 `ai`，排序、挑语言都错）
pub fn lang_base(code: &str) -> String {
    let c = if is_ai_code(code) { &code[3..] } else { code };
    c.split(['-', '_']).next().unwrap_or(c).to_ascii_lowercase()
}

/// 从 yt-dlp `-J` 的信息里读出字幕列表。人工字幕全列；自动字幕只列原始语言
/// （YouTube 会把自动字幕机翻成上百种语言，那些不列）。B 站的 AI 字幕（`ai-zh`）算自动生成：同一种语言有人工的 CC 字幕时人工的在前
pub fn tracks_from_info(v: &serde_json::Value) -> Vec<Track> {
    let skip = |k: &str| matches!(k, "live_chat" | "danmaku" | "rechat" | "comments");
    let name_of = |k: &str, e: &serde_json::Value| {
        e.as_array()
            .and_then(|a| a.iter().find_map(|x| x.get("name").and_then(serde_json::Value::as_str)))
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| k.to_string())
    };
    let mut out: Vec<Track> = vec![];
    if let Some(m) = v.get("subtitles").and_then(serde_json::Value::as_object) {
        for (k, e) in m {
            if skip(k) {
                continue;
            }
            // B 站的 AI 字幕没有名字（yt-dlp 只给代码）：名字用去掉 ai- 的代码，界面按 auto 加「自动生成」
            let ai = is_ai_code(k);
            let name = name_of(k, e);
            let name = if ai && name == *k { k[3..].to_string() } else { name };
            out.push(Track { code: k.clone(), name, auto: ai });
        }
    }
    let base = |c: &str| lang_base(c);
    if let Some(m) = v.get("automatic_captions").and_then(serde_json::Value::as_object) {
        let orig: Vec<&String> = m.keys().filter(|k| k.ends_with("-orig")).collect();
        let keys: Vec<&String> = if !orig.is_empty() {
            orig
        } else if m.len() <= 6 {
            m.keys().collect()
        } else {
            vec![]
        };
        for k in keys {
            if skip(k) || out.iter().any(|t| !t.auto && base(&t.code) == base(k)) {
                continue;
            }
            let n = name_of(k, &m[k]);
            let n = n.trim_end_matches(" (Original)").trim_end_matches("（原始）").to_string();
            // 名字不带「（自动生成）」：界面按 auto 自己加（跟着界面语言）
            out.push(Track { code: k.clone(), name: n, auto: true });
        }
    }
    out.sort_by(|a, b| (a.auto, &a.code).cmp(&(b.auto, &b.code)));
    out
}

/// 问 yt-dlp 这个网页有哪些字幕（不下载视频）。
pub async fn tracks(core: &Core, url: &str) -> Result<Vec<Track>> {
    if !url.starts_with("http") {
        return Ok(vec![]);
    }
    let mut c = core.toolbox().command(Tool::YtDlp)?;
    c.args(["-J", "--skip-download", "--no-playlist", "--no-warnings"]).arg(url);
    let out = tokio::time::timeout(std::time::Duration::from_secs(90), crate::tools::run_ok(c)).await.map_err(|_| anyhow!(tr!("读取网站信息超时了")))??;
    let v: serde_json::Value = serde_json::from_slice(&out).context(tr!("网站信息无法解析"))?;
    Ok(tracks_from_info(&v))
}

/// 本地识别组件（faster-whisper）装好了没有。
pub async fn whisper_available(tools: &crate::tools::Toolbox) -> bool {
    match tools.command(Tool::Python) {
        Ok(mut c) => crate::tools::output(c.args(["-c", "import faster_whisper"])).await.map(|o| o.status.success()).unwrap_or(false),
        Err(_) => false,
    }
}

/// 把字幕烧进画面。不管导出的是 SRT、VTT 还是 TXT，都先写一份临时 SRT 给 ffmpeg 用。
pub async fn burn(core: &Core, video: &Path, cues: &[Cue], on: impl FnMut(f64)) -> Result<PathBuf> {
    if cues.is_empty() {
        bail!(tr!("没有字幕内容，没法嵌进画面"));
    }
    tokio::fs::create_dir_all(&core.paths.work).await?;
    crate::tasks::sweep_scratch(&core.paths.work);
    let tmp = core.paths.work.join(format!("burn-{}.srt", crate::util::now_ms()));
    // 做完、出错、被取消都删
    let _tmp = crate::tasks::Scratch::new(&tmp);
    tokio::fs::write(&tmp, to_srt(cues)).await?;
    crate::ffmpeg::burn_subtitles(&core.toolbox(), video, &tmp, on).await
}

fn ts(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn to_srt(c: &[Cue]) -> String {
    c.iter().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, ts(c.start, ','), ts(c.end, ','), c.text)).collect()
}

pub fn to_vtt(c: &[Cue]) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for c in c {
        s.push_str(&format!("{} --> {}\n{}\n\n", ts(c.start, '.'), ts(c.end, '.'), c.text));
    }
    s
}

pub fn to_txt(c: &[Cue]) -> String {
    c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn parse_ts(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec) = match parts.len() {
        3 => (parts[0].parse::<f64>().ok()?, parts[1].parse::<f64>().ok()?, parts[2].parse::<f64>().ok()?),
        2 => (0.0, parts[0].parse::<f64>().ok()?, parts[1].parse::<f64>().ok()?),
        _ => return None,
    };
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// 读 SRT 或 VTT。
pub fn parse(text: &str) -> Vec<Cue> {
    let mut out = vec![];
    let norm = text.replace("\r\n", "\n");
    for block in norm.split("\n\n") {
        let lines: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        let Some(k) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let (a, b) = lines[k].split_once("-->").unwrap();
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (parse_ts(a), parse_ts(b)) else { continue };
        let text = lines[k + 1..].iter().map(|l| strip_tags(l)).collect::<Vec<_>>().join("\n");
        if text.trim().is_empty() {
            continue;
        }
        // YouTube 自动字幕会逐词滚动重复，去掉和上一条相同的
        if out.last().map(|c: &Cue| c.text == text).unwrap_or(false) {
            out.last_mut().unwrap().end = end;
            continue;
        }
        out.push(Cue { start, end, text });
    }
    out
}

fn strip_tags(s: &str) -> String {
    let mut o = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            c if depth == 0 => o.push(c),
            _ => {}
        }
    }
    o.trim().to_string()
}

pub fn render(c: &[Cue], fmt: &str) -> Result<(String, &'static str)> {
    Ok(match fmt.to_ascii_lowercase().as_str() {
        "srt" => (to_srt(c), "srt"),
        "vtt" => (to_vtt(c), "vtt"),
        "txt" => (to_txt(c), "txt"),
        f => bail!(tr!("不支持的字幕格式 {format}", format = f)),
    })
}

/// 平台字幕。返回 (字幕, 语言)。
/// 先读字幕列表，只下要的那一条：原来一次要 `zh.*,en.*,ja.*`，YouTube 会把机翻出来的几十种语言一起下，常被 429 拦（2026-11-28 实测）。
/// `lang`：从字幕列表里选的完整代码（en-orig、zh-Hans）直接下那一条；短代码（zh、en）挑这门语言里人工字幕优先的那条；
/// 没给时人工字幕优先、界面语言优先，没有人工字幕用视频原语言的自动字幕。
pub async fn platform(core: &Core, url: &str, lang: Option<&str>, work: &Path) -> Result<(Vec<Cue>, String)> {
    if url.is_empty() {
        bail!(tr!("这个素材没有来源链接，没法下载网站字幕"));
    }
    let code = match lang {
        Some(l) if l.len() > 3 => l.to_string(),
        _ => {
            let list = tracks(core, url).await?;
            pick_track(&list, lang, crate::i18n::current().code()).map(|t| t.code.clone()).ok_or_else(|| anyhow!(tr!("这个视频在网站上没有字幕")))?
        }
    };
    let text = fetch_one(core, url, &code, work, None).await?;
    let cues = parse(&text);
    if cues.is_empty() {
        bail!(tr!("网站字幕是空的"));
    }
    Ok((cues, code))
}

/// 从字幕列表里挑一条：`want` 给了短代码（zh、en）就只看这门语言；没给时先看界面语言 `ui`。人工字幕排在自动字幕前面（列表本来就是这个顺序）。
/// 语言按 `lang_base` 取（B 站 AI 字幕的 ai-zh 算 zh）
pub fn pick_track<'a>(list: &'a [Track], want: Option<&str>, ui: &str) -> Option<&'a Track> {
    let base = |c: &str| lang_base(c);
    match want {
        Some(w) => list.iter().find(|t| base(&t.code) == base(w)),
        // 人工的界面语言 → 人工的别的语言 → 自动生成的界面语言（B 站有 ai-zh、ai-en 两条 AI 字幕时）→ 第一条
        None => list
            .iter()
            .find(|t| !t.auto && base(&t.code) == base(ui))
            .or_else(|| list.iter().find(|t| !t.auto))
            .or_else(|| list.iter().find(|t| base(&t.code) == base(ui)))
            .or_else(|| list.first()),
    }
}

/// 只下网站上的这一条字幕（`code` 是字幕列表里的完整代码），返回字幕文件的内容。下载下来的文件在 `work` 里，读完、出错、被取消都删。
/// 碰到 429（太多请求）等 3 秒、8 秒各再试一次。`auth`：浏览器插件带来的登录状态（B 站的 CC、AI 字幕要登录）
async fn fetch_one(core: &Core, url: &str, code: &str, work: &Path, auth: Option<&crate::login::Auth>) -> Result<String> {
    // 字幕代码当 yt-dlp 的参数用（它按正则匹配）：只认字母、数字、- 和 _
    if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!(tr!("不认识的字幕语言 {code}", code = code));
    }
    tokio::fs::create_dir_all(work).await?;
    let _work = crate::tasks::Scratch::new(work);
    let mut last = String::new();
    for wait in [0u64, 3, 8] {
        if wait > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        }
        let mut c = core.toolbox().command(Tool::YtDlp)?;
        // 临时 cookies 文件要活到 yt-dlp 退出
        let (extra, _cookies) = match auth {
            Some(a) if !a.is_empty() => a.ytdlp()?,
            _ => (vec![], None),
        };
        c.args(&extra)
            .args(["--skip-download", "--write-subs", "--write-auto-subs", "--no-playlist", "--sub-format", "vtt/srt/best", "--sub-langs", code, "-P"])
            .arg(work)
            .args(["-o", "sub.%(ext)s"])
            .arg(url);
        let out = crate::tools::output(&mut c).await.context(tr!("下载网站字幕失败"))?;
        let mut rd = tokio::fs::read_dir(work).await?;
        while let Some(e) = rd.next_entry().await? {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("sub.") && (n.ends_with(".vtt") || n.ends_with(".srt")) && e.metadata().await.map(|m| m.len() > 0).unwrap_or(false) {
                return Ok(tokio::fs::read_to_string(e.path()).await?);
            }
        }
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        // yt-dlp 碰到 429 只打一行 WARNING，照样正常退出，只是没有字幕文件
        if !err.contains("HTTP Error 429") {
            if !out.status.success() {
                return Err(anyhow::Error::new(crate::errors::classify(&err, url)));
            }
            bail!(tr!("这个视频在网站上没有这条字幕"));
        }
        last = err;
    }
    tracing::info!("下字幕一直被 429 拦：{}", last.lines().last().unwrap_or(""));
    bail!(tr!("网站一时不让下字幕（请求太多），过一会儿再试"))
}

/// 翻译字幕时的目标语言：界面语言的名字（和桌面端「翻译成」一样，简体中文写「中文」）
pub fn translate_target() -> &'static str {
    match crate::i18n::current().code() {
        "zh-CN" => "中文",
        "zh-TW" => "繁體中文",
        "ja" => "日本語",
        "ko" => "한국어",
        "de" => "Deutsch",
        "es" => "Español",
        "fr" => "Français",
        _ => "English",
    }
}

/// 浏览器插件菜单「字幕」那一节的一条：按网址只下网站上的这一条字幕（不下视频），转成 SRT 存下来。
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct UrlSubs {
    pub url: String,
    /// 字幕列表里的完整代码（en、zh-Hans、en-orig）
    pub code: String,
    /// 视频标题（文件名用）
    pub title: Option<String>,
    /// 下好以后翻译成界面语言（要在设置里填了「AI 模型」）
    pub translate: bool,
    /// 插件带来的登录状态（只给这一次用，不写进任务记录）
    pub cookies: Vec<crate::login::Cookie>,
    pub user_agent: Option<String>,
}

/// 按网址下一条字幕。这个视频已经在素材库里时：SRT 放在视频文件旁边，文字写进那条素材（全文检索搜得到）；
/// 不在时放到保存位置（设置里的保存位置，没设是「影片 › OmniGet」），文件名「视频标题.语言.srt」。
/// 返回 `{path, file, lang, cues, text, assetId}`，`text` 是纯文字稿（插件「复制文字」用，最多 20 万字）。
/// `on(进度, 现在在做什么)`：说明给人看，桌面端下载页那一行、插件卡片照着显示（原来界面按进度猜「下好原文是 30」，不翻译时快结束会闪「正在翻译字幕…」）
pub async fn from_url(core: &Core, o: UrlSubs, on: impl Fn(f64, &str)) -> Result<serde_json::Value> {
    if !o.url.starts_with("http") {
        bail!(tr!("链接不完整"));
    }
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("subs-url-{}", crate::util::now_ms()));
    on(0.05, &tr!("正在下载字幕…"));
    // YouTube 先不带登录状态，网站说要登录、要验证时再带上试一次（和下载时的规矩一样）；别的网站带着
    let auth = if o.cookies.is_empty() { None } else { Some(crate::login::extension_auth(o.cookies.clone(), o.user_agent.clone(), &core.toolbox(), crate::login::auth_dir(&core.paths)).await) };
    let yt = crate::login::is_youtube(&o.url);
    let text = match fetch_one(core, &o.url, &o.code, &work, if yt { None } else { auth.as_ref() }).await {
        Err(e) if yt && auth.is_some() && crate::errors::failure_in(&e).is_some_and(|f| matches!(f.code, crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::NeedVerify)) => fetch_one(core, &o.url, &o.code, &work, auth.as_ref()).await?,
        r => r?,
    };
    let mut cues = parse(&text);
    if cues.is_empty() {
        bail!(tr!("网站字幕是空的"));
    }
    let mut lang = o.code.clone();
    if o.translate {
        on(0.3, &tr!("正在翻译字幕…"));
        cues = translate(core, &cues, translate_target()).await?;
        lang = crate::i18n::current().code().to_string();
    }
    on(0.95, &tr!("正在保存字幕…"));
    let asset = core.lib.find_by_url(&o.url, true)?.filter(|a| a.kind == "video" && a.path.exists());
    let (dir, stem) = match &asset {
        Some(a) => (a.path.parent().map(Path::to_path_buf).unwrap_or_default(), a.path.file_stem().unwrap_or_default().to_string_lossy().to_string()),
        None => {
            let s = core.settings();
            let dir = Some(PathBuf::from(&s.save_dir)).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| core.paths.movies.clone());
            let title = o.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tr!("字幕"));
            (dir, crate::util::safe_name(&title))
        }
    };
    tokio::fs::create_dir_all(&dir).await?;
    let (body, _) = render(&cues, "srt")?;
    // 文件名「标题.语言.srt」：标题按字节截过（safe_name），视频文件的名字也可能很长，拼上后缀以后整个名字再截一次（Linux 上单个文件名最多 255 字节）
    let lang_part = crate::util::safe_name(&lang);
    let out = crate::util::unique_path(dir.join(crate::util::fit_name(&stem, &format!(".{}.srt", crate::util::cut_bytes(&lang_part, 32)))));
    tokio::fs::write(&out, body).await?;
    let txt = to_txt(&cues);
    if let Some(a) = &asset {
        core.lib.set_transcript(a.id, &txt)?;
        core.emit(crate::model::Event::Library);
    }
    let short: String = txt.chars().take(200_000).collect();
    Ok(serde_json::json!({
        "path": out,
        "file": out.file_name().map(|n| n.to_string_lossy().to_string()),
        "lang": lang,
        "cues": cues.len(),
        "text": short,
        "assetId": asset.map(|a| a.id),
    }))
}

/// 本地识别。
pub async fn whisper(core: &Core, media: &Path, lang: Option<&str>, model: &str, mut on: impl FnMut(f64)) -> Result<(Vec<Cue>, String)> {
    // 模型还没下载：先带进度下完（占前 40%），不然识别会在 0% 停好几分钟
    let split = if core.whisper_model_ready(model) { 0.0 } else { 0.4 };
    if split > 0.0 {
        core.download_whisper_model(model, |d, t| on(split * (d / t).min(1.0))).await?;
    }
    let mut on = move |x: f64| on(split + (1.0 - split) * x);
    let tools = core.toolbox();
    let work = core.paths.work.join(format!("whisper-{}", crate::util::now_ms()));
    tokio::fs::create_dir_all(&work).await?;
    // 转出来的音频（长视频有几百 MB）：识别完、出错、被取消都删
    let _work = crate::tasks::Scratch::new(&work);
    let wav = work.join("audio.wav");
    crate::ffmpeg::to_wav16k(&tools, media, &wav).await?;
    let script = core.paths.data.join("omniget_whisper.py");
    if tokio::fs::read_to_string(&script).await.ok().as_deref() != Some(WHISPER_SCRIPT) {
        tokio::fs::write(&script, WHISPER_SCRIPT).await?;
    }
    let mut c = tools.command(Tool::Python)?;
    c.arg(&script).arg(&wav).args(["--model", model, "--models-dir"]).arg(core.paths.data.join("models"));
    if let Some(l) = lang {
        c.args(["--language", l]);
    }
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    // tools::spawn：取消、超时时（整个 future 被丢掉）Python 和它起的子进程一起结束，不留在后台继续识别
    let mut child = crate::tools::spawn(&mut c).context(tr!("启动语音识别失败"))?;
    // stderr 一直读着：不读的话 Python 的警告多了会把管道写满、进程卡住；失败时拿最后几行说原因（原来只说「语音识别没有完成」）
    let errp = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut r = BufReader::new(errp).lines();
        while let Ok(Some(l)) = r.next_line().await {
            if tail.len() >= 40 {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        tail.into_iter().collect::<Vec<_>>().join("\n")
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut cues = vec![];
    let mut language = lang.unwrap_or("").to_string();
    let mut err: Option<String> = None;
    while let Some(l) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
        match v["type"].as_str() {
            Some("segment") => cues.push(Cue { start: v["start"].as_f64().unwrap_or(0.0), end: v["end"].as_f64().unwrap_or(0.0), text: v["text"].as_str().unwrap_or("").to_string() }),
            Some("progress") => on(v["value"].as_f64().unwrap_or(0.0)),
            Some("done") => language = v["language"].as_str().unwrap_or("").to_string(),
            Some("error") => err = Some(v["message"].as_str().map(str::to_string).unwrap_or_else(|| tr!("识别失败"))),
            _ => {}
        }
    }
    let st = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    if let Some(e) = err {
        bail!(e);
    }
    if !st.success() {
        tracing::warn!("语音识别没有完成（{st}）：{}", stderr.trim());
        let mut why = stderr;
        // Windows 上缺微软 VC++ 运行库时 ctranslate2 建模型那一步直接崩（access violation），什么原因都不打印
        // （2026-11-30 Devin 的 Windows Server 2022 上实测）：再试一下 import onnxruntime，缺运行库时它会报 DLL load failed
        if cfg!(windows) && !why.contains("DLL load failed") {
            if let Ok(py) = tools.path(Tool::Python) {
                if let Some((_, e)) = crate::whisper_setup::import_check(&py).await {
                    why.push('\n');
                    why.push_str(&e);
                }
            }
        }
        bail!(crate::whisper_setup::whisper_failure(st.code(), &why));
    }
    on(1.0);
    Ok((cues, language))
}

/// 用设置里的「AI 模型」（OpenAI 兼容接口，llm.rs）逐批翻译，保持时间轴不变。
pub async fn translate(core: &Core, cues: &[Cue], to: &str) -> Result<Vec<Cue>> {
    let s = core.settings();
    if s.llm_base_url.trim().is_empty() {
        bail!(tr!("还没有设置 AI 模型，在设置里填一个 OpenAI 兼容的地址（本地 Ollama 也可以）"));
    }
    if s.llm_model.trim().is_empty() {
        bail!(tr!("还没有填 AI 模型的名字，在设置里填上（比如 deepseek-flash、qwen2.5）"));
    }
    let llm = crate::llm::Llm::from_settings(&s).expect("地址和模型都有");
    translate_with(&crate::net::model_client(&s), &llm, cues, to).await
}

pub use crate::llm::Llm;

/// 一批最多多少条。太多模型容易漏行，太少请求次数多。
const BATCH: usize = 40;

/// 解析模型回来的「编号<TAB>译文」。容忍「1. 译文」「1: 译文」「[1] 译文」和代码块包裹。
pub fn parse_numbered(text: &str) -> std::collections::HashMap<usize, String> {
    let re = regex::Regex::new(r"^\s*\[?(\d+)\]?\s*(?:\t|[.:：、)）]\s*|\s+)(.*)$").unwrap();
    let mut map = std::collections::HashMap::new();
    for l in text.lines() {
        if l.trim_start().starts_with("```") {
            continue;
        }
        if let Some(c) = re.captures(l) {
            let t = c[2].trim();
            if let (Ok(n), false) = (c[1].parse::<usize>(), t.is_empty()) {
                map.entry(n).or_insert_with(|| t.to_string());
            }
        }
    }
    map
}

pub async fn translate_with(http: &reqwest::Client, llm: &Llm, cues: &[Cue], to: &str) -> Result<Vec<Cue>> {
    let mut out = Vec::with_capacity(cues.len());
    for chunk in cues.chunks(BATCH) {
        let numbered: String = chunk.iter().enumerate().map(|(i, c)| format!("{}\t{}\n", i + 1, c.text.replace('\n', " "))).collect();
        // 给模型看的提示词：只用英文，不跟界面语言（docs/I18N.md 第 1 节）
        let system = format!("You are a subtitle translator. Translate each subtitle line the user sends into {to}. Each line is in the form \"number<TAB>original text\". Reply in the same form, \"number<TAB>translation\", keeping the numbers and the number of lines unchanged. Don't merge or split lines, and don't output anything else.");
        let r = crate::llm::chat(http, llm, &crate::llm::Chat::new(system, vec![crate::llm::Part::Text(numbered)])).await?;
        let map = parse_numbered(&r.text);
        for (i, c) in chunk.iter().enumerate() {
            out.push(Cue { start: c.start, end: c.end, text: map.get(&(i + 1)).cloned().unwrap_or_else(|| c.text.clone()) });
        }
    }
    Ok(out)
}

/// 完整流程：取字幕 → 可选翻译 → 写文件 → 写回素材库。
pub async fn run(core: &Core, asset_id: i64, url: &str, media: &Path, o: &SubOpts, mut on: impl FnMut(f64)) -> Result<SubResult> {
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("subs-{asset_id}-{}", crate::util::now_ms()));
    let model = o.model.clone().unwrap_or_else(|| core.settings().whisper_model);
    let (cues, lang, source) = match o.source {
        Source::Platform => {
            let (c, l) = platform(core, url, o.language.as_deref(), &work).await?;
            (c, l, "platform")
        }
        Source::Whisper => {
            let (c, l) = whisper(core, media, o.language.as_deref(), &model, &mut on).await?;
            (c, l, "faster-whisper")
        }
        Source::Auto => match platform(core, url, o.language.as_deref(), &work).await {
            Ok((c, l)) => (c, l, "platform"),
            Err(_) => {
                let (c, l) = whisper(core, media, o.language.as_deref(), &model, &mut on).await?;
                (c, l, "faster-whisper")
            }
        },
    };
    let cues = match &o.translate_to {
        Some(to) => translate(core, &cues, to).await?,
        None => cues,
    };
    let (body, ext) = render(&cues, &o.format)?;
    // 语言代码来自 AI 助手的参数、识别结果：当文件名的一部分用，先清理（不许带 / \ 这类，免得写到别的目录去）
    let suffix = match &o.translate_to {
        Some(t) => format!(".{}", crate::util::cut_bytes(&crate::util::safe_name(t), 32)),
        None if !lang.is_empty() => format!(".{}", crate::util::cut_bytes(&crate::util::safe_name(&lang), 32)),
        None => String::new(),
    };
    let stem = media.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let out = crate::util::unique_path(media.with_file_name(crate::util::fit_name(&stem, &format!("{suffix}.{ext}"))));
    tokio::fs::write(&out, body).await?;
    core.lib.set_transcript(asset_id, &to_txt(&cues))?;
    core.emit(crate::model::Event::Library);
    Ok(SubResult { path: out, source, language: Some(lang).filter(|l| !l.is_empty()), cues: cues.len(), list: cues })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 集成和收尾第 3 项：语音识别跑到一半取消，Python 和它起的子进程（faster-whisper 的工作进程）都要结束，转出来的音频也删掉
    #[tokio::test]
    async fn cancel_whisper_kills_python() {
        use crate::tools::testkit;
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        // 假的 ffmpeg：把输出文件（最后一个参数）写出来；假的 Python：起一个子进程，报一次进度，然后一直等
        let ff = testkit::fake(dir.path(), "ffmpeg", "for a; do last=\"$a\"; done\nprintf RIFF > \"$last\"", "[IO.File]::WriteAllText($args[-1], 'RIFF')");
        let pidf = dir.path().join("py.pid");
        let py = testkit::fake(
            dir.path(),
            "python3",
            &format!("echo '{{\"type\":\"progress\",\"value\":0.1}}'\n{}", testkit::sh_wait_child(&pidf)),
            &format!("[Console]::Out.WriteLine('{{\"type\":\"progress\",\"value\":0.1}}')\n[Console]::Out.Flush()\n{}", testkit::ps_wait_child(&pidf)),
        );
        let snap = paths.data.join("models/models--Systran--faster-whisper-small/snapshots/x");
        std::fs::create_dir_all(&snap).unwrap();
        std::fs::write(snap.join("model.bin"), b"x").unwrap();
        let media = dir.path().join("a.mp4");
        std::fs::write(&media, b"x").unwrap();
        let core = Core::open(crate::queue::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ffmpegPath": ff.display().to_string(), "pythonPath": py.display().to_string()})).unwrap();
        let id = core.new_task_id();
        let c2 = core.clone();
        let task = tokio::spawn(async move {
            let c3 = c2.clone();
            c2.run_task_as(id, "subtitle", "测试".into(), None, |rep| async move { whisper(&c3, &media, None, "small", |p| rep.pct(p)).await.map(|_| serde_json::json!({})) }).await
        });
        let pids = testkit::read_pids(&pidf).await;
        assert!(std::fs::read_dir(&paths.work).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("whisper-")), "转出来的音频在 work/whisper-…");
        assert!(core.cancel_task(id));
        let r = task.await.unwrap();
        assert!(r.is_err(), "取消以后任务报 CANCELLED");
        for p in pids {
            assert!(testkit::gone(p).await, "取消以后 Python 或它的子进程（{p}）还在");
        }
        assert!(!std::fs::read_dir(&paths.work).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("whisper-")), "转出来的音频要删掉");
    }
    /// 插件菜单「字幕」那一条：任务自己说现在在做什么，不翻译的没有「正在翻译」（原来界面按进度猜，快结束时闪「正在翻译字幕…」，发版前审查第 8 项）；
    /// 中文长标题拼上「.语言.srt」也存得下（原来 360 字节，Linux、macOS 上都超过单个文件名的 255 字节，第 3 项）
    #[tokio::test]
    async fn url_subs_say_what_they_do() {
        use crate::tools::testkit;
        use std::sync::{Arc, Mutex};
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let out = dir.path().join("out");
        // 假的 yt-dlp：往 -P 给的文件夹里写一条字幕
        let yt = testkit::fake(
            dir.path(),
            "yt-dlp",
            "for a; do case \"$a\" in --list-impersonate-targets) exit 0;; esac; done\nprev=\"\"; for a; do if [ \"$prev\" = \"-P\" ]; then d=\"$a\"; fi; prev=\"$a\"; done\nprintf 'WEBVTT\\n\\n00:00:01.000 --> 00:00:02.000\\nhello\\n' > \"$d/sub.en.vtt\"",
            "if ($args -contains '--list-impersonate-targets') { exit 0 }\n$i = [Array]::IndexOf($args, '-P')\n[IO.File]::WriteAllText((Join-Path $args[$i + 1] 'sub.en.vtt'), \"WEBVTT`n`n00:00:01.000 --> 00:00:02.000`nhello`n\")",
        );
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": yt.display().to_string(), "proxyMode": "none", "saveDir": out.display().to_string()})).unwrap();
        let title = "中".repeat(130);
        let run = |translate: bool| {
            let core = core.clone();
            let title = title.clone();
            async move {
                let notes = Arc::new(Mutex::new(Vec::<String>::new()));
                let n2 = notes.clone();
                let o = UrlSubs { url: "https://example.com/v/1".into(), code: "en".into(), title: Some(title), translate, ..Default::default() };
                let r = from_url(&core, o, move |_, n| {
                    let mut v = n2.lock().unwrap();
                    if v.last().map(String::as_str) != Some(n) {
                        v.push(n.to_string());
                    }
                })
                .await;
                let v = notes.lock().unwrap().clone();
                (r, v)
            }
        };
        let (r, notes) = run(false).await;
        let r = r.unwrap();
        assert_eq!(notes, vec!["正在下载字幕…", "正在保存字幕…"]);
        let file = r["file"].as_str().unwrap().to_string();
        assert!(file.ends_with(".en.srt") && file.len() <= 255 && file.starts_with("中中中"), "{file}：{} 字节", file.len());
        assert!(out.join(&file).is_file());
        // 翻译：先下、再翻、再存（假的 AI 模型把每行都译成「你好」）
        let (url, _) = crate::llm::testkit::serve(Arc::new(|_: &serde_json::Value| (200, "1\t你好".to_string()))).await;
        core.patch_settings(&serde_json::json!({"llmBaseUrl": url, "llmModel": "m"})).unwrap();
        let (r, notes) = run(true).await;
        assert_eq!(notes, vec!["正在下载字幕…", "正在翻译字幕…", "正在保存字幕…"]);
        assert_eq!(r.unwrap()["text"], "你好");
    }
    /// 素材库「生成字幕」没指定语言时挑哪一条：人工字幕、界面语言优先；短代码只看这门语言
    #[test]
    fn pick() {
        let t = |code: &str, auto: bool| Track { code: code.into(), name: code.into(), auto };
        let list = vec![t("en", false), t("zh-Hans", false), t("ja-orig", true)];
        assert_eq!(pick_track(&list, None, "zh-CN").unwrap().code, "zh-Hans");
        assert_eq!(pick_track(&list, None, "ko").unwrap().code, "en");
        assert_eq!(pick_track(&list, Some("ja"), "zh-CN").unwrap().code, "ja-orig");
        assert!(pick_track(&list, Some("fr"), "zh-CN").is_none());
        let auto = vec![t("ko-orig", true)];
        assert_eq!(pick_track(&auto, None, "zh-CN").unwrap().code, "ko-orig");
        assert!(pick_track(&[], None, "en").is_none());
    }

    #[test]
    fn roundtrip() {
        let c = vec![Cue { start: 107.0, end: 110.5, text: "What brings you to the land of the gatekeepers?".into() }, Cue { start: 3723.25, end: 3724.0, text: "A dragon.".into() }];
        let srt = to_srt(&c);
        assert!(srt.contains("00:01:47,000 --> 00:01:50,500"));
        assert!(srt.contains("01:02:03,250"));
        assert_eq!(parse(&srt), c);
        let vtt = to_vtt(&c);
        assert!(vtt.starts_with("WEBVTT"));
        assert_eq!(parse(&vtt), c);
        assert_eq!(to_txt(&c), "What brings you to the land of the gatekeepers?\nA dragon.");
    }
    #[test]
    fn youtube_auto() {
        let v = "WEBVTT\nKind: captions\n\n00:00:01.000 --> 00:00:02.000 align:start position:0%\nhello<00:00:01.500><c> world</c>\n\n00:00:02.000 --> 00:00:03.000\nhello world\n\n";
        let c = parse(v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].text, "hello world");
        assert_eq!(c[0].end, 3.0);
    }
    #[test]
    fn site_tracks() {
        let v = serde_json::json!({
            "subtitles": {"en": [{"ext": "vtt", "name": "English"}], "de": [{"ext": "vtt", "name": "Deutsch"}], "live_chat": [{}]},
            "automatic_captions": {"en-orig": [{"ext": "vtt", "name": "English (Original)"}], "fr": [{"name": "French"}], "ja": [{}], "ko": [{}], "es": [{}], "it": [{}], "pt": [{}]}
        });
        let t = tracks_from_info(&v);
        // 人工字幕 de、en；自动字幕只列原始语言，而且英文已经有人工字幕，不再列
        assert_eq!(t.iter().map(|x| x.code.as_str()).collect::<Vec<_>>(), vec!["de", "en"]);
        assert!(t.iter().all(|x| !x.auto));
        let v = serde_json::json!({"automatic_captions": {"zh-Hans-orig": [{"name": "Chinese (Simplified) (Original)"}], "en": [{}], "de": [{}], "fr": [{}], "ja": [{}], "ko": [{}], "es": [{}]}});
        let t = tracks_from_info(&v);
        assert_eq!(t, vec![Track { code: "zh-Hans-orig".into(), name: "Chinese (Simplified)".into(), auto: true }]);
        assert!(tracks_from_info(&serde_json::json!({"title": "x"})).is_empty());
    }
    /// B 站的 AI 字幕：yt-dlp 给的代码是 ai-zh、ai-en（放在人工字幕里、没有名字），语言取成了「ai」：
    /// 插件里显示成「ai（ZH）」，排序、「翻译成」、挑哪一条都错（发版前审查第 4 项）。现在去掉 ai- 再取语言，算自动生成
    #[test]
    fn bilibili_ai_tracks() {
        let v = serde_json::json!({"subtitles": {"danmaku": [{"ext": "xml"}], "ai-zh": [{"ext": "srt"}], "ai-en": [{"ext": "srt"}], "zh-CN": [{"ext": "srt"}]}});
        let t = tracks_from_info(&v);
        // 人工的 CC 字幕在前，AI 字幕算自动生成，名字是去掉 ai- 的代码（界面再加「自动生成」），弹幕不算字幕
        assert_eq!(t, vec![
            Track { code: "zh-CN".into(), name: "zh-CN".into(), auto: false },
            Track { code: "ai-en".into(), name: "en".into(), auto: true },
            Track { code: "ai-zh".into(), name: "zh".into(), auto: true },
        ]);
        assert_eq!((lang_base("ai-zh"), lang_base("AI-en"), lang_base("zh-Hans"), lang_base("ai"), lang_base("en-orig")), ("zh".into(), "en".into(), "zh".into(), "ai".into(), "en".into()));
        // 界面是中文：有人工的中文 CC 时挑它；只有 AI 字幕时挑 ai-zh（原来语言取成「ai」，挑成了第一条）
        assert_eq!(pick_track(&t, None, "zh-CN").unwrap().code, "zh-CN");
        let ai = tracks_from_info(&serde_json::json!({"subtitles": {"ai-en": [{}], "ai-zh": [{}]}}));
        assert_eq!(pick_track(&ai, None, "zh-CN").unwrap().code, "ai-zh", "都是自动生成时界面语言那条优先");
        assert_eq!(pick_track(&ai, None, "ko").unwrap().code, "ai-en", "都对不上界面语言时照列表顺序取第一条");
        assert_eq!(pick_track(&ai, Some("zh"), "en").unwrap().code, "ai-zh");
        assert_eq!(pick_track(&ai, Some("en"), "zh-CN").unwrap().code, "ai-en");
    }
    #[test]
    fn numbered() {
        let m = parse_numbered("```\n1\t你好\n2. 世界\n3：第三行\n[4] 四\n5 五\n6\t\n```");
        assert_eq!(m[&1], "你好");
        assert_eq!(m[&2], "世界");
        assert_eq!(m[&3], "第三行");
        assert_eq!(m[&4], "四");
        assert_eq!(m[&5], "五");
        assert!(!m.contains_key(&6));
    }
    #[test]
    fn endpoint() {
        let l = |u: &str| Llm { base_url: u.into(), model: "m".into(), api_key: String::new() }.endpoint();
        assert_eq!(l("https://api.openai.com/v1/"), "https://api.openai.com/v1/chat/completions");
        assert_eq!(l("http://x/v1/chat/completions"), "http://x/v1/chat/completions");
    }

    /// 本机起一个假的 OpenAI 兼容接口：按「编号<TAB>原文」回「编号<TAB>[译]原文」，
    /// 检查分批、鉴权头、时间轴不变，以及漏行时保留原文。
    #[tokio::test]
    async fn translate_mock_server() {
        use axum::{extract::State, http::HeaderMap, routing::post, Json, Router};
        use std::sync::{Arc, Mutex};
        type Seen = Arc<Mutex<Vec<(Option<String>, String, usize)>>>;
        async fn chat(State(seen): State<Seen>, h: HeaderMap, Json(v): Json<serde_json::Value>) -> Json<serde_json::Value> {
            let user = v["messages"][1]["content"].as_str().unwrap_or("").to_string();
            let lines: Vec<&str> = user.lines().collect();
            seen.lock().unwrap().push((h.get("authorization").map(|x| x.to_str().unwrap().to_string()), v["model"].as_str().unwrap().to_string(), lines.len()));
            // 故意漏掉编号 3 的那一行
            let reply: String = lines.iter().filter_map(|l| l.split_once('\t')).filter(|(n, _)| *n != "3").map(|(n, t)| format!("{n}\t[译]{t}\n")).collect();
            Json(serde_json::json!({"choices": [{"message": {"role": "assistant", "content": reply}}]}))
        }
        let seen: Seen = Default::default();
        let app = Router::new().route("/v1/chat/completions", post(chat)).with_state(seen.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let cues: Vec<Cue> = (0..45).map(|i| Cue { start: i as f64, end: i as f64 + 0.8, text: format!("line {i}\nsecond") }).collect();
        let llm = Llm { base_url: format!("http://127.0.0.1:{port}/v1"), model: "test-model".into(), api_key: "sk-test".into() };
        let out = translate_with(&reqwest::Client::new(), &llm, &cues, "中文").await.unwrap();
        assert_eq!(out.len(), 45);
        assert_eq!(out[0].text, "[译]line 0 second");
        assert_eq!((out[44].start, out[44].end), (44.0, 44.8));
        assert_eq!(out[44].text, "[译]line 44 second");
        // 漏掉的行保留原文（每批的第 3 行）
        assert_eq!(out[2].text, "line 2\nsecond");
        assert_eq!(out[42].text, "line 42\nsecond");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], (Some("Bearer sk-test".into()), "test-model".into(), 40));
        assert_eq!(seen[1].2, 5);
        // 服务报错时给出人话
        let bad = Llm { base_url: format!("http://127.0.0.1:{port}/nope"), model: "m".into(), api_key: String::new() };
        let e = translate_with(&reqwest::Client::new(), &bad, &cues[..1], "中文").await.unwrap_err().to_string();
        assert!(e.contains("404"), "{e}");
    }
}
