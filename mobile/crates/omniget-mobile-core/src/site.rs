//! 复刻整站：在这台电脑上回放插件录下的网站（docs/DESIGN.md 第 8 节「复刻整站」）。
//!
//! 插件用 Chrome 的调试接口（CDP）把打开网页时浏览器真拿到的每一份响应原样录下来（`extension/lib/clone.js`），
//! 文件夹里是 `omniget-site.json`（清单）、`files/<主机>/<路径>`（响应原文）、`snapshots/`（每一页的定格版）、`shots/`（整页截图）。
//! 打开时在 127.0.0.1 的随机端口起一个小服务：
//! - 第一次打开任何地址回一个引导页：注册 Service Worker（`/__omniget_sw.js`），注册好刷新一次；
//! - Service Worker 拦下网页发出的所有请求（主站的、别的域名的），按「方法 + 网址 + 请求体 hash」问这里（`/__omniget/r`），
//!   回录下的那一份；没录到的回 404，不联网（原站的统计、追踪不会把访问报回去，也保证真的是离线）；
//! - 主站 HTML 里指向原站自己的绝对地址改成相对地址（点链接留在本机），去掉 CSP 和 integrity（地址和字节换过了，留着会被浏览器拦）；
//! - 只认 `Host: 127.0.0.1:<端口>`（挡 DNS 重绑定：别的网页把自己的域名解析到 127.0.0.1 来读），不加 CORS 头；
//! - 访问令牌：每次起服务生成一个随机令牌，`open()` 给的入口地址 `/__omniget/enter?t=<令牌>&to=<第一页>` 换成 HttpOnly、SameSite=Strict 的 cookie
//!   再跳到第一页，之后每个请求都核对 cookie（或者 `x-omniget-token` 头，插件的 AI 复刻页用）。这台电脑上别的程序、别的账号连得上端口也读不到录下的东西
//!   （复刻时带着登录状态，私密页面也录下来了）；
//! - 视频这类分段读的（`Range`）：录下的是完整文件就按要的那一段回 206 + Content-Range（Chrome 放 `<video>` 先要 `bytes=0-`，回 206 却没有 Content-Range 当成放不了）。
//!
//! 已知做不到：WebSocket、跨域 iframe 里的网页不经过 Service Worker；依赖当前时间、随机数的内容回放时可能不一样；
//! 检查 `location.hostname` 的网页（只许在自己域名上运行）会不工作；没录到的交互没有数据；录的时候没读完的视频（只录到前面一截）放不全。

use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use axum::Router;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use url::Url;

