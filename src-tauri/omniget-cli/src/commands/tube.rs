use anyhow::{anyhow, Result};
use clap::Subcommand;
use omniget_core::core::tube::client::TubeClient;
use omniget_core::core::tube::{Item, Page};
use serde_json::Value;

use crate::commands::common;
use crate::commands::serve::normalize_server_url;
use crate::output;

#[derive(Subcommand, Debug)]
pub enum TubeCommand {
    #[command(about = "Fetch YouTube home feed")]
    Home,
    #[command(about = "Search YouTube videos, channels, and playlists")]
    Search {
        query: String,
        #[arg(long, help = "Optional filter (videos, channels, playlists, live)")]
        filter: Option<String>,
    },
    #[command(about = "Fetch video watch metadata and related videos")]
    Watch { video_id: String },
    #[command(about = "Resolve playable direct streams for a YouTube video")]
    Streams { video_id: String },
}

#[derive(Subcommand, Debug)]
pub enum MusicCommand {
    #[command(about = "Fetch YouTube Music home shelves")]
    Home,
    #[command(about = "Search YouTube Music songs, albums, and artists")]
    Search {
        query: String,
        #[arg(
            long,
            help = "Optional filter (songs, videos, albums, artists, playlists)"
        )]
        filter: Option<String>,
    },
    #[command(about = "Resolve playable audio streams for a YouTube Music track")]
    Streams { video_id: String },
    #[command(about = "Fetch lyrics for a YouTube Music track")]
    Lyrics { video_id: String },
}

async fn remote_get(server: &str, token: Option<&str>, path: &str) -> Result<Value> {
    let base = normalize_server_url(server)?;
    let client = reqwest::Client::new();
    let mut req = client.get(format!("{base}{path}"));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await?;
    let status = resp.status();
    let val: Value = resp.json().await?;
    if !status.is_success() {
        let msg = val["error"].as_str().unwrap_or("remote request failed");
        return Err(anyhow!("HTTP {}: {msg}", status.as_u16()));
    }
    Ok(val)
}

