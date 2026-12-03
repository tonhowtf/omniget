use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use skrifa::raw::tables::name::NameRecord;
use skrifa::raw::tables::os2::SelectionFlags;
use skrifa::raw::types::{Fixed, NameId};
use skrifa::raw::{FileRef, FontData, TableProvider};
use skrifa::{FontRef, MetadataProvider, Tag};

const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];
const MAX_DEPTH: usize = 6;
const PLATFORM_UNICODE: u16 = 0;
const PLATFORM_MACINTOSH: u16 = 1;
const PLATFORM_WINDOWS: u16 = 3;
const LANG_WINDOWS_EN_US: u16 = 0x0409;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Axis {
    pub tag: String,
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FaceInfo {
    pub path: String,
    pub index: u32,
    pub family: String,
    pub style: String,
    pub full_name: String,
    pub weight: u16,
    pub italic: bool,
    pub is_variable: bool,
    pub axes: Vec<Axis>,
    pub is_monospace: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstalledStyle {
    pub name: String,
    pub weight: u16,
    pub italic: bool,
    pub path: String,
    pub index: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstalledFamily {
    pub family: String,
    pub styles: Vec<InstalledStyle>,
    pub weights: Vec<u16>,
    pub has_italic: bool,
    pub is_variable: bool,
    pub axes: Vec<Axis>,
    pub is_monospace: bool,
    pub files: Vec<String>,
    pub user_installed: bool,
}

static CACHE: Mutex<Option<Vec<InstalledFamily>>> = Mutex::new(None);

pub fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let home = dirs::home_dir();
    if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(h) = &home {
            dirs.push(h.join("Library/Fonts"));
        }
    } else if cfg!(target_os = "windows") {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        dirs.push(windir.join("Fonts"));
        if let Some(local) = dirs::data_local_dir() {
            dirs.push(local.join("Microsoft").join("Windows").join("Fonts"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(h) = &home {
            dirs.push(h.join(".local/share/fonts"));
            dirs.push(h.join(".fonts"));
        }
    }
    dirs
}

pub fn user_font_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        dirs::home_dir().map(|h| h.join("Library").join("Fonts"))
    } else if cfg!(target_os = "windows") {
        dirs::data_local_dir().map(|d| d.join("Microsoft").join("Windows").join("Fonts"))
    } else {
        dirs::data_dir().map(|d| d.join("fonts"))
    }
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| FONT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn decode_name(record: &NameRecord, string_data: FontData<'_>) -> Option<String> {
    let text = record.string(string_data).ok()?.to_string();
    let text = text.trim_matches(char::from(0)).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn name_rank(record: &NameRecord) -> u8 {
    match record.platform_id() {
        PLATFORM_WINDOWS if record.language_id() == LANG_WINDOWS_EN_US => 0,
        PLATFORM_UNICODE => 1,
        PLATFORM_MACINTOSH if record.encoding_id() == 0 && record.language_id() == 0 => 2,
        PLATFORM_WINDOWS => 3,
        _ => 4,
    }
}

fn best_name(face: &FontRef, ids: &[NameId]) -> Option<String> {
    let name = face.name().ok()?;
    let string_data = name.string_data();
    for &id in ids {
        let mut found: Vec<(u8, String)> = name
            .name_record()
            .iter()
            .filter(|r| r.name_id() == id)
            .filter_map(|r| decode_name(r, string_data).map(|s| (name_rank(r), s)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        if let Some((_, s)) = found.into_iter().next() {
            return Some(s);
        }
    }
    None
}

fn is_italic(face: &FontRef) -> bool {
    let os2_italic = face.os2().ok().is_some_and(|os2| {
        let flags = os2.fs_selection();
        flags.contains(SelectionFlags::ITALIC)
            || (os2.version() >= 4 && flags.contains(SelectionFlags::OBLIQUE))
    });
    os2_italic
        || face
            .post()
            .ok()
            .is_some_and(|post| post.italic_angle() != Fixed::ZERO)
}

fn looks_monospace(face: &FontRef) -> bool {
    if face
        .post()
        .ok()
        .is_some_and(|post| post.is_fixed_pitch() != 0)
    {
        return true;
    }
    let Ok(hmtx) = face.hmtx() else {
        return false;
    };
    let charmap = face.charmap();
    let advance = |c: char| charmap.map(c).and_then(|g| hmtx.advance(g)).unwrap_or(0);
    let (i, m, w) = (advance('i'), advance('M'), advance('W'));
    i > 0 && i == m && m == w
}

fn axis_tag(tag: Tag) -> String {
    tag.to_be_bytes()
        .iter()
        .map(|&b| if b.is_ascii_graphic() { b as char } else { ' ' })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn parse_face(data: &[u8], index: u32, path: &str) -> Option<FaceInfo> {
    let face = FontRef::from_index(data, index).ok()?;
    face.head().ok()?;
    face.hhea().ok()?;
    face.maxp().ok()?;
    let family = best_name(
        &face,
        &[NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME],
    )?;
    let style = best_name(
        &face,
        &[NameId::TYPOGRAPHIC_SUBFAMILY_NAME, NameId::SUBFAMILY_NAME],
    )
    .unwrap_or_else(|| "Regular".to_string());
    let full_name =
        best_name(&face, &[NameId::FULL_NAME]).unwrap_or_else(|| format!("{family} {style}"));
    let var_axes = face.axes();
    let is_variable = !var_axes.is_empty();
    let axes: Vec<Axis> = var_axes
        .iter()
        .filter(|a| !a.is_hidden())
        .map(|a| Axis {
            tag: axis_tag(a.tag()),
            min: a.min_value(),
            default: a.default_value(),
            max: a.max_value(),
        })
        .collect();
    let weight = face.os2().map(|os2| os2.us_weight_class()).unwrap_or(400);
    Some(FaceInfo {
        path: path.to_string(),
        index,
        family,
        style,
        full_name,
        weight,
        italic: is_italic(&face),
        is_variable,
        axes,
        is_monospace: looks_monospace(&face),
    })
}

pub fn parse_file(path: &Path) -> Vec<FaceInfo> {
    let Ok(data) = std::fs::read(path) else {
        return Vec::new();
    };
    parse_bytes(&data, &path.to_string_lossy())
}

pub fn parse_bytes(data: &[u8], path: &str) -> Vec<FaceInfo> {
    match FileRef::new(data) {
        Ok(FileRef::Font(_)) => parse_face(data, 0, path).into_iter().collect(),
        Ok(FileRef::Collection(collection)) => (0..collection.len())
            .filter_map(|i| parse_face(data, i, path))
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn walk(dir: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let real = if kind.is_symlink() {
            match std::fs::canonicalize(&path) {
                Ok(r) => r,
                Err(_) => continue,
            }
        } else {
            path.clone()
        };
        if real.is_dir() {
            if seen.insert(real.clone()) {
                walk(&real, depth + 1, seen, out);
            }
        } else if is_font_file(&real) && seen.insert(real.clone()) {
            out.push(real);
        }
    }
}

pub fn font_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        walk(dir, 0, &mut seen, &mut out);
    }
    out.sort();
    out
}

fn family_key(name: &str) -> String {
    name.to_lowercase()
}

pub fn axis_weights(min: f32, max: f32) -> Vec<u16> {
    if !min.is_finite() || !max.is_finite() || max < min {
        return Vec::new();
    }
    let lo = min.max(1.0);
    let hi = max.min(1000.0);
    (1..=10u16)
        .map(|n| n * 100)
        .filter(|w| f32::from(*w) >= lo && f32::from(*w) <= hi)
        .collect()
}

pub fn group_families(faces: Vec<FaceInfo>, user_dir: Option<&Path>) -> Vec<InstalledFamily> {
    let mut map: BTreeMap<String, InstalledFamily> = BTreeMap::new();
    for face in faces {
        if face.family.starts_with('.') {
            continue;
        }
        let user = user_dir
            .map(|d| Path::new(&face.path).starts_with(d))
            .unwrap_or(false);
        let entry = map
            .entry(family_key(&face.family))
            .or_insert_with(|| InstalledFamily {
                family: face.family.clone(),
                styles: Vec::new(),
                weights: Vec::new(),
                has_italic: false,
                is_variable: false,
                axes: Vec::new(),
                is_monospace: true,
                files: Vec::new(),
                user_installed: false,
            });
        entry.user_installed |= user;
        entry.is_monospace &= face.is_monospace;
        entry.has_italic |= face.italic;
        if face.is_variable {
            entry.is_variable = true;
            for axis in &face.axes {
                match entry.axes.iter_mut().find(|a| a.tag == axis.tag) {
                    Some(a) => {
                        a.min = a.min.min(axis.min);
                        a.max = a.max.max(axis.max);
                    }
                    None => entry.axes.push(axis.clone()),
                }
            }
        }
        if !entry.files.contains(&face.path) {
            entry.files.push(face.path.clone());
        }
        if !entry
            .styles
            .iter()
            .any(|s| s.name == face.style && s.italic == face.italic && s.weight == face.weight)
        {
            entry.styles.push(InstalledStyle {
                name: face.style.clone(),
                weight: face.weight,
                italic: face.italic,
                path: face.path.clone(),
                index: face.index,
            });
        }
        if !entry.weights.contains(&face.weight) {
            entry.weights.push(face.weight);
        }
    }
    let mut families: Vec<InstalledFamily> = map
        .into_values()
        .map(|mut f| {
            if let Some(axis) = f.axes.iter().find(|a| a.tag == "wght") {
                for w in axis_weights(axis.min, axis.max) {
                    if !f.weights.contains(&w) {
                        f.weights.push(w);
                    }
                }
            }
            f.weights.sort_unstable();
            f.styles.sort_by(|a, b| {
                (a.weight, a.italic, a.name.as_str()).cmp(&(b.weight, b.italic, b.name.as_str()))
            });
            f
        })
        .collect();
    families.sort_by_key(|f| family_key(&f.family));
    families
}

pub fn scan_dirs(dirs: &[PathBuf]) -> Vec<InstalledFamily> {
    let faces: Vec<FaceInfo> = font_files(dirs)
        .iter()
        .flat_map(|p| parse_file(p))
        .collect();
    group_families(faces, user_font_dir().as_deref())
}

pub fn installed(refresh: bool) -> Vec<InstalledFamily> {
    if !refresh {
        if let Ok(guard) = CACHE.lock() {
            if let Some(list) = guard.as_ref() {
                return list.clone();
            }
        }
    }
    let list = scan_dirs(&system_font_dirs());
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(list.clone());
    }
    list
}

pub fn invalidate() {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_font(names: &[&str]) -> Option<PathBuf> {
        names.iter().map(PathBuf::from).find(|p| p.exists())
    }

    #[test]
    fn parses_name_table_of_a_system_font() {
        let Some(path) = system_font(&[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]) else {
            return;
        };
        let faces = parse_file(&path);
        assert_eq!(faces.len(), 1);
        let face = &faces[0];
        assert!(face.family == "Arial" || face.family == "DejaVu Sans");
        assert_eq!(face.weight, 400);
        assert!(!face.italic);
        assert!(!face.is_monospace);
    }

    #[test]
    fn detects_monospace_and_collections() {
        if let Some(path) = system_font(&["/System/Library/Fonts/Supplemental/Courier New.ttf"]) {
            let faces = parse_file(&path);
            assert!(faces.iter().all(|f| f.is_monospace));
        }
        if let Some(path) = system_font(&["/System/Library/Fonts/Menlo.ttc"]) {
            let faces = parse_file(&path);
            assert!(faces.len() >= 4);
            assert!(faces.iter().all(|f| f.family == "Menlo" && f.is_monospace));
            assert!(faces.iter().any(|f| f.italic));
            assert!(faces.iter().any(|f| f.weight >= 700));
        }
    }

    #[test]
    fn reads_variable_axes() {
        let Some(path) = system_font(&[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/NewYork.ttf",
        ]) else {
            return;
        };
        let faces = parse_file(&path);
        assert!(!faces.is_empty());
        assert!(faces[0].is_variable);
        assert!(faces[0]
            .axes
            .iter()
            .any(|a| a.tag == "wght" && a.min < a.max));
    }

    #[test]
    fn skips_unreadable_and_garbage_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("broken.ttf"), b"not a font").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"hello").unwrap();
        assert!(parse_file(&dir.path().join("broken.ttf")).is_empty());
        assert!(parse_file(&dir.path().join("missing.otf")).is_empty());
        let files = font_files(&[dir.path().to_path_buf(), dir.path().join("nope")]);
        assert_eq!(files.len(), 1);
        assert!(scan_dirs(&[dir.path().to_path_buf()]).is_empty());
    }

    #[test]
    fn scans_the_system_font_folders() {
        if !Path::new("/System/Library/Fonts/Menlo.ttc").exists() {
            return;
        }
        let families = installed(true);
        assert!(families.len() > 20);
        assert!(families
            .iter()
            .any(|f| f.family == "Menlo" && f.is_monospace));
        assert!(families.iter().all(|f| !f.family.starts_with('.')));
        assert_eq!(installed(false), families);
    }

    fn face(family: &str, style: &str, weight: u16, italic: bool, path: &str) -> FaceInfo {
        FaceInfo {
            path: path.to_string(),
            index: 0,
            family: family.to_string(),
            style: style.to_string(),
            full_name: format!("{family} {style}"),
            weight,
            italic,
            is_variable: false,
            axes: Vec::new(),
            is_monospace: false,
        }
    }

    #[test]
    fn groups_faces_into_families() {
        let mut vf = face("Inter", "Regular", 400, false, "/u/Inter[wght].ttf");
        vf.is_variable = true;
        vf.axes = vec![Axis {
            tag: "wght".into(),
            min: 100.0,
            default: 400.0,
            max: 900.0,
        }];
        let faces = vec![
            face("Inter", "Bold", 700, false, "/s/Inter-Bold.ttf"),
            face("inter", "Regular", 400, false, "/s/Inter-Regular.ttf"),
            face("Inter", "Regular", 400, false, "/s/Inter-Regular.ttf"),
            face("Inter", "Italic", 400, true, "/s/Inter-Italic.ttf"),
            vf,
            face(".SF NS Hidden", "Regular", 400, false, "/s/hidden.ttf"),
            face("Arial", "Regular", 400, false, "/s/Arial.ttf"),
        ];
        let families = group_families(faces, Some(Path::new("/u")));
        assert_eq!(families.len(), 2);
        assert_eq!(families[0].family, "Arial");
        let inter = &families[1];
        assert_eq!(
            inter.weights,
            vec![100, 200, 300, 400, 500, 600, 700, 800, 900]
        );
        assert_eq!(families[0].weights, vec![400]);
        assert_eq!(axis_weights(250.0, 650.0), vec![300, 400, 500, 600]);
        assert!(axis_weights(f32::NAN, 900.0).is_empty());
        assert!(axis_weights(700.0, 300.0).is_empty());
        assert_eq!(inter.styles.len(), 3);
        assert!(inter.has_italic && inter.is_variable && inter.user_installed);
        assert_eq!(inter.files.len(), 4);
        assert!(!families[0].user_installed);
    }

    struct NameEntry<'a> {
        platform: u16,
        encoding: u16,
        language: u16,
        name_id: u16,
        text: &'a str,
    }

    fn push_u16(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_be_bytes());
    }

    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_be_bytes());
    }

    fn push_fixed(buf: &mut Vec<u8>, v: f32) {
        let fixed = (f64::from(v) * 65536.0).round() as i32;
        buf.extend_from_slice(&fixed.to_be_bytes());
    }

    fn head_table() -> Vec<u8> {
        let mut t = vec![0u8; 54];
        t[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        t[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
        t[18..20].copy_from_slice(&1000u16.to_be_bytes());
        t
    }

    fn hhea_table(num_metrics: u16) -> Vec<u8> {
        let mut t = vec![0u8; 36];
        t[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        t[34..36].copy_from_slice(&num_metrics.to_be_bytes());
        t
    }

    fn maxp_table(num_glyphs: u16) -> Vec<u8> {
        let mut t = vec![0u8; 6];
        t[0..4].copy_from_slice(&0x0000_5000u32.to_be_bytes());
        t[4..6].copy_from_slice(&num_glyphs.to_be_bytes());
        t
    }

    fn name_table(entries: &[NameEntry<'_>]) -> Vec<u8> {
        let mut sorted: Vec<&NameEntry<'_>> = entries.iter().collect();
        sorted.sort_by_key(|e| (e.platform, e.encoding, e.language, e.name_id));
        let mut strings = Vec::new();
        let mut records = Vec::new();
        for e in sorted {
            let start = strings.len() as u16;
            if e.platform == 1 && e.encoding == 0 {
                strings.extend_from_slice(e.text.as_bytes());
            } else {
                for unit in e.text.encode_utf16() {
                    strings.extend_from_slice(&unit.to_be_bytes());
                }
            }
            let len = strings.len() as u16 - start;
            records.push((e.platform, e.encoding, e.language, e.name_id, len, start));
        }
        let storage_offset = (6 + records.len() * 12) as u16;
        let mut t = Vec::new();
        push_u16(&mut t, 0);
        push_u16(&mut t, records.len() as u16);
        push_u16(&mut t, storage_offset);
        for (p, enc, lang, nid, len, off) in records {
            push_u16(&mut t, p);
            push_u16(&mut t, enc);
            push_u16(&mut t, lang);
            push_u16(&mut t, nid);
            push_u16(&mut t, len);
            push_u16(&mut t, off);
        }
        t.extend_from_slice(&strings);
        t
    }

    fn os2_table_version(version: u16, weight: u16, fs_selection: u16) -> Vec<u8> {
        let mut t = vec![0u8; 96];
        t[0..2].copy_from_slice(&version.to_be_bytes());
        t[4..6].copy_from_slice(&weight.to_be_bytes());
        t[6..8].copy_from_slice(&5u16.to_be_bytes());
        t[62..64].copy_from_slice(&fs_selection.to_be_bytes());
        t
    }

    fn os2_table(weight: u16, fs_selection: u16) -> Vec<u8> {
        os2_table_version(4, weight, fs_selection)
    }

    fn post_table(italic_angle: f32, is_fixed_pitch: u32) -> Vec<u8> {
        let mut t = vec![0u8; 32];
        t[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        let angle = (f64::from(italic_angle) * 65536.0).round() as i32;
        t[4..8].copy_from_slice(&angle.to_be_bytes());
        t[12..16].copy_from_slice(&is_fixed_pitch.to_be_bytes());
        t
    }

    fn fvar_table(axes: &[([u8; 4], f32, f32, f32, u16)]) -> Vec<u8> {
        let mut t = Vec::new();
        push_u16(&mut t, 1);
        push_u16(&mut t, 0);
        push_u16(&mut t, 16);
        push_u16(&mut t, 2);
        push_u16(&mut t, axes.len() as u16);
        push_u16(&mut t, 20);
        push_u16(&mut t, 0);
        push_u16(&mut t, 0);
        for (i, &(tag, min, def, max, flags)) in axes.iter().enumerate() {
            t.extend_from_slice(&tag);
            push_fixed(&mut t, min);
            push_fixed(&mut t, def);
            push_fixed(&mut t, max);
            push_u16(&mut t, flags);
            push_u16(&mut t, 256 + i as u16);
        }
        t
    }

    fn cmap_format4_table(mappings: &[(char, u16)]) -> Vec<u8> {
        let mut sorted: Vec<(u16, u16)> = mappings.iter().map(|&(c, g)| (c as u16, g)).collect();
        sorted.sort_by_key(|&(c, _)| c);
        let seg_count = sorted.len() + 1;
        let seg_count_x2 = (seg_count * 2) as u16;
        let mut pow2 = 1u16;
        let mut entry_selector = 0u16;
        while pow2 * 2 <= seg_count as u16 {
            pow2 *= 2;
            entry_selector += 1;
        }
        let search_range = pow2 * 2;
        let range_shift = seg_count_x2 - search_range;

        let mut sub = Vec::new();
        push_u16(&mut sub, 4);
        let length = (16 + seg_count * 8) as u16;
        push_u16(&mut sub, length);
        push_u16(&mut sub, 0);
        push_u16(&mut sub, seg_count_x2);
        push_u16(&mut sub, search_range);
        push_u16(&mut sub, entry_selector);
        push_u16(&mut sub, range_shift);
        for &(c, _) in &sorted {
            push_u16(&mut sub, c);
        }
        push_u16(&mut sub, 0xFFFF);
        push_u16(&mut sub, 0);
        for &(c, _) in &sorted {
            push_u16(&mut sub, c);
        }
        push_u16(&mut sub, 0xFFFF);
        for &(c, g) in &sorted {
            let delta = (i32::from(g) - i32::from(c)) as i16;
            sub.extend_from_slice(&delta.to_be_bytes());
        }
        push_u16(&mut sub, 1);
        for _ in 0..seg_count {
            push_u16(&mut sub, 0);
        }

        let mut t = Vec::new();
        push_u16(&mut t, 0);
        push_u16(&mut t, 1);
        push_u16(&mut t, 0);
        push_u16(&mut t, 3);
        push_u32(&mut t, 12);
        t.extend_from_slice(&sub);
        t
    }

    fn hmtx_table(advances: &[u16]) -> Vec<u8> {
        let mut t = Vec::with_capacity(advances.len() * 4);
        for &adv in advances {
            push_u16(&mut t, adv);
            push_u16(&mut t, 0);
        }
        t
    }

    fn write_sfnt_into(buf: &mut Vec<u8>, base_offset: usize, tables: &[([u8; 4], Vec<u8>)]) {
        let mut sorted: Vec<&([u8; 4], Vec<u8>)> = tables.iter().collect();
        sorted.sort_by_key(|(tag, _)| *tag);
        let n = sorted.len() as u16;
        let mut max_pow2 = 1u16;
        let mut selector = 0u16;
        while max_pow2 * 2 <= n {
            max_pow2 *= 2;
            selector += 1;
        }
        let search_range = max_pow2 * 16;
        let range_shift = n * 16 - search_range;

        push_u32(buf, 0x0001_0000);
        push_u16(buf, n);
        push_u16(buf, search_range);
        push_u16(buf, selector);
        push_u16(buf, range_shift);

        let mut data_offset = base_offset + 12 + sorted.len() * 16;
        let mut aligned_payloads = Vec::with_capacity(sorted.len());
        for (tag, payload) in sorted {
            buf.extend_from_slice(tag);
            push_u32(buf, 0);
            push_u32(buf, data_offset as u32);
            push_u32(buf, payload.len() as u32);
            let padded_len = (payload.len() + 3) & !3;
            data_offset += padded_len;
            aligned_payloads.push((payload, padded_len));
        }
        for (payload, padded_len) in aligned_payloads {
            buf.extend_from_slice(payload);
            buf.resize(buf.len() + (padded_len - payload.len()), 0);
        }
    }

    fn build_sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut buf = Vec::new();
        write_sfnt_into(&mut buf, 0, tables);
        buf
    }

    fn build_ttc(faces: &[Vec<([u8; 4], Vec<u8>)>]) -> Vec<u8> {
        let header_len = 12 + faces.len() * 4;
        let mut offsets = Vec::with_capacity(faces.len());
        let mut body = Vec::new();
        for tables in faces {
            let face_offset = header_len + body.len();
            offsets.push(face_offset as u32);
            write_sfnt_into(&mut body, face_offset, tables);
        }
        let mut buf = Vec::new();
        buf.extend_from_slice(b"ttcf");
        push_u16(&mut buf, 1);
        push_u16(&mut buf, 0);
        push_u32(&mut buf, faces.len() as u32);
        for off in offsets {
            push_u32(&mut buf, off);
        }
        buf.extend_from_slice(&body);
        buf
    }

    fn font_with_names(entries: &[NameEntry<'_>]) -> Vec<u8> {
        build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (*b"name", name_table(entries)),
        ])
    }

    #[test]
    fn reads_name_from_mac_only_record_and_ranks_platforms() {
        let mac_only = font_with_names(&[
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 1,
                text: "\0  MacOnly  \0",
            },
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 2,
                text: "Book",
            },
        ]);
        let faces = parse_bytes(&mac_only, "/mac.ttf");
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].family, "MacOnly");
        assert_eq!(faces[0].style, "Book");
        assert_eq!(faces[0].full_name, "MacOnly Book");
        assert_eq!(faces[0].weight, 400);
        assert!(!faces[0].italic);

        // Rank 0 (Windows en-US) beats 1 (Unicode), 2 (Mac English), 3 (Windows non-US), 4 (other).
        let rank0 = font_with_names(&[
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 1,
                name_id: 1,
                text: "Mac French",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x040C,
                name_id: 1,
                text: "Windows French",
            },
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 1,
                text: "Mac English",
            },
            NameEntry {
                platform: 0,
                encoding: 3,
                language: 0,
                name_id: 1,
                text: "Unicode Name",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x0409,
                name_id: 1,
                text: "Windows EnUS",
            },
        ]);
        assert_eq!(parse_bytes(&rank0, "/r0.ttf")[0].family, "Windows EnUS");

        // Rank 1 (Unicode) beats 2 (Mac English) and 3 (Windows non-US).
        let rank1 = font_with_names(&[
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x040C,
                name_id: 1,
                text: "Windows French",
            },
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 1,
                text: "Mac English",
            },
            NameEntry {
                platform: 0,
                encoding: 3,
                language: 0,
                name_id: 1,
                text: "Unicode Name",
            },
        ]);
        assert_eq!(parse_bytes(&rank1, "/r1.ttf")[0].family, "Unicode Name");

        // Rank 2 (Mac English) beats 3 (Windows non-US) and 4 (other).
        let rank2 = font_with_names(&[
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 1,
                name_id: 1,
                text: "Mac French",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x040C,
                name_id: 1,
                text: "Windows French",
            },
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 1,
                text: "Mac English",
            },
        ]);
        assert_eq!(parse_bytes(&rank2, "/r2.ttf")[0].family, "Mac English");

        // Rank 3 (Windows non-US) beats 4 (Mac non-English).
        let rank3 = font_with_names(&[
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 1,
                name_id: 1,
                text: "Mac French",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x040C,
                name_id: 1,
                text: "Windows French",
            },
        ]);
        assert_eq!(parse_bytes(&rank3, "/r3.ttf")[0].family, "Windows French");

        // Typographic names (16/17) beat legacy names (1/2) regardless of rank.
        let typographic = font_with_names(&[
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x0409,
                name_id: 1,
                text: "Legacy Family",
            },
            NameEntry {
                platform: 0,
                encoding: 3,
                language: 0,
                name_id: 16,
                text: "Typo Family",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x0409,
                name_id: 2,
                text: "Regular",
            },
            NameEntry {
                platform: 3,
                encoding: 1,
                language: 0x040C,
                name_id: 17,
                text: "French Sub",
            },
            NameEntry {
                platform: 1,
                encoding: 0,
                language: 0,
                name_id: 17,
                text: "Mac Sub",
            },
        ]);
        let typographic_faces = parse_bytes(&typographic, "/typo.ttf");
        assert_eq!(typographic_faces.len(), 1);
        assert_eq!(typographic_faces[0].family, "Typo Family");
        assert_eq!(typographic_faces[0].style, "Mac Sub");
    }

    #[test]
    fn parses_synthetic_font_collection() {
        let face0 = vec![
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (*b"OS/2", os2_table(400, 0x0040)),
            (
                *b"name",
                name_table(&[
                    NameEntry {
                        platform: 3,
                        encoding: 1,
                        language: 0x0409,
                        name_id: 1,
                        text: "MonoTest",
                    },
                    NameEntry {
                        platform: 3,
                        encoding: 1,
                        language: 0x0409,
                        name_id: 2,
                        text: "Regular",
                    },
                ]),
            ),
            (*b"post", post_table(0.0, 1)),
        ];
        let face1 = vec![
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (*b"OS/2", os2_table(700, 0x0021)),
            (
                *b"name",
                name_table(&[
                    NameEntry {
                        platform: 3,
                        encoding: 1,
                        language: 0x0409,
                        name_id: 1,
                        text: "MonoTest",
                    },
                    NameEntry {
                        platform: 3,
                        encoding: 1,
                        language: 0x0409,
                        name_id: 2,
                        text: "Bold Italic",
                    },
                ]),
            ),
            (*b"post", post_table(-12.0, 1)),
        ];
        let ttc = build_ttc(&[face0, face1]);
        let faces = parse_bytes(&ttc, "/mono.ttc");
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].index, 0);
        assert_eq!(faces[0].family, "MonoTest");
        assert_eq!(faces[0].style, "Regular");
        assert_eq!(faces[0].weight, 400);
        assert!(!faces[0].italic);
        assert!(faces[0].is_monospace);
        assert_eq!(faces[1].index, 1);
        assert_eq!(faces[1].style, "Bold Italic");
        assert_eq!(faces[1].weight, 700);
        assert!(faces[1].italic);
        assert!(faces[1].is_monospace);
    }

    #[test]
    fn reads_synthetic_variable_axes() {
        let vf = build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (
                *b"name",
                name_table(&[NameEntry {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    text: "VarFont",
                }]),
            ),
            (
                *b"fvar",
                fvar_table(&[
                    (*b"wght", 100.0, 400.0, 900.0, 0),
                    (*b"wdth", 75.0, 100.0, 125.0, 0),
                ]),
            ),
        ]);
        let faces = parse_bytes(&vf, "/var.ttf");
        assert_eq!(faces.len(), 1);
        assert!(faces[0].is_variable);
        assert_eq!(
            faces[0].axes,
            vec![
                Axis {
                    tag: "wght".into(),
                    min: 100.0,
                    default: 400.0,
                    max: 900.0,
                },
                Axis {
                    tag: "wdth".into(),
                    min: 75.0,
                    default: 100.0,
                    max: 125.0,
                },
            ]
        );
    }

    #[test]
    fn skips_hidden_variable_axes() {
        let vf = build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (
                *b"name",
                name_table(&[NameEntry {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    text: "HiddenAxisFont",
                }]),
            ),
            (
                *b"fvar",
                fvar_table(&[
                    (*b"wght", 100.0, 400.0, 900.0, 0),
                    (*b"opsz", 8.0, 14.0, 72.0, 0x0001),
                ]),
            ),
        ]);
        let faces = parse_bytes(&vf, "/hidden.ttf");
        assert_eq!(faces.len(), 1);
        assert!(faces[0].is_variable);
        assert_eq!(
            faces[0].axes,
            vec![Axis {
                tag: "wght".into(),
                min: 100.0,
                default: 400.0,
                max: 900.0,
            }]
        );
    }

    #[test]
    fn detects_monospace_by_advances_and_oblique_style() {
        let mono_adv = build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(4)),
            (*b"maxp", maxp_table(4)),
            (*b"OS/2", os2_table(500, 0x0200)),
            (
                *b"name",
                name_table(&[NameEntry {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    text: "AdvanceMono",
                }]),
            ),
            (*b"post", post_table(0.0, 0)),
            (
                *b"cmap",
                cmap_format4_table(&[('M', 2), ('W', 3), ('i', 1)]),
            ),
            (*b"hmtx", hmtx_table(&[500, 600, 600, 600])),
        ]);
        let faces = parse_bytes(&mono_adv, "/adv.ttf");
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].weight, 500);
        assert!(faces[0].italic);
        assert!(faces[0].is_monospace);

        let angled = build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(4)),
            (*b"maxp", maxp_table(4)),
            (*b"OS/2", os2_table(400, 0x0040)),
            (
                *b"name",
                name_table(&[NameEntry {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    text: "SlantedProp",
                }]),
            ),
            (*b"post", post_table(-10.0, 0)),
            (
                *b"cmap",
                cmap_format4_table(&[('M', 2), ('W', 3), ('i', 1)]),
            ),
            (*b"hmtx", hmtx_table(&[500, 250, 700, 800])),
        ]);
        let angled_faces = parse_bytes(&angled, "/angled.ttf");
        assert_eq!(angled_faces.len(), 1);
        assert!(angled_faces[0].italic);
        assert!(!angled_faces[0].is_monospace);

        let v3_oblique = build_sfnt(&[
            (*b"head", head_table()),
            (*b"hhea", hhea_table(1)),
            (*b"maxp", maxp_table(1)),
            (*b"OS/2", os2_table_version(3, 400, 0x0200)),
            (
                *b"name",
                name_table(&[NameEntry {
                    platform: 3,
                    encoding: 1,
                    language: 0x0409,
                    name_id: 1,
                    text: "Os2V3Oblique",
                }]),
            ),
            (*b"post", post_table(0.0, 0)),
        ]);
        let v3_faces = parse_bytes(&v3_oblique, "/v3.ttf");
        assert_eq!(v3_faces.len(), 1);
        assert!(!v3_faces[0].italic);
    }
}