/// 清单的文件名（复刻文件夹的根上）
pub const MANIFEST: &str = "omniget-site.json";

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Manifest {
    pub version: u32,
    /// 第一页的源（`https://aside.com`）
    pub origin: String,
    /// 第一页的网址
    pub start: String,
    pub title: String,
    pub pages: Vec<Page>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Page {
    pub url: String,
    pub title: String,
    /// 这一页的定格版（`snapshots/p01.html`），没存成的是空的
    pub snapshot: String,
    /// 整页截图（`shots/p01.jpg`）
    pub shot: String,
    /// 网页大纲（`outline/p01.json`，extension/lib/outline.js），AI 复刻用
    pub outline: String,
}

/// 录下的一个请求和它的响应
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Entry {
    /// 方法
    pub m: String,
    /// 网址（不含 # 后面）
    pub u: String,
    /// 请求体的 SHA-256（十六进制）；没有请求体是空的
    pub b: String,
    /// 状态码
    pub s: u16,
    /// Content-Type
    pub t: String,
    /// 跳转到哪（3xx）
    pub loc: String,
    /// 响应原文在文件夹里的相对路径；没有响应体（204、取不到的）是空的
    pub f: String,
    /// 录的时候响应的 Content-Range（206 才有，`bytes 0-26287/26288`）；旧版录的没有
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cr: String,
}

impl Manifest {
    pub fn load(dir: &Path) -> Result<Manifest> {
        let b = std::fs::read(dir.join(MANIFEST)).with_context(|| format!("read {}", dir.join(MANIFEST).display()))?;
        match serde_json::from_slice(&b) {
            Ok(m) => Ok(m),
            // 旧版插件写的清单里可能有孤立的代理项转义（标题、简介截在 emoji 中间）：换成 U+FFFD 再读，已经录下的复刻照样打得开
            Err(e) => {
                let s = std::str::from_utf8(&b).map_err(|_| anyhow::anyhow!(e.to_string()))?;
                serde_json::from_str(&crate::util::fix_lone_surrogates(s)).map_err(|_| e.into())
            }
        }
    }
}

/// 网址统一成一个样子：去掉 # 后面。读不了的原样
fn norm(u: &str) -> String {
    match Url::parse(u) {
        Ok(mut x) => {
            x.set_fragment(None);
            x.to_string()
        }
        Err(_) => u.to_string(),
    }
}

/// 同一个路径、不看参数时的键：源 + 路径
fn path_key(u: &str) -> Option<String> {
    let x = Url::parse(u).ok()?;
    Some(format!("{}{}", x.origin().ascii_serialization(), x.path()))
}

/// 路径结尾有没有斜杠的另一种写法（`/docs` ↔ `/docs/`）
fn slash_variant(u: &str) -> Option<String> {
    let mut x = Url::parse(u).ok()?;
    let p = x.path().to_string();
    if p == "/" {
        return None;
    }
    x.set_path(&if let Some(s) = p.strip_suffix('/') { s.to_string() } else { format!("{p}/") });
    Some(x.to_string())
}

struct Site {
    dir: PathBuf,
    m: Manifest,
    /// 主站的源（`https://aside.com`）
    origin: String,
    /// (方法, 网址) → 清单里的几条
    exact: HashMap<(String, String), Vec<usize>>,
    /// (方法, 源 + 路径) → 清单里的几条（参数不一样时按参数最接近的挑）
    by_path: HashMap<(String, String), Vec<usize>>,
    /// 只认这个 Host
    host: String,
    sw: String,
    /// 这次起服务生成的访问令牌
    token: String,
    /// 放令牌的 cookie 名字：cookie 不分端口，同时开着几个复刻时各用各的
    cookie: String,
}

impl Site {
    fn new(dir: PathBuf, m: Manifest, port: u16, token: String) -> Site {
        let origin = Url::parse(&m.start).map(|u| u.origin().ascii_serialization()).unwrap_or_else(|_| m.origin.clone());
        let mut exact: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut by_path: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, e) in m.entries.iter().enumerate() {
            let method = e.m.to_ascii_uppercase();
            exact.entry((method.clone(), norm(&e.u))).or_default().push(i);
            if let Some(k) = path_key(&e.u) {
                by_path.entry((method, k)).or_default().push(i);
            }
        }
        let sw = SW.replace("%MAIN%", &serde_json::to_string(&origin).unwrap_or_default());
        Site { dir, m, origin, exact, by_path, host: format!("127.0.0.1:{port}"), sw, token, cookie: format!("omniget_site_{port}") }
    }

    /// 请求带的令牌对不对：cookie（浏览器里打开的网页、Service Worker）或者 `x-omniget-token` 头（插件的 AI 复刻页）
    fn authed(&self, h: &HeaderMap) -> bool {
        if h.get("x-omniget-token").and_then(|v| v.to_str().ok()).is_some_and(|t| same(t, &self.token)) {
            return true;
        }
        h.get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|kv| kv.trim().split_once('='))
            .any(|(k, v)| k == self.cookie && same(v, &self.token))
    }

    /// 找录下的那一份：同方法同网址（请求体一样的优先）→ 结尾斜杠的另一种写法 → HEAD 当 GET →
    /// 同路径、参数最接近的（时间戳之类的参数每次都不一样；只给网页里的请求用，打开网页要网址对得上，免得给错页面）
    fn find(&self, m: &str, u: &str, b: &str, nav: bool) -> Option<&Entry> {
        let u = norm(u);
        let mut methods = vec![m.to_ascii_uppercase()];
        if methods[0] == "HEAD" {
            methods.push("GET".into());
        }
        for method in &methods {
            let mut urls = vec![u.clone()];
            urls.extend(slash_variant(&u));
            for x in &urls {
                if let Some(v) = self.exact.get(&(method.clone(), x.clone())) {
                    // 跳回自己的（Chrome 内部的 307、HSTS）不算；请求体一样的优先，有内容的比跳转优先
                    let v: Vec<usize> = v.iter().copied().filter(|&i| !self.self_redirect(&self.m.entries[i])).collect();
                    let pick = |ok: &dyn Fn(&Entry) -> bool| v.iter().copied().find(|&i| ok(&self.m.entries[i]));
                    let i = pick(&|e| e.b == b && !is_redirect(e)).or_else(|| pick(&|e| e.b == b)).or_else(|| pick(&|e| !is_redirect(e))).or_else(|| v.first().copied());
                    if let Some(i) = i {
                        return Some(&self.m.entries[i]);
                    }
                }
            }
        }
        if nav {
            return None;
        }
        let want = Url::parse(&u).ok()?;
        let pairs: Vec<(String, String)> = want.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        let v = self.by_path.get(&(methods[0].clone(), path_key(&u)?))?;
        v.iter()
            .map(|&i| {
                let e = &self.m.entries[i];
                let theirs: Vec<(String, String)> = Url::parse(&e.u).map(|x| x.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect()).unwrap_or_default();
                // 一样的参数加分，名字一样值不一样的不扣，只有一边有的扣分；请求体一样再加分
                let same = pairs.iter().filter(|p| theirs.contains(p)).count() as i64;
                let names = |a: &[(String, String)], b: &[(String, String)]| a.iter().filter(|p| !b.iter().any(|q| q.0 == p.0)).count() as i64;
                let score = same * 2 - names(&pairs, &theirs) - names(&theirs, &pairs) + if e.b == b { 1 } else { 0 };
                (score, i)
            })
            .max_by_key(|&(score, i)| (score, std::cmp::Reverse(i)))
            .map(|(_, i)| &self.m.entries[i])
    }

    /// 跳回自己（去掉 # 以后网址一样）的跳转：录下来回放会转圈
    fn self_redirect(&self, e: &Entry) -> bool {
        is_redirect(e) && Url::parse(&e.u).and_then(|b| b.join(&e.loc)).map(|x| norm(x.as_str()) == norm(&e.u)).unwrap_or(false)
    }

    /// 清单里写的相对路径 → 文件夹里的文件（不许跑出文件夹）
    fn file(&self, rel: &str) -> Option<PathBuf> {
        let p = Path::new(rel);
        if rel.is_empty() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
            return None;
        }
        Some(self.dir.join(p))
    }

    /// 主站 HTML：链接里指向原站自己的绝对地址改成相对地址，去掉 CSP 和 integrity（脚本、样式里面不动）
    fn rewrite_html(&self, html: &str) -> String {
        rewrite_html(html, &self.origin)
    }
}

fn is_redirect(e: &Entry) -> bool {
    (300..400).contains(&e.s) && !e.loc.is_empty()
}

fn host_of(origin: &str) -> String {
    Url::parse(origin).ok().and_then(|u| u.host_str().map(|h| match u.port() {
        Some(p) => format!("{h}:{p}"),
        None => h.to_string(),
    })).unwrap_or_default()
}