pub async fn execute_tube(
    cmd: TubeCommand,
    lang: String,
    proxy: Option<String>,
    server: Option<String>,
    token: Option<String>,
) -> Result<()> {
    common::init_cli_runtime(proxy.as_deref())?;

    if let Some(ref srv) = server {
        let path = match &cmd {
            TubeCommand::Home => "/api/v1/tube/home".to_string(),
            TubeCommand::Search { query, filter } => {
                let mut p = format!("/api/v1/tube/search?q={}", urlencoding::encode(query));
                if let Some(f) = filter {
                    p.push_str(&format!("&filter={}", urlencoding::encode(f)));
                }
                p
            }
            TubeCommand::Watch { video_id } => {
                format!("/api/v1/tube/watch/{}", urlencoding::encode(video_id))
            }
            TubeCommand::Streams { video_id } => {
                format!("/api/v1/tube/streams/{}", urlencoding::encode(video_id))
            }
        };
        let val = remote_get(srv, token.as_deref(), &path).await?;
        println!("{}", serde_json::to_string_pretty(&val)?);
        return Ok(());
    }

    let client = TubeClient::from_language(&lang);
    match cmd {
        TubeCommand::Home => {
            let page = client.home(None).await.map_err(|e| anyhow!(e))?;
            print_page(&page)?;
        }
        TubeCommand::Search { query, filter } => {
            let page = client
                .search(&query, filter.as_deref())
                .await
                .map_err(|e| anyhow!(e))?;
            print_page(&page)?;
        }
        TubeCommand::Watch { video_id } => {
            let info = client.watch(&video_id).await.map_err(|e| anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        TubeCommand::Streams { video_id } => {
            let streams = client
                .streams(&video_id, false)
                .await
                .map_err(|e| anyhow!(e))?;
            if output::is_json_mode() {
                println!("{}", serde_json::to_string_pretty(&streams)?);
            } else {
                println!(
                    "{} ({})",
                    streams.title.as_deref().unwrap_or(&streams.video_id),
                    streams.author.as_deref().unwrap_or("unknown")
                );
                println!("  client : {}", streams.client_used);
                println!("  formats: {}", streams.formats.len());
                if let Some(ref m) = streams.muxed {
                    println!(
                        "  muxed  : {} ({})",
                        m.mime,
                        m.quality_label.as_deref().unwrap_or("")
                    );
                }
                if let Some(ref a) = streams.audio {
                    println!("  audio  : {} ({} bps)", a.mime, a.bitrate);
                }
            }
        }
    }
    Ok(())
}

pub async fn execute_music(
    cmd: MusicCommand,
    lang: String,
    proxy: Option<String>,
    server: Option<String>,
    token: Option<String>,
) -> Result<()> {
    common::init_cli_runtime(proxy.as_deref())?;

    if let Some(ref srv) = server {
        let path = match &cmd {
            MusicCommand::Home => "/api/v1/music/home".to_string(),
            MusicCommand::Search { query, filter } => {
                let mut p = format!("/api/v1/music/search?q={}", urlencoding::encode(query));
                if let Some(f) = filter {
                    p.push_str(&format!("&filter={}", urlencoding::encode(f)));
                }
                p
            }
            MusicCommand::Streams { video_id } => {
                format!("/api/v1/music/streams/{}", urlencoding::encode(video_id))
            }
            MusicCommand::Lyrics { video_id } => {
                format!("/api/v1/music/lyrics/{}", urlencoding::encode(video_id))
            }
        };
        let val = remote_get(srv, token.as_deref(), &path).await?;
        println!("{}", serde_json::to_string_pretty(&val)?);
        return Ok(());
    }

    let client = TubeClient::from_language(&lang);
    match cmd {
        MusicCommand::Home => {
            let page = client.music_home(None).await.map_err(|e| anyhow!(e))?;
            print_page(&page)?;
        }
        MusicCommand::Search { query, filter } => {
            let page = client
                .music_search(&query, filter.as_deref())
                .await
                .map_err(|e| anyhow!(e))?;
            print_page(&page)?;
        }
        MusicCommand::Streams { video_id } => {
            let streams = client
                .streams(&video_id, true)
                .await
                .map_err(|e| anyhow!(e))?;
            if output::is_json_mode() {
                println!("{}", serde_json::to_string_pretty(&streams)?);
            } else {
                println!(
                    "{} — {}",
                    streams.title.as_deref().unwrap_or(&streams.video_id),
                    streams.author.as_deref().unwrap_or("unknown")
                );
                if let Some(ref a) = streams.audio {
                    println!("  audio: {} ({} bps)", a.mime, a.bitrate);
                }
            }
        }
        MusicCommand::Lyrics { video_id } => {
            let lyrics = client
                .music_lyrics(&video_id)
                .await
                .map_err(|e| anyhow!(e))?;
            if output::is_json_mode() {
                println!("{}", serde_json::to_string_pretty(&lyrics)?);
            } else if let Some(l) = lyrics {
                for line in l.lines {
                    println!("{}", line.text);
                }
            } else {
                println!("No lyrics available.");
            }
        }
    }
    Ok(())
}

fn print_page(page: &Page) -> Result<()> {
    if output::is_json_mode() {
        println!("{}", serde_json::to_string_pretty(page)?);
        return Ok(());
    }
    for shelf in &page.shelves {
        if let Some(ref title) = shelf.title {
            println!("\n== {title} ==");
        }
        for item in &shelf.items {
            print_item(item);
        }
    }
    Ok(())
}

fn print_item(item: &Item) {
    match item {
        Item::Video(v) => {
            let ch = v.channel.as_ref().map(|c| c.name.as_str()).unwrap_or("");
            println!("{:<12} {}  [{}]", v.id, v.title, ch);
        }
        Item::Song(s) => {
            let artists: Vec<&str> = s.artists.iter().map(|a| a.name.as_str()).collect();
            println!("{:<12} {} — {}", s.id, s.title, artists.join(", "));
        }
        Item::Short(s) => {
            println!("{:<12} [Short] {}", s.id, s.title);
        }
        Item::Channel(c) => {
            println!("{:<24} [Channel] {}", c.id, c.name);
        }
        Item::Playlist(p) => {
            println!("{:<24} [Playlist] {}", p.id, p.title);
        }
        Item::Album(a) => {
            println!("{:<24} [Album] {}", a.id, a.title);
        }
        Item::Artist(a) => {
            println!("{:<24} [Artist] {}", a.id, a.name);
        }
        Item::Mood(m) => {
            println!("{:<24} [Mood] {}", m.browse_id, m.title);
        }
    }
}
