use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const BATCH_SIZE: usize = 35;

#[derive(Debug, Error)]
pub enum SubtitleTranslateError {
    #[error("subtitle file not found: {0}")]
    FileNotFound(String),
    #[error("no subtitle cues found")]
    EmptySubtitles,
    #[error("invalid target language")]
    InvalidLanguage,
    #[error("ai translation failed: {0}")]
    Ai(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SrtCue {
    pub index: usize,
    pub timing: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateResult {
    pub output_path: String,
    pub cues_translated: usize,
    pub target_lang: String,
}

pub fn parse_srt_or_vtt(content: &str) -> Vec<SrtCue> {
    let cleaned = content.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();
    let mut idx = 1usize;

    for block in cleaned.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() || lines[0].starts_with("WEBVTT") || lines[0].starts_with("NOTE") {
            continue;
        }
        let timing_pos = lines.iter().position(|l| l.contains("-->"));
        let Some(pos) = timing_pos else {
            continue;
        };
        let timing = lines[pos].replace('.', ",");
        let text = lines[pos + 1..].join("\n");
        if text.trim().is_empty() {
            continue;
        }
        cues.push(SrtCue {
            index: idx,
            timing,
            text,
        });
        idx += 1;
    }

    cues
}

pub fn serialize_srt(cues: &[SrtCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{}\n{}\n\n", i + 1, cue.timing, cue.text));
    }
    out
}

pub fn parse_translated_batch(
    raw: &str,
    expected: usize,
) -> Result<Vec<String>, SubtitleTranslateError> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim())
        .and_then(|s| s.strip_suffix("```"))
        .map(|s| s.trim())
        .unwrap_or(trimmed);

    let slice = match (stripped.find('['), stripped.rfind(']')) {
        (Some(start), Some(end)) if end >= start => &stripped[start..=end],
        _ => stripped,
    };

    let items: Vec<String> = serde_json::from_str(slice)
        .map_err(|e| SubtitleTranslateError::Ai(format!("invalid translation JSON array: {e}")))?;

    if items.len() != expected {
        return Err(SubtitleTranslateError::Ai(format!(
            "expected {expected} translated lines, got {}",
            items.len()
        )));
    }
    Ok(items)
}

fn default_output_path(input: &Path, target_lang: &str) -> PathBuf {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("subtitles");
    let safe_lang: String = target_lang
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let lang = if safe_lang.is_empty() {
        "translated".to_string()
    } else {
        safe_lang
    };
    let dir = input.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!("{stem}.{lang}.srt"))
}

fn exists(path: &Path) -> SubtitleTranslateError {
    std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!(
            "{} already exists; choose another output_path",
            path.display()
        ),
    )
    .into()
}

fn save(path: &Path, text: &str, replace: bool) -> Result<(), SubtitleTranslateError> {
    if replace {
        return Ok(std::fs::write(path, text)?);
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => exists(path),
            _ => e.into(),
        })?;
    Ok(std::io::Write::write_all(&mut file, text.as_bytes())?)
}

pub async fn translate_subtitle_file(
    input_path: &Path,
    target_lang: &str,
    output_path: Option<&Path>,
    replace: bool,
) -> Result<TranslateResult, SubtitleTranslateError> {
    if !input_path.is_file() {
        return Err(SubtitleTranslateError::FileNotFound(
            input_path.to_string_lossy().to_string(),
        ));
    }
    let lang = target_lang.trim();
    if lang.is_empty() {
        return Err(SubtitleTranslateError::InvalidLanguage);
    }
    let dst = output_path
        .map(PathBuf::from)
        .unwrap_or_else(|| default_output_path(input_path, lang));
    if !replace && dst.exists() {
        return Err(exists(&dst));
    }

    let raw = std::fs::read_to_string(input_path)?;
    let mut cues = parse_srt_or_vtt(&raw);
    if cues.is_empty() {
        return Err(SubtitleTranslateError::EmptySubtitles);
    }

    let system = format!(
        "You translate subtitle lines into {lang}. Keep each entry concise and natural for subtitles. \
         Preserve line count strictly: input is a JSON array of strings, output must be a JSON array \
         of the exact same length with translated strings only. No markdown or extra text."
    );

    for chunk in cues.chunks_mut(BATCH_SIZE) {
        let texts: Vec<&str> = chunk.iter().map(|c| c.text.as_str()).collect();
        let user = serde_json::to_string(&texts).unwrap_or_else(|_| "[]".into());
        let reply = crate::core::ai::chat(&system, &user)
            .await
            .map_err(SubtitleTranslateError::Ai)?;
        let translated = parse_translated_batch(&reply, chunk.len())?;
        for (cue, text) in chunk.iter_mut().zip(translated) {
            cue.text = text;
        }
    }

    save(&dst, &serialize_srt(&cues), replace)?;

    Ok(TranslateResult {
        output_path: dst.to_string_lossy().to_string(),
        cues_translated: cues.len(),
        target_lang: lang.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vtt_and_srt_round_trip() {
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\nHello world\n\n00:00:04.000 --> 00:00:06.000\nSecond line\n";
        let cues = parse_srt_or_vtt(vtt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].timing, "00:00:01,000 --> 00:00:03,500");
        assert_eq!(cues[0].text, "Hello world");

        let srt = serialize_srt(&cues);
        assert!(srt.contains("1\n00:00:01,000 --> 00:00:03,500\nHello world"));
        assert!(srt.contains("2\n00:00:04,000 --> 00:00:06,000\nSecond line"));
    }

    #[tokio::test]
    async fn a_file_is_replaced_only_when_the_caller_asks() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("film.srt");
        std::fs::write(&source, "1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
        let taken = dir.path().join("film.pt.srt");
        std::fs::write(&taken, "mine").unwrap();
        for chosen in [None, Some(taken.as_path())] {
            let error = translate_subtitle_file(&source, "pt", chosen, false)
                .await
                .unwrap_err();
            assert!(error.to_string().contains("already exists"), "{error}");
        }
        assert!(save(&taken, "new", false).is_err());
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "mine");
        save(&taken, "new", true).unwrap();
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "new");
    }

    #[test]
    fn parses_translated_json_batch() {
        let batch =
            parse_translated_batch("```json\n[\"Olá mundo\", \"Segunda linha\"]\n```", 2).unwrap();
        assert_eq!(batch, vec!["Olá mundo", "Segunda linha"]);
        assert!(parse_translated_batch("[\"only one\"]", 2).is_err());
    }
}