/// 见 `Site::rewrite_html`。`href="https://aside.com/x"` → `href="/x"`，`href="https://aside.com"` → `href="/"`；`https://aside.com.evil.com` 这种不动。
/// 只改 `<script>`、`<style>` 外面的标记：Next.js 这类网站把页面数据写在脚本里，按字节数分段（`1a:T4f2,` 后面跟 0x4f2 个字节），
/// 改了里面的网址长度就对不上，整页报错（aside.com 回放出来是「This page couldn't load」）。图片、脚本的地址不用改：它们都经过 Service Worker
pub fn rewrite_html(html: &str, origin: &str) -> String {
    let host = regex::escape(&host_of(origin));
    if host.is_empty() {
        return html.to_string();
    }
    let link = regex::Regex::new(&format!(r#"(?i)(\s(?:href|action|formaction)\s*=\s*["']?)(?:https?:)?//{host}([/?#"'\s>]|$)"#)).unwrap();
    let csp = regex::Regex::new(r#"(?is)<meta[^>]+http-equiv\s*=\s*["']?content-security-policy[^>]*>"#).unwrap();
    let sri = regex::Regex::new(r#"(?i)\s+integrity\s*=\s*("[^"]*"|'[^']*')"#).unwrap();
    let fix = |part: &str| -> String {
        let out = link.replace_all(part, |c: &regex::Captures| match &c[2] {
            x @ ("/" | "?" | "#") => format!("{}{x}", &c[1]),
            x => format!("{}/{x}", &c[1]),
        });
        let out = csp.replace_all(&out, "");
        sri.replace_all(&out, "").into_owned()
    };
    // 按 <script>…</script>、<style>…</style> 切开，只改外面
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(k) = ["<script", "<style"].iter().filter_map(|t| lower[at..].find(t).map(|p| (at + p, *t))).min_by_key(|x| x.0) {
        let (start, tag) = k;
        let Some(open_end) = lower[start..].find('>').map(|p| start + p + 1) else { break };
        let close = format!("</{}", &tag[1..]);
        let end = lower[open_end..].find(&close).map(|p| open_end + p).unwrap_or(html.len());
        out.push_str(&fix(&html[at..open_end]));
        out.push_str(&html[open_end..end]);
        at = end;
    }
    out.push_str(&fix(&html[at..]));
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 令牌比较不因为前几位对上而快一点（和桌面端 media_server.rs 一样）
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `Range: bytes=…` 解析成 [start, end]（含两端），和桌面端 media_server.rs 的同一套：没有 Range 是 Ok(None)；格式不认、超出大小是 Err（回 416）。
/// 多段（逗号分开）只取第一段：播放器只会要一段
fn parse_range(h: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = h else { return Ok(None) };
    let spec = h.trim().strip_prefix("bytes=").ok_or(())?.split(',').next().unwrap_or("").trim();
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (a, b) = (a.trim(), b.trim());
    if len == 0 {
        return Err(());
    }
    let r = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 {
            return Err(());
        }
        (len.saturating_sub(n), len - 1)
    } else {
        let start: u64 = a.parse().map_err(|_| ())?;
        let end = if b.is_empty() { len - 1 } else { b.parse::<u64>().map_err(|_| ())?.min(len - 1) };
        if start > end || start >= len {
            return Err(());
        }
        (start, end)
    };
    Ok(Some(r))
}

/// 录下的 Content-Range（`bytes 0-26287/26288`）→ (起, 止, 总长)
fn parse_content_range(s: &str) -> Option<(u64, u64, u64)> {
    let (r, total) = s.trim().strip_prefix("bytes")?.trim().split_once('/')?;
    let (a, b) = r.split_once('-')?;
    let (a, b, total) = (a.trim().parse().ok()?, b.trim().parse().ok()?, total.trim().parse().ok()?);
    (a <= b && b < total).then_some((a, b, total))
}

/// 录下的响应体按请求的 Range 回：录下的是完整文件（200，或者 206 但 Content-Range 是从头到尾，旧版没记 Content-Range 的当完整的）时
/// 没要 Range 回 200 整个，要了回 206 + Content-Range；录下的只是一截时，要的那段在这一截里就从里面切，不然 416
fn ranged(status: StatusCode, ct: &str, body: Vec<u8>, recorded: &str, want: Option<&str>) -> Response {
    let len = body.len() as u64;
    let (a, b, total) = parse_content_range(recorded).unwrap_or((0, len.saturating_sub(1), len));
    let complete = a == 0 && total == len && (len == 0 || b == len - 1);
    let base = |st: StatusCode| Response::builder().status(st).header(header::CONTENT_TYPE, ct).header(header::CACHE_CONTROL, "no-store").header(header::ACCEPT_RANGES, "bytes");
    let unsatisfiable = || base(StatusCode::RANGE_NOT_SATISFIABLE).header(header::CONTENT_RANGE, format!("bytes */{total}")).body(Body::empty()).unwrap();
    if complete {
        return match parse_range(want, len) {
            Ok(None) => base(if status == StatusCode::PARTIAL_CONTENT { StatusCode::OK } else { status }).body(Body::from(body)).unwrap(),
            Ok(Some((s, e))) => base(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {s}-{e}/{len}")).body(Body::from(body[s as usize..=e as usize].to_vec())).unwrap(),
            Err(()) => unsatisfiable(),
        };
    }
    // 只录到一截（a..=b，总长 total）：只回落在这一截里的
    let (s, e) = match parse_range(want, total) {
        Ok(Some((s, e))) if s >= a && s <= b => (s, e.min(b)),
        Ok(None) => (a, b),
        _ => return unsatisfiable(),
    };
    let from = (s - a) as usize;
    let to = ((e - a) as usize).min(body.len().saturating_sub(1));
    if body.is_empty() || from > to {
        return unsatisfiable();
    }
    base(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, format!("bytes {s}-{}/{total}", a + to as u64)).body(Body::from(body[from..=to].to_vec())).unwrap()
}

fn is_html(t: &str) -> bool {
    let t = t.to_ascii_lowercase();
    t.starts_with("text/html") || t.starts_with("application/xhtml")
}

fn resp(status: StatusCode, ct: &str, body: impl Into<Body>) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, ct)
        .header(header::CACHE_CONTROL, "no-store")
        .body(body.into())
        .unwrap()
}

/// 浏览器第一次打开（还没有 Service Worker 管着）时的引导页：注册 Service Worker，注册好刷新一次
fn bootstrap(site: &Site) -> Response {
    let snap = site.m.pages.iter().find(|p| !p.snapshot.is_empty()).map(|p| p.snapshot.clone()).unwrap_or_default();
    let link = if snap.is_empty() { String::new() } else { format!(r#" <a href="/__omniget/{}">{}</a>"#, esc(&snap), esc(&crate::tr!("看定格版"))) };
    let no_sw = format!("{}{}", esc(&crate::tr!("这个浏览器打不开复刻的网站（它不支持 Service Worker，比如 Safari 的私密浏览）。")), link);
    let failed = format!("{}{}", esc(&crate::tr!("复刻的网站没能打开。")), link);
    let html = format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>{title}</title>
<style>html{{color-scheme:light dark}}body{{margin:0;height:100vh;display:grid;place-items:center;font:15px/1.6 -apple-system,system-ui,sans-serif;color:#666}}p{{max-width:32em;padding:0 24px;text-align:center}}</style></head>
<body><p id="m">{wait}</p><script>
const m = document.getElementById('m');
if (!('serviceWorker' in navigator)) m.innerHTML = {no_sw};
else navigator.serviceWorker.register('/__omniget_sw.js', {{ scope: '/' }}).then(() => navigator.serviceWorker.ready).then(() => location.reload()).catch(() => {{ m.innerHTML = {failed}; }});
</script></body></html>"#,
        title = esc(&site.m.title),
        wait = esc(&crate::tr!("正在打开复刻的网站…")),
        no_sw = serde_json::to_string(&no_sw).unwrap(),
        failed = serde_json::to_string(&failed).unwrap(),
    );
    resp(StatusCode::OK, "text/html; charset=utf-8", html)
}

/// 打开的网页没有录下来
fn missing_page(site: &Site, url: &str) -> Response {
    let html = format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>{t}</title>
<style>html{{color-scheme:light dark}}body{{margin:0;height:100vh;display:grid;place-items:center;font:15px/1.6 -apple-system,system-ui,sans-serif;color:#666}}div{{max-width:34em;padding:0 24px;text-align:center}}b{{color:CanvasText;font-size:17px}}</style></head>
<body><div><b>{t}</b><p>{why}</p><p><a href="/">{home}</a> · <a href="{url}" target="_blank" rel="noopener">{orig}</a></p></div></body></html>"#,
        t = esc(&crate::tr!("这一页没有录下来")),
        why = esc(&crate::tr!("复刻这个网站时没有打开过这一页，所以这里没有。")),
        home = esc(&crate::tr!("回到第一页")),
        orig = esc(&crate::tr!("打开原网页")),
        url = esc(url),
    );
    let _ = site;
    resp(StatusCode::NOT_FOUND, "text/html; charset=utf-8", html)
}

/// 回放的网页里不许加载别的域名的 iframe：iframe 里的网页不经过 Service Worker，会直接联网（统计、嵌入的视频）。
/// 回放服务把它放在 `x-omniget-csp` 里，Service Worker 照它给网页加上 CSP
const FRAME_CSP: &str = "frame-src 'self' data: blob:";

/// Service Worker：拦下网页发出的所有请求，问回放服务要录下的那一份。`%MAIN%` 换成主站的源
const SW: &str = r#"// OmniGet：回放复刻的网站（crates/omniget-mobile-core/src/site.rs）
const MAIN = %MAIN%;
const HERE = self.location.origin;
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', e => {
  const u = new URL(e.request.url);
  if (!/^https?:$/.test(u.protocol)) return;
  if (u.origin === HERE && u.pathname.startsWith('/__omniget')) return;
  e.respondWith(replay(e.request));
});
const hex = b => [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join('');
const toLocal = s => (s === MAIN || s.startsWith(MAIN + '/') || s.startsWith(MAIN + '?')) ? HERE + (s.slice(MAIN.length) || '/') : s;
async function replay(req) {
  const u = new URL(req.url);
  let orig = u.origin === HERE ? MAIN + u.pathname + u.search : req.url;
  let m = req.method, b = '';
  if (m !== 'GET' && m !== 'HEAD') {
    try { const buf = await req.clone().arrayBuffer(); if (buf.byteLength) b = hex(await crypto.subtle.digest('SHA-256', buf)); } catch (e) {}
  }
  const nav = req.mode === 'navigate' ? '1' : '';
  // 视频这类分段读的：Range 转过去，回 206 时带上 Content-Range（没有它 Chrome 当成放不了）
  const range = req.headers.get('range');
  for (let hop = 0; hop < 6; hop++) {
    const r = await fetch('/__omniget/r?' + new URLSearchParams({ u: orig, m, b, nav }), { cache: 'no-store', headers: range ? { 'x-omniget-range': range } : {} });
    const loc = r.headers.get('x-omniget-redirect');
    if (loc) {
      if (nav) return Response.redirect(toLocal(loc), 302);
      orig = loc; m = 'GET'; b = '';
      continue;
    }
    const h = new Headers();
    for (const k of ['content-type', 'content-range', 'accept-ranges', 'content-length']) {
      const v = r.headers.get(k);
      if (v) h.set(k, v);
    }
    const csp = r.headers.get('x-omniget-csp');
    if (csp) h.set('content-security-policy', csp);
    const empty = [204, 205, 304].includes(r.status) || m === 'HEAD';
    return new Response(empty ? null : r.body, { status: r.status, statusText: r.statusText, headers: h });
  }
  return new Response('', { status: 508 });
}
"#;

/// 没带令牌（别的程序直接连端口、收藏了回放地址以后再打开、OmniGet 重开过）：打开网页时给一句说明，别的请求回空的 403
fn locked(headers: &HeaderMap) -> Response {
    let page = headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok()) == Some("document")
        || headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|a| a.contains("text/html"));
    if !page {
        return resp(StatusCode::FORBIDDEN, "text/plain", "");
    }
    let html = format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>{t}</title>
<style>html{{color-scheme:light dark}}body{{margin:0;height:100vh;display:grid;place-items:center;font:15px/1.6 -apple-system,system-ui,sans-serif;color:#666}}div{{max-width:34em;padding:0 24px;text-align:center}}b{{color:CanvasText;font-size:17px}}</style></head>
<body><div><b>{t}</b><p>{why}</p></div></body></html>"#,
        t = esc(&crate::tr!("要从 OmniGet 打开")),
        why = esc(&crate::tr!("复刻的网站只给从 OmniGet 打开的浏览器看。在 OmniGet 的素材库里找到它，点「在浏览器中打开」。")),
    );
    resp(StatusCode::FORBIDDEN, "text/html; charset=utf-8", html)
}

/// 入口：`/__omniget/enter?t=<令牌>&to=<本机路径>`。令牌对就放进 cookie（HttpOnly、SameSite=Strict，只在这个端口用），跳到 to
fn enter(site: &Site, uri: &Uri) -> Response {
    let q: HashMap<String, String> = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()).into_owned().collect();
    if !q.get("t").is_some_and(|t| same(t, &site.token)) {
        return resp(StatusCode::FORBIDDEN, "text/plain", "");
    }
    // 只跳到本机的路径（`/x`），不跳到别处（`//evil.com`、`https://…`）
    let to = q.get("to").map(String::as_str).filter(|t| t.starts_with('/') && !t.starts_with("//") && !t.starts_with("/\\")).unwrap_or("/");
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, to)
        .header(header::SET_COOKIE, format!("{}={}; Path=/; HttpOnly; SameSite=Strict", site.cookie, site.token))
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .body(Body::empty())
        .unwrap()
}

async fn handle(State(site): State<Arc<Site>>, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    // 只认自己的 Host：别的网页把自己的域名解析到 127.0.0.1 来读（DNS 重绑定）时 Host 对不上
    if headers.get(header::HOST).and_then(|h| h.to_str().ok()) != Some(site.host.as_str()) {
        return resp(StatusCode::FORBIDDEN, "text/plain", "");
    }
    let path = uri.path();
    if path == "/__omniget/enter" {
        return enter(&site, &uri);
    }
    // 别的请求都要带令牌（cookie 或 x-omniget-token 头）
    if !site.authed(&headers) {
        return locked(&headers);
    }
    // 网页注册自己的 Service Worker 时也给它我们的（同一个作用域下后注册的会顶掉先注册的）
    if path == "/__omniget_sw.js" || headers.get("service-worker").and_then(|v| v.to_str().ok()) == Some("script") {
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .header("service-worker-allowed", "/")
            .body(Body::from(site.sw.clone()))
            .unwrap();
    }
    if path == "/__omniget/r" {
        let q: HashMap<String, String> = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()).into_owned().collect();
        let get = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
        let (u, nav) = (get("u"), get("nav") == "1");
        let Some(e) = site.find(if get("m").is_empty() { "GET" } else { get("m") }, u, get("b"), nav) else {
            if nav {
                return missing_page(&site, u);
            }
            let mut r = resp(StatusCode::NOT_FOUND, "text/plain", "");
            r.headers_mut().insert("x-omniget-missing", "1".parse().unwrap());
            return r;
        };
        if (300..400).contains(&e.s) && !e.loc.is_empty() {
            let to = Url::parse(&e.u).and_then(|b| b.join(&e.loc)).map(|x| x.to_string()).unwrap_or_else(|_| e.loc.clone());
            let mut r = resp(StatusCode::OK, "text/plain", "");
            if let Ok(v) = to.parse() {
                r.headers_mut().insert("x-omniget-redirect", v);
            }
            return r;
        }
        let status = match e.s {
            0 | 304 => StatusCode::OK,
            s => StatusCode::from_u16(s).unwrap_or(StatusCode::OK),
        };
        let ct = if e.t.is_empty() { "application/octet-stream" } else { e.t.as_str() };
        let body = match site.file(&e.f) {
            Some(f) => tokio::fs::read(&f).await.unwrap_or_default(),
            None => Vec::new(),
        };
        if is_html(ct) && e.u.starts_with(&site.origin) {
            let mut r = resp(status, ct, site.rewrite_html(&String::from_utf8_lossy(&body)));
            r.headers_mut().insert("x-omniget-csp", FRAME_CSP.parse().unwrap());
            return r;
        }
        // 分段读的（视频）、录的时候就是 206 的：按 Range 回（Service Worker 把网页请求的 Range 放在 x-omniget-range 里）
        let want = headers.get("x-omniget-range").and_then(|v| v.to_str().ok());
        if want.is_some() || status == StatusCode::PARTIAL_CONTENT {
            return ranged(status, ct, body, &e.cr, want);
        }
        return resp(status, ct, body);
    }
    // 复刻文件夹里的东西：清单、定格版、整页截图、网页大纲（AI 复刻读这些），AI 写出来的工程（/__omniget/project/，按普通网站给）
    if let Some(rest) = path.strip_prefix("/__omniget/") {
        if rest == "manifest" {
            return resp(StatusCode::OK, "application/json", serde_json::to_vec(&site.m).unwrap_or_default());
        }
        let ok = ["snapshots/", "shots/", "outline/", "project/"].iter().any(|p| rest.starts_with(p)) || rest == "project";
        let mut rest = percent_decode(rest);
        if rest == "project" || rest.ends_with('/') {
            rest = format!("{}/index.html", rest.trim_end_matches('/'));
        }
        if let (true, Some(f)) = (ok, site.file(&rest)) {
            if let Ok(b) = tokio::fs::read(&f).await {
                return resp(StatusCode::OK, mime_of(&rest), b);
            }
        }
        return resp(StatusCode::NOT_FOUND, "text/plain", "");
    }
    if method == Method::GET || method == Method::HEAD {
        return bootstrap(&site);
    }
    resp(StatusCode::NOT_FOUND, "text/plain", "")
}

/// 按扩展名的 Content-Type（复刻文件夹里自己的文件：定格版、截图、大纲、AI 写的工程）
fn mime_of(p: &str) -> &'static str {
    match p.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

/// 清单里一个网址录下的文件（AI 复刻往工程里复制图片、字体时用）：GET、跳回自己的不算，有内容的那一份
pub fn recorded_file(dir: &Path, m: &Manifest, url: &str) -> Option<PathBuf> {
    let u = norm(url);
    let e = m.entries.iter().find(|e| e.m.eq_ignore_ascii_case("GET") && norm(&e.u) == u && !e.f.is_empty())?;
    let p = Path::new(&e.f);
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(dir.join(p))
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// 一个起好的回放服务：地址（`http://127.0.0.1:<端口>`）、访问令牌、第一页在本机的路径
#[derive(Debug, Clone)]
pub struct Opened {
    pub base: String,
    pub token: String,
    pub start: String,
}

impl Opened {
    /// 打开 to（本机路径，`/`、`/__omniget/project/`）用的入口地址：先换 cookie 再跳过去
    pub fn url(&self, to: &str) -> String {
        let q: String = url::form_urlencoded::Serializer::new(String::new()).append_pair("t", &self.token).append_pair("to", to).finish();
        format!("{}/__omniget/enter?{q}", self.base)
    }
    /// 打开第一页的入口地址
    pub fn start_url(&self) -> String {
        self.url(&self.start)
    }
}

/// 已经打开的复刻：文件夹 → (地址, 令牌)（同一个复刻再打开用同一个端口：Service Worker 已经注册过了）
fn sites() -> &'static Mutex<HashMap<PathBuf, (String, String)>> {
    static S: OnceLock<Mutex<HashMap<PathBuf, (String, String)>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// 起一个复刻的回放服务（已经起过就用原来的，地址和令牌不变）
pub async fn serve(dir: &Path) -> Result<Opened> {
    let key = dir.canonicalize().with_context(|| format!("open {}", dir.display()))?;
    let m = Manifest::load(&key)?;
    if m.entries.is_empty() {
        bail!("{}", crate::tr!("这个复刻里没有录到东西"));
    }
    let start = Url::parse(&m.start).map(|u| format!("{}{}", u.path(), u.query().map(|q| format!("?{q}")).unwrap_or_default())).unwrap_or_else(|_| "/".into());
    if let Some((base, token)) = sites().lock().unwrap().get(&key).cloned() {
        return Ok(Opened { base, token, start });
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let token = random_hex(16);
    let site = Arc::new(Site::new(key.clone(), m, port, token.clone()));
    let app = Router::new().fallback(handle).with_state(site);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base = format!("http://127.0.0.1:{port}");
    sites().lock().unwrap().insert(key, (base.clone(), token.clone()));
    Ok(Opened { base, token, start })
}

/// 打开一个复刻：起回放服务，返回打开第一页用的入口地址（带令牌）
pub async fn open(dir: &Path) -> Result<String> {
    Ok(serve(dir).await?.start_url())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    fn entry(m: &str, u: &str, b: &str, s: u16, t: &str, loc: &str, f: &str) -> Entry {
        Entry { m: m.into(), u: u.into(), b: b.into(), s, t: t.into(), loc: loc.into(), f: f.into(), cr: String::new() }
    }

    #[test]
    fn rewrites_own_links_only() {
        let h = r#"<meta http-equiv="Content-Security-Policy" content="script-src 'self'"><a href="https://ex.com/about">a</a><a href="https://ex.com">h</a>
<a href="//ex.com/x?y=1">p</a><a href="https://ex.com.evil.com/">e</a><script src="https://cdn.ex.net/a.js" integrity="sha384-abc" crossorigin></script>
<SCRIPT>self.__next_f.push([1,"1a:T2c,<a href=\"https://ex.com/in-script\">x</a>"]);{"u":"https:\/\/ex.com\/api"}</SCRIPT><base href="https://ex.com/">
<style>.a{background:url(https://ex.com/bg.png)}</style><form action="https://ex.com/search"><img src="https://ex.com/a.png">"#;
        let o = rewrite_html(h, "https://ex.com");
        assert!(o.contains(r#"href="/about""#) && o.contains(r#"href="/""#) && o.contains(r#"href="/x?y=1""#) && o.contains(r#"action="/search""#), "{o}");
        assert!(o.contains("https://ex.com.evil.com/") && o.contains("https://cdn.ex.net/a.js") && o.contains(r#"<base href="/">"#), "{o}");
        assert!(!o.contains("integrity") && !o.contains("Content-Security-Policy"), "{o}");
        // 脚本、样式里面原样（Next.js 的分段长度不能变），图片地址不改（经过 Service Worker）
        assert!(o.contains(r#"<a href=\"https://ex.com/in-script\">"#) && o.contains(r#""u":"https:\/\/ex.com\/api""#), "{o}");
        assert!(o.contains("url(https://ex.com/bg.png)") && o.contains(r#"src="https://ex.com/a.png""#), "{o}");
    }

    #[tokio::test]
    async fn replays_recorded_site() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let w = |p: &str, b: &str| {
            let f = dir.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap();
        };
        w("files/ex.com/index.html", r#"<html><a href="https://ex.com/about">关于</a><script src="https://cdn.ex.net/a.js" integrity="sha384-x"></script></html>"#);
        w("files/ex.com/about/index.html", "<p>about</p>");
        w("files/cdn.ex.net/a.js", "console.log(1)");
        w("files/ex.com/api/one.json", r#"{"q":1}"#);
        w("files/ex.com/api/two.json", r#"{"q":2}"#);
        w("files/ex.com/data.json", r#"{"d":1}"#);
        w("snapshots/p01.html", "<p>定格</p>");
        let vid: Vec<u8> = (0u8..100).collect();
        std::fs::create_dir_all(dir.join("files/ex.com")).unwrap();
        std::fs::write(dir.join("files/ex.com/v.mp4"), &vid).unwrap();
        std::fs::write(dir.join("files/ex.com/part.mp4"), &vid[..40]).unwrap();
        let hash = |s: &str| hex::encode(sha2::Sha256::digest(s.as_bytes()));
        let m = Manifest {
            version: 1,
            origin: "https://ex.com".into(),
            start: "https://ex.com/".into(),
            title: "Ex".into(),
            pages: vec![Page { url: "https://ex.com/".into(), title: "Ex".into(), snapshot: "snapshots/p01.html".into(), shot: String::new(), outline: String::new() }],
            entries: vec![
                entry("GET", "https://ex.com/", "", 307, "", "https://ex.com/#x", ""),
                entry("GET", "https://ex.com/", "", 200, "text/html; charset=utf-8", "", "files/ex.com/index.html"),
                entry("GET", "https://ex.com/about", "", 200, "text/html", "", "files/ex.com/about/index.html"),
                entry("GET", "https://cdn.ex.net/a.js", "", 200, "text/javascript", "", "files/cdn.ex.net/a.js"),
                entry("POST", "https://ex.com/api", &hash(r#"{"n":1}"#), 200, "application/json", "", "files/ex.com/api/one.json"),
                entry("POST", "https://ex.com/api", &hash(r#"{"n":2}"#), 200, "application/json", "", "files/ex.com/api/two.json"),
                entry("GET", "https://ex.com/old", "", 301, "", "/about", ""),
                entry("GET", "https://ex.com/data.json?x=1&t=111", "", 200, "application/json", "", "files/ex.com/data.json"),
                entry("GET", "https://ex.com/../../etc/passwd", "", 200, "text/plain", "", "../../etc/passwd"),
                Entry { cr: "bytes 0-99/100".into(), ..entry("GET", "https://ex.com/v.mp4", "", 206, "video/mp4", "", "files/ex.com/v.mp4") },
                Entry { cr: "bytes 10-49/1000".into(), ..entry("GET", "https://ex.com/part.mp4", "", 206, "video/mp4", "", "files/ex.com/part.mp4") },
            ],
        };
        std::fs::write(dir.join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
        let o = serve(dir).await.unwrap();
        let start = open(dir).await.unwrap();
        assert!(o.base.starts_with("http://127.0.0.1:") && o.token.len() == 32, "{o:?}");
        assert_eq!(start, format!("{}/__omniget/enter?t={}&to=%2F", o.base, o.token));
        // 同一个复刻再打开：同一个端口、同一个令牌
        assert_eq!(open(dir).await.unwrap(), start);
        let base = o.base.clone();
        let port = base.rsplit(':').next().unwrap().to_string();
        let cookie = format!("omniget_site_{port}={}", o.token);
        let c = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let get = |p: &str| c.get(format!("{base}{p}")).header(header::COOKIE, cookie.clone()).send();
        let r = |q: &[(&str, &str)]| {
            let qs: String = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(q).finish();
            c.get(format!("{base}/__omniget/r?{qs}")).header(header::COOKIE, format!("other=1; {cookie}")).send()
        };

        // 令牌：入口换 cookie 再跳到第一页；令牌不对、没带 cookie 一律 403（别的程序、别的账号连得上端口也读不到）
        let ent = c.get(&start).send().await.unwrap();
        assert_eq!(ent.status(), 302);
        assert_eq!(ent.headers()["location"], "/");
        let set = ent.headers()["set-cookie"].to_str().unwrap();
        assert!(set.starts_with(&cookie) && set.contains("HttpOnly") && set.contains("SameSite=Strict") && set.contains("Path=/"), "{set}");
        assert_eq!(c.get(o.url("//evil.example/x")).send().await.unwrap().headers()["location"], "/");
        assert_eq!(c.get(o.url("/__omniget/project/")).send().await.unwrap().headers()["location"], "/__omniget/project/");
        assert_eq!(c.get(format!("{base}/__omniget/enter?t=00&to=%2F")).send().await.unwrap().status(), 403);
        for p in ["/", "/__omniget/manifest", "/__omniget_sw.js", "/__omniget/r?u=https%3A%2F%2Fex.com%2F&m=GET", "/__omniget/snapshots/p01.html"] {
            assert_eq!(c.get(format!("{base}{p}")).send().await.unwrap().status(), 403, "{p}");
            let wrong = c.get(format!("{base}{p}")).header(header::COOKIE, format!("omniget_site_{port}=00000000000000000000000000000000")).send().await.unwrap();
            assert_eq!(wrong.status(), 403, "{p}");
        }
        // 别的端口的 cookie（cookie 不分端口）不算
        let other = c.get(format!("{base}/__omniget/manifest")).header(header::COOKIE, format!("omniget_site_1={}", o.token)).send().await.unwrap();
        assert_eq!(other.status(), 403);
        let page = c.get(format!("{base}/x")).header(header::ACCEPT, "text/html").send().await.unwrap();
        assert_eq!(page.status(), 403);
        assert!(page.text().await.unwrap().contains("要从 OmniGet 打开"));
        // 插件的 AI 复刻页用 x-omniget-token 头
        assert_eq!(c.get(format!("{base}/__omniget/manifest")).header("x-omniget-token", &o.token).send().await.unwrap().status(), 200);

        // 第一次打开：引导页注册 Service Worker
        let t = get("/some/page").await.unwrap().text().await.unwrap();
        assert!(t.contains("serviceWorker.register('/__omniget_sw.js'"), "{t}");
        let sw = get("/__omniget_sw.js").await.unwrap();
        assert_eq!(sw.headers()["service-worker-allowed"], "/");
        assert!(sw.text().await.unwrap().contains(r#"const MAIN = "https://ex.com";"#));
        // 网页自己注册的 Service Worker 也换成我们的
        let own = c.get(format!("{base}/sw.js")).header("service-worker", "script").header(header::COOKIE, cookie.clone()).send().await.unwrap().text().await.unwrap();
        assert!(own.contains("const MAIN"));

        // 首页：自己的绝对地址改成相对，去掉 integrity
        let home = r(&[("u", "https://ex.com/"), ("m", "GET"), ("nav", "1")]).await.unwrap();
        assert_eq!(home.status(), 200);
        assert!(home.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
        // 跳回自己的 307 不算；主站 HTML 带着挡 iframe 的 CSP
        assert!(home.headers().get("x-omniget-redirect").is_none());
        assert_eq!(home.headers()["x-omniget-csp"], FRAME_CSP);
        let home = home.text().await.unwrap();
        assert!(home.contains(r#"href="/about""#) && !home.contains("integrity"), "{home}");
        // 别的域名的原样
        assert_eq!(r(&[("u", "https://cdn.ex.net/a.js"), ("m", "GET")]).await.unwrap().text().await.unwrap(), "console.log(1)");
        // 结尾斜杠的另一种写法、HEAD 当 GET
        assert_eq!(r(&[("u", "https://ex.com/about/"), ("m", "HEAD"), ("nav", "1")]).await.unwrap().status(), 200);
        // POST 按请求体挑；请求体对不上的给同网址的第一份
        let one = hash(r#"{"n":1}"#);
        let two = hash(r#"{"n":2}"#);
        assert_eq!(r(&[("u", "https://ex.com/api"), ("m", "POST"), ("b", &two)]).await.unwrap().text().await.unwrap(), r#"{"q":2}"#);
        assert_eq!(r(&[("u", "https://ex.com/api"), ("m", "POST"), ("b", &one)]).await.unwrap().text().await.unwrap(), r#"{"q":1}"#);
        assert_eq!(r(&[("u", "https://ex.com/api"), ("m", "POST"), ("b", "ff")]).await.unwrap().status(), 200);
        // 跳转交给 Service Worker
        let red = r(&[("u", "https://ex.com/old"), ("m", "GET"), ("nav", "1")]).await.unwrap();
        assert_eq!(red.headers()["x-omniget-redirect"], "https://ex.com/about");
        // 参数里的时间戳不一样也找得到；打开网页时不这样猜
        assert_eq!(r(&[("u", "https://ex.com/data.json?x=1&t=999"), ("m", "GET")]).await.unwrap().text().await.unwrap(), r#"{"d":1}"#);
        // 没录到的：网页里的请求 404，打开网页给一页说明
        let miss = r(&[("u", "https://tracker.example/hit"), ("m", "GET")]).await.unwrap();
        assert_eq!((miss.status().as_u16(), miss.headers()["x-omniget-missing"].to_str().unwrap()), (404, "1"));
        let miss = r(&[("u", "https://ex.com/nope"), ("m", "GET"), ("nav", "1")]).await.unwrap();
        assert_eq!(miss.status(), 404);
        assert!(miss.text().await.unwrap().contains("https://ex.com/nope"));
        // 清单里写的路径跑出文件夹：不读
        assert_eq!(r(&[("u", "https://ex.com/../../etc/passwd"), ("m", "GET")]).await.unwrap().text().await.unwrap(), "");
        // 定格版、清单、AI 写的工程（目录给 index.html）
        assert_eq!(get("/__omniget/snapshots/p01.html").await.unwrap().text().await.unwrap(), "<p>定格</p>");
        assert!(get("/__omniget/manifest").await.unwrap().text().await.unwrap().contains("\"start\":\"https://ex.com/\""));
        w("project/index.html", "<p>工程</p>");
        w("project/styles.css", "p{}");
        assert_eq!(get("/__omniget/project/").await.unwrap().text().await.unwrap(), "<p>工程</p>");
        let css = get("/__omniget/project/styles.css").await.unwrap();
        assert_eq!(css.headers()["content-type"], "text/css; charset=utf-8");
        assert_eq!(get("/__omniget/files/ex.com/index.html").await.unwrap().status(), 404);
        assert_eq!(recorded_file(dir, &m, "https://cdn.ex.net/a.js#x"), Some(dir.join("files/cdn.ex.net/a.js")));
        // Host 对不上（DNS 重绑定）：带着令牌也拒绝
        let bad = c.get(format!("{base}/")).header(header::HOST, format!("evil.example:{port}")).header(header::COOKIE, cookie.clone()).send().await.unwrap();
        assert_eq!(bad.status(), 403);

        // 视频：录下的是完整文件（206，Content-Range 从头到尾）按 Range 回 206 + Content-Range，没要 Range 回 200；只录到一截的只回这一截里的
        let rr = |u: &str, range: Option<&str>| {
            let qs: String = url::form_urlencoded::Serializer::new(String::new()).extend_pairs([("u", u), ("m", "GET")]).finish();
            let q = c.get(format!("{base}/__omniget/r?{qs}")).header(header::COOKIE, cookie.clone());
            match range {
                Some(x) => q.header("x-omniget-range", x),
                None => q,
            }
            .send()
        };
        let full = rr("https://ex.com/v.mp4", Some("bytes=0-")).await.unwrap();
        assert_eq!((full.status().as_u16(), full.headers()["content-range"].to_str().unwrap(), full.headers()["accept-ranges"].to_str().unwrap()), (206, "bytes 0-99/100", "bytes"));
        assert_eq!(full.bytes().await.unwrap().len(), 100);
        let mid = rr("https://ex.com/v.mp4", Some("bytes=10-19")).await.unwrap();
        assert_eq!((mid.status().as_u16(), mid.headers()["content-range"].to_str().unwrap()), (206, "bytes 10-19/100"));
        assert_eq!(mid.bytes().await.unwrap().to_vec(), (10u8..=19).collect::<Vec<_>>());
        let whole = rr("https://ex.com/v.mp4", None).await.unwrap();
        assert_eq!((whole.status().as_u16(), whole.headers().get("content-range").is_none()), (200, true));
        assert_eq!(rr("https://ex.com/v.mp4", Some("bytes=200-")).await.unwrap().status(), 416);
        // 录的时候是 200 的文件，网页要 Range 也照样切
        let plain = rr("https://cdn.ex.net/a.js", Some("bytes=0-6")).await.unwrap();
        assert_eq!((plain.status().as_u16(), plain.headers()["content-range"].to_str().unwrap()), (206, "bytes 0-6/14"));
        assert_eq!(plain.text().await.unwrap(), "console");
        let part = rr("https://ex.com/part.mp4", Some("bytes=10-")).await.unwrap();
        assert_eq!((part.status().as_u16(), part.headers()["content-range"].to_str().unwrap()), (206, "bytes 10-49/1000"));
        assert_eq!(part.bytes().await.unwrap().len(), 40);
        assert_eq!(rr("https://ex.com/part.mp4", Some("bytes=500-")).await.unwrap().status(), 416);
    }

    /// 旧版插件写的清单里有孤立的代理项转义（标题截在 emoji 中间）：照样读得出来
    #[test]
    fn loads_manifest_with_lone_surrogates() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(MANIFEST), r#"{"version":1,"start":"https://ex.com/","title":"Ex \ud83d","pages":[{"url":"https://ex.com/","title":"\ude00"}],"entries":[]}"#).unwrap();
        let m = Manifest::load(d.path()).unwrap();
        assert_eq!((m.title.as_str(), m.pages[0].title.as_str()), ("Ex \u{fffd}", "\u{fffd}"));
    }

    #[test]
    fn content_ranges() {
        assert_eq!(parse_content_range("bytes 0-99/100"), Some((0, 99, 100)));
        assert_eq!(parse_content_range("bytes 10-19/1000"), Some((10, 19, 1000)));
        assert_eq!(parse_content_range("bytes */100"), None);
        assert_eq!(parse_content_range("bytes 5-200/100"), None);
        assert_eq!(parse_range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Err(()));
    }
}
