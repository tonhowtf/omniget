use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::anyhow;
use async_trait::async_trait;
use regex::Regex;
use tokio::sync::mpsc;

use crate::core::conflict::{resolve_output_path, sanitize_windows_reserved, ConflictResolution};
use crate::core::html_md::html_to_md;
use crate::core::{direct_downloader, http_client};
use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};
use crate::models::progress::ProgressUpdate;
use crate::platforms::traits::PlatformDownloader;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArxivPaperId {
    pub id: String,
    pub version: Option<String>,
}

impl ArxivPaperId {
    pub fn canonical(&self) -> String {
        match &self.version {
            Some(v) => format!("{}{}", self.id, v),
            None => self.id.clone(),
        }
    }
}

pub struct ArxivDownloader;

impl Default for ArxivDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl ArxivDownloader {
    pub fn new() -> Self {
        Self
    }
}

pub fn parse_arxiv_url(raw: &str) -> Option<ArxivPaperId> {
    let trimmed = raw.trim();
    if let Ok(parsed) = url::Url::parse(trimmed) {
        let host = parsed.host_str()?.to_ascii_lowercase();
        let path = parsed.path().trim_matches('/');
        if host == "arxiv.org"
            || host == "www.arxiv.org"
            || host == "export.arxiv.org"
            || host == "alphaxiv.org"
            || host == "www.alphaxiv.org"
        {
            for prefix in ["abs/", "pdf/", "html/", "src/", "e-print/", "overview/"] {
                if let Some(rest) = path.strip_prefix(prefix) {
                    let clean = rest.trim_end_matches(".pdf");
                    return parse_bare_arxiv_id(clean);
                }
            }
            return None;
        }
        if host == "huggingface.co" || host == "hf-mirror.com" {
            if let Some(rest) = path.strip_prefix("papers/") {
                let first = rest.split('/').next()?;
                return parse_bare_arxiv_id(first);
            }
        }
        return None;
    }
    None
}

pub fn parse_bare_arxiv_id(raw: &str) -> Option<ArxivPaperId> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("arXiv:")
        .or_else(|| trimmed.strip_prefix("arxiv:"))
        .unwrap_or(trimmed)
        .trim_end_matches(".pdf");

    let new_re = Regex::new(r"^(\d{4}\.\d{4,5})(v\d+)?$").ok()?;
    if let Some(caps) = new_re.captures(stripped) {
        return Some(ArxivPaperId {
            id: caps.get(1)?.as_str().to_string(),
            version: caps.get(2).map(|m| m.as_str().to_string()),
        });
    }

    let old_re = Regex::new(r"^([a-z\-]+)(?:\.[A-Za-z\-]+)?/(\d{7})(v\d+)?$").ok()?;
    if let Some(caps) = old_re.captures(stripped) {
        let id = format!("{}/{}", caps.get(1)?.as_str(), caps.get(2)?.as_str());
        return Some(ArxivPaperId {
            id,
            version: caps.get(3).map(|m| m.as_str().to_string()),
        });
    }

    None
}

pub fn normalize_arxiv_input(raw: &str) -> Option<String> {
    if parse_arxiv_url(raw).is_some() {
        return Some(raw.trim().to_string());
    }
    let bare = parse_bare_arxiv_id(raw)?;
    Some(format!("https://arxiv.org/abs/{}", bare.canonical()))
}

fn extract_citation_title(html: &str) -> Option<String> {
    let re = Regex::new(r#"(?is)<meta\s+name=["']citation_title["']\s+content=["']([^"']+)["']"#)
        .ok()?;
    let raw = re.captures(html)?.get(1)?.as_str();
    let decoded = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace('\n', " ");
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

fn build_paper_filename(paper: &ArxivPaperId, title: Option<&str>) -> String {
    let id_part = paper.canonical().replace('/', "_");
    let base = match title.filter(|t| !t.trim().is_empty()) {
        Some(t) => {
            let clean_title = t
                .replace(':', " - ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            format!("{} {}.pdf", id_part, clean_title)
        }
        None => format!("{}.pdf", id_part),
    };
    let safe = sanitize_windows_reserved(&base);
    if safe.len() > 180 {
        let truncated: String = safe.chars().take(175).collect();
        format!("{}.pdf", truncated.trim_end_matches('.'))
    } else {
        safe
    }
}

fn build_client(opts: Option<&DownloadOptions>) -> anyhow::Result<reqwest::Client> {
    let mut builder = http_client::apply_global_proxy(reqwest::Client::builder())
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(60));
    if let Some(ua) = opts.and_then(|o| o.user_agent.as_deref()) {
        builder = builder.user_agent(ua);
    }
    Ok(builder.build()?)
}

const MIN_MARKDOWN_CHARS: usize = 200;

pub fn markdown_path(pdf: &Path) -> PathBuf {
    pdf.with_extension("md")
}

fn math_token(i: usize) -> String {
    format!("OMNIGETMATH{i}X")
}

fn prepare_arxiv_html(html: &str) -> (String, Vec<String>) {
    static MATH: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?s)<math\b([^>]*)>.*?</math>"#).expect("math regex")
    });
    static ALT: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r#"alttext="([^"]*)""#).expect("alt regex"));
    static SRC: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r#"\bsrc="([^":/][^":]*)""#).expect("src regex"));
    let mut formulas = Vec::new();
    let html = MATH.replace_all(html, |c: &regex::Captures| {
        let attrs = &c[1];
        let Some(alt) = ALT.captures(attrs).map(|a| a[1].to_string()) else {
            return String::new();
        };
        let tex = alt
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&amp;", "&");
        formulas.push(if attrs.contains(r#"display="block""#) {
            format!("$${tex}$$")
        } else {
            format!("${tex}$")
        });
        format!("<span>{}</span>", math_token(formulas.len() - 1))
    });
    let html = SRC
        .replace_all(&html, r#"src="https://arxiv.org/html/$1""#)
        .into_owned();
    (html, formulas)
}

pub fn arxiv_html_to_markdown(html: &str, source: &str) -> Option<String> {
    let doc = scraper::Html::parse_document(html);
    let selector = scraper::Selector::parse("article.ltx_document, article").ok()?;
    let article = doc.select(&selector).next()?;
    let (prepared, formulas) = prepare_arxiv_html(&article.html());
    let mut md = html_to_md(&prepared);
    for (i, tex) in formulas.iter().enumerate().rev() {
        md = md.replace(&math_token(i), tex);
    }
    let md = md.trim();
    if md.chars().count() < MIN_MARKDOWN_CHARS {
        return None;
    }
    Some(format!("> Source: {source}\n\n{md}\n"))
}

async fn save_markdown(client: &reqwest::Client, paper: &ArxivPaperId, pdf: &Path) {
    let md_path = markdown_path(pdf);
    if tokio::fs::try_exists(&md_path).await.unwrap_or(false) {
        return;
    }
    let canonical = paper.canonical();
    let fetch = async {
        let resp = client
            .get(format!("https://arxiv.org/html/{canonical}"))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.text().await.ok()
    };
    let Ok(Some(html)) = tokio::time::timeout(Duration::from_secs(30), fetch).await else {
        return;
    };
    let source = format!("https://arxiv.org/abs/{canonical}");
    if let Some(md) = arxiv_html_to_markdown(&html, &source) {
        if let Err(e) = tokio::fs::write(&md_path, md).await {
            tracing::warn!("[arxiv] could not write {}: {e}", md_path.display());
        }
    }
}

#[async_trait]
impl PlatformDownloader for ArxivDownloader {
    fn name(&self) -> &str {
        "arxiv"
    }

    fn can_handle(&self, url: &str) -> bool {
        parse_arxiv_url(url).is_some()
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let paper = parse_arxiv_url(url).ok_or_else(|| anyhow!("Not an arXiv URL"))?;
        let client = build_client(None)?;
        let abs_url = format!("https://arxiv.org/abs/{}", paper.canonical());
        let pdf_url = format!("https://arxiv.org/pdf/{}", paper.canonical());

        let (abs_res, probe_res) = tokio::join!(
            client.get(&abs_url).send(),
            crate::core::http_fetcher::probe_remote(
                &client,
                &pdf_url,
                None,
                Duration::from_secs(10)
            ),
        );

        let title = match abs_res {
            Ok(resp) if resp.status().is_success() => {
                let text = resp.text().await.unwrap_or_default();
                extract_citation_title(&text)
            }
            _ => None,
        };

        let file_size_bytes = probe_res.ok().and_then(|p| p.content_length);
        let filename = build_paper_filename(&paper, title.as_deref());

        Ok(MediaInfo {
            title: filename,
            author: "arXiv".to_string(),
            platform: "arxiv".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: "PDF".to_string(),
                width: 0,
                height: 0,
                url: pdf_url,
                format: "pdf".to_string(),
            }],
            media_type: MediaType::File,
            file_size_bytes,
        })
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<DownloadResult> {
        let _ = progress.send(ProgressUpdate::percent(0.0)).await;
        let pdf_url = info
            .available_qualities
            .first()
            .map(|q| q.url.as_str())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| anyhow!("Missing arXiv PDF URL"))?;

        let filename = sanitize_windows_reserved(&info.title);
        let wanted = opts.output_dir.join(if filename.ends_with(".pdf") {
            filename
        } else {
            format!("{}.pdf", filename)
        });
        let policy = opts.conflict_policy.unwrap_or_default();
        let output_path = match resolve_output_path(wanted, policy) {
            ConflictResolution::SkipExisting(existing) => {
                let bytes = tokio::fs::metadata(&existing)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                let _ = progress.send(ProgressUpdate::percent(100.0)).await;
                return Ok(DownloadResult {
                    file_path: existing,
                    file_size_bytes: bytes,
                    duration_seconds: 0.0,
                    torrent_id: None,
                });
            }
            ConflictResolution::UsePath(p) => p,
        };

        let client = build_client(Some(opts))?;
        let bytes = direct_downloader::download_direct_with_options(
            &client,
            pdf_url,
            &output_path,
            progress.clone(),
            None,
            Some(&opts.cancel_token),
            opts.pause_flag.clone(),
            opts.preserve_last_modified,
        )
        .await?;

        if let Some(paper) = parse_arxiv_url(pdf_url) {
            save_markdown(&client, &paper, &output_path).await;
        }

        Ok(DownloadResult {
            file_path: output_path,
            file_size_bytes: bytes,
            duration_seconds: 0.0,
            torrent_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_arxiv_url_variants_and_bare_ids() {
        assert_eq!(
            parse_arxiv_url("https://arxiv.org/abs/1706.03762v7"),
            Some(ArxivPaperId {
                id: "1706.03762".into(),
                version: Some("v7".into()),
            })
        );
        assert_eq!(
            parse_arxiv_url("https://arxiv.org/pdf/2303.08774.pdf"),
            Some(ArxivPaperId {
                id: "2303.08774".into(),
                version: None,
            })
        );
        assert_eq!(
            parse_arxiv_url("https://huggingface.co/papers/2401.12345"),
            Some(ArxivPaperId {
                id: "2401.12345".into(),
                version: None,
            })
        );
        assert_eq!(
            parse_arxiv_url("https://alphaxiv.org/overview/1706.03762"),
            Some(ArxivPaperId {
                id: "1706.03762".into(),
                version: None,
            })
        );
        assert_eq!(
            parse_bare_arxiv_id("arXiv:math.GT/0309136v1"),
            Some(ArxivPaperId {
                id: "math/0309136".into(),
                version: Some("v1".into()),
            })
        );
        assert_eq!(
            normalize_arxiv_input("1706.03762").as_deref(),
            Some("https://arxiv.org/abs/1706.03762")
        );
    }

    #[test]
    fn extracts_citation_title_and_formats_clean_filename() {
        let html = r#"<html><head><meta name="citation_title" content="Attention Is All: You Need" /></head></html>"#;
        let title = extract_citation_title(html).unwrap();
        assert_eq!(title, "Attention Is All: You Need");
        let id = ArxivPaperId {
            id: "1706.03762".into(),
            version: Some("v7".into()),
        };
        assert_eq!(
            build_paper_filename(&id, Some(&title)),
            "1706.03762v7 Attention Is All - You Need.pdf"
        );
    }

    #[test]
    fn turns_the_arxiv_html_article_into_markdown_without_the_page_chrome() {
        let body = "Recurrent models dominate sequence work. ".repeat(12);
        let html = format!(
            r#"<html><body><nav class="ltx_page_navbar">Menu Back to arXiv</nav>
            <article class="ltx_document"><h1 class="ltx_title">Attention Is All You Need</h1>
            <section><h2>1 Introduction</h2><p>{body} With <math alttext="d_{{k}}" display="inline"><mi>d</mi></math> keys.</p></section></article>
            <footer>Report issue</footer></body></html>"#
        );
        let md = arxiv_html_to_markdown(&html, "https://arxiv.org/abs/1706.03762v7").unwrap();
        assert!(md.starts_with("> Source: https://arxiv.org/abs/1706.03762v7"));
        assert!(md.contains("Attention Is All You Need"));
        assert!(md.contains("Introduction"));
        assert!(!md.contains("OMNIGETMATH"));
        assert!(md.contains("$d_{k}$"));
        assert!(!md.contains("Back to arXiv"));
        assert!(!md.contains("Report issue"));
    }

    #[test]
    fn keeps_each_formula_once_as_latex_and_makes_images_absolute() {
        let html = r#"<p>keys of dimension <math alttext="d_{k}" display="inline"><semantics><mi>d</mi><annotation>d_{k}</annotation></semantics></math> and</p>
            <math alttext="\frac{QK^{T}}{\sqrt{d_{k}}}" display="block"><mi>Q</mi></math>
            <img src="1706.03762v7/Figures/ModalNet-19.png" alt="fig"><img src="https://x.org/a.png">"#;
        let (out, formulas) = prepare_arxiv_html(html);
        assert_eq!(
            formulas,
            vec![
                "$d_{k}$".to_string(),
                r"$$\frac{QK^{T}}{\sqrt{d_{k}}}$$".to_string()
            ]
        );
        assert!(out.contains(&math_token(0)));
        assert!(!out.contains("<annotation>"));
        assert!(
            out.contains(r#"src="https://arxiv.org/html/1706.03762v7/Figures/ModalNet-19.png""#)
        );
        assert!(out.contains(r#"src="https://x.org/a.png""#));
    }

    #[test]
    fn skips_markdown_when_the_paper_has_no_html_version() {
        let html =
            "<html><body><p>No HTML. Conversion to HTML had a Fatal error.</p></body></html>";
        assert!(arxiv_html_to_markdown(html, "https://arxiv.org/abs/2401.00001").is_none());
    }

    #[test]
    fn markdown_sits_next_to_the_pdf_with_the_same_name() {
        assert_eq!(
            markdown_path(std::path::Path::new(
                "/d/1706.03762v7 Attention Is All - You Need.pdf"
            )),
            std::path::PathBuf::from("/d/1706.03762v7 Attention Is All - You Need.md")
        );
        assert_eq!(
            markdown_path(std::path::Path::new("/d/1706.03762.pdf")),
            std::path::PathBuf::from("/d/1706.03762.md")
        );
    }
}
