use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::core::http_fetcher::probe_remote;

const MAX_INDEX_SIZE: usize = 16 << 20;
const INITIAL_PROBE_BYTES: u64 = 64 * 1024;
const RANGE_TIMEOUT: Duration = Duration::from_secs(30);

const TOP_LEVEL_MP4_BOXES: &[&[u8; 4]] = &[
    b"ftyp", b"styp", b"moov", b"moof", b"mdat", b"free", b"skip", b"wide", b"pdin", b"sidx",
    b"uuid",
];

const EBML_MAGIC: &[u8; 4] = b"\x1a\x45\xdf\xa3";
const EBML_ID_SEGMENT: u32 = 0x1853_8067;
const EBML_ID_INFO: u32 = 0x1549_A966;
const EBML_ID_TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
const EBML_ID_DURATION: u32 = 0x4489;
const EBML_ID_CUES: u32 = 0x1C53_BB6B;
const EBML_ID_CLUSTER: u32 = 0x1F43_B675;
const EBML_ID_CUE_POINT: u32 = 0xBB;
const EBML_ID_CUE_TIME: u32 = 0xB3;
const EBML_ID_CUE_TRACK_POSITIONS: u32 = 0xB7;
const EBML_ID_CUE_CLUSTER_POSITION: u32 = 0xF1;

#[derive(Debug, Error)]
pub enum RemoteClipError {
    #[error("remote server does not support HTTP Range requests")]
    RangeNotSupported,
    #[error("container index not found or unsupported format")]
    UnsupportedContainer,
    #[error("invalid clip range: start={start}, end={end}")]
    InvalidRange { start: f64, end: f64 },
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("cancelled")]
    Cancelled,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerFormat {
    Fmp4,
    Mp4,
    Webm,
}

#[derive(Debug, Clone)]
pub struct TrackTable {
    pub track_index: usize,
    pub handler_type: [u8; 4],
    pub timescale: u32,
    pub duration: u64,
    pub stsd_box: Vec<u8>,
    pub sample_durations: Vec<u32>,
    pub sample_cts_offsets: Option<Vec<i64>>,
    pub ctts_version: u8,
    pub sync_samples: Option<HashSet<usize>>,
    pub sample_sizes: Vec<u32>,
    pub sample_offsets: Vec<u64>,
    pub chunk_sample_ranges: Vec<(usize, usize, u32)>,
}

#[derive(Debug, Clone)]
pub struct ContainerIndex {
    pub format: ContainerFormat,
    pub duration: f64,
    pub init_end: usize,
    pub entries: Vec<(f64, u64, u64)>,
    pub tracks: Vec<TrackTable>,
}

#[derive(Debug, Clone)]
pub struct SegmentRange {
    pub patched_header: Vec<u8>,
    pub seg_start: u64,
    pub seg_end: u64,
    pub seg_start_time: f64,
    pub seg_duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClipProbe {
    pub format: ContainerFormat,
    pub duration_seconds: f64,
    pub total_bytes: u64,
    #[serde(skip)]
    pub header_data: Vec<u8>,
    #[serde(skip)]
    pub index: Option<ContainerIndex>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClipPlan {
    pub format: ContainerFormat,
    pub total_bytes: u64,
    pub seg_start: u64,
    pub seg_end: u64,
    pub bytes_to_fetch: u64,
    pub seg_start_time: f64,
    pub seg_duration: f64,
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_be_bytes(slice.try_into().ok()?))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_be_bytes(slice.try_into().ok()?))
}

fn read_i32_be(data: &[u8], off: usize) -> Option<i32> {
    let slice = data.get(off..off + 4)?;
    Some(i32::from_be_bytes(slice.try_into().ok()?))
}

fn read_u64_be(data: &[u8], off: usize) -> Option<u64> {
    let slice = data.get(off..off + 8)?;
    Some(u64::from_be_bytes(slice.try_into().ok()?))
}

fn build_box(box_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let total = 8u32.saturating_add(payload.len() as u32);
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(box_type);
    out.extend_from_slice(payload);
    out
}

#[derive(Debug, Clone, Copy)]
struct BoxSpan {
    box_type: [u8; 4],
    pos: usize,
    size: usize,
    body_start: usize,
    box_end: usize,
}

fn parse_box_list(data: &[u8], start: usize, end: usize) -> Vec<BoxSpan> {
    let mut out = Vec::new();
    let end = end.min(data.len());
    let mut pos = start;
    while pos + 8 <= end {
        let Some(raw_size) = read_u32_be(data, pos) else {
            break;
        };
        let box_type: [u8; 4] = match data.get(pos + 4..pos + 8).and_then(|s| s.try_into().ok()) {
            Some(t) => t,
            None => break,
        };
        let (size, header_len) = if raw_size == 1 {
            let Some(ext) = read_u64_be(data, pos + 8) else {
                break;
            };
            (ext as usize, 16usize)
        } else if raw_size == 0 {
            (end - pos, 8usize)
        } else {
            (raw_size as usize, 8usize)
        };
        if size < header_len || pos.saturating_add(size) > end {
            break;
        }
        out.push(BoxSpan {
            box_type,
            pos,
            size,
            body_start: pos + header_len,
            box_end: pos + size,
        });
        pos += size;
    }
    out
}

fn find_box(boxes: &[BoxSpan], name: &[u8; 4]) -> Option<BoxSpan> {
    boxes.iter().copied().find(|b| &b.box_type == name)
}

pub enum IndexFetchHint {
    Ready,
    FetchMore {
        prefix: Vec<u8>,
        offset: u64,
        length: u64,
    },
}

pub fn find_index_fetch_hint(head: &[u8], file_size: u64) -> Option<IndexFetchHint> {
    if head.len() < 8 {
        return None;
    }
    if head.get(..4) == Some(EBML_MAGIC.as_slice()) {
        return find_webm_index_hint(head, file_size);
    }
    let first_type: [u8; 4] = head[4..8].try_into().ok()?;
    if !TOP_LEVEL_MP4_BOXES.contains(&&first_type) {
        return None;
    }

    let mut ftyp_bytes: Vec<u8> = Vec::new();
    let mut moov_span: Option<(u64, u64)> = None;
    let mut sidx_span: Option<(u64, u64)> = None;
    let mut mdat_end: u64 = 0;
    let total = if file_size > 0 {
        file_size
    } else {
        head.len() as u64
    };

    let mut pos: usize = 0;
    while pos + 8 <= head.len() {
        let raw_size = read_u32_be(head, pos)?;
        let box_type: [u8; 4] = head[pos + 4..pos + 8].try_into().ok()?;
        let (size, header_len): (u64, u64) = if raw_size == 1 {
            if pos + 16 > head.len() {
                break;
            }
            (read_u64_be(head, pos + 8)?, 16)
        } else if raw_size == 0 {
            (total.saturating_sub(pos as u64), 8)
        } else {
            (raw_size as u64, 8)
        };
        if size < header_len {
            break;
        }
        let box_end = (pos as u64).saturating_add(size);
        if &box_type == b"ftyp" && box_end <= head.len() as u64 {
            ftyp_bytes = head[pos..box_end as usize].to_vec();
        } else if &box_type == b"moov" {
            moov_span = Some((pos as u64, size));
        } else if &box_type == b"sidx" {
            sidx_span = Some((pos as u64, size));
        } else if &box_type == b"mdat" && moov_span.is_none() {
            mdat_end = box_end;
        }
        if box_end > head.len() as u64 {
            break;
        }
        pos = box_end as usize;
    }

    if let Some((moov_pos, moov_size)) = moov_span {
        if let Some((sidx_pos, sidx_size)) = sidx_span {
            let sidx_end = sidx_pos.saturating_add(sidx_size);
            if sidx_end <= head.len() as u64 {
                return Some(IndexFetchHint::Ready);
            }
            if sidx_end <= MAX_INDEX_SIZE as u64 && (file_size == 0 || sidx_end <= file_size) {
                return Some(IndexFetchHint::FetchMore {
                    prefix: head.to_vec(),
                    offset: head.len() as u64,
                    length: sidx_end - head.len() as u64,
                });
            }
            return None;
        }
        let moov_end = moov_pos.saturating_add(moov_size);
        if moov_end <= head.len() as u64 {
            let sub = parse_box_list(head, (moov_pos + 8) as usize, moov_end as usize);
            let has_mvex = sub.iter().any(|b| &b.box_type == b"mvex");
            if has_mvex && (file_size == 0 || (head.len() as u64) < file_size) {
                let extra = if file_size > 0 {
                    65536u64.min(file_size - head.len() as u64)
                } else {
                    65536
                };
                return Some(IndexFetchHint::FetchMore {
                    prefix: head.to_vec(),
                    offset: head.len() as u64,
                    length: extra,
                });
            }
            return Some(IndexFetchHint::Ready);
        }
        if moov_size > MAX_INDEX_SIZE as u64 || (file_size > 0 && moov_end > file_size) {
            return None;
        }
        if mdat_end == 0 {
            return Some(IndexFetchHint::FetchMore {
                prefix: head.to_vec(),
                offset: head.len() as u64,
                length: moov_end - head.len() as u64,
            });
        }
        return Some(IndexFetchHint::FetchMore {
            prefix: ftyp_bytes,
            offset: moov_pos,
            length: moov_size,
        });
    }

    if mdat_end > 0 && file_size > mdat_end {
        let tail_len = file_size - mdat_end;
        if tail_len <= MAX_INDEX_SIZE as u64 {
            return Some(IndexFetchHint::FetchMore {
                prefix: ftyp_bytes,
                offset: mdat_end,
                length: tail_len,
            });
        }
    }

    None
}

pub fn parse_container_index(data: &[u8]) -> Option<ContainerIndex> {
    if data.len() < 8 {
        return None;
    }
    if data.get(..4) == Some(EBML_MAGIC.as_slice()) {
        let (seg_data_offset, duration, cues) = parse_webm_header(data)?;
        if cues.is_empty() || duration <= 0.0 {
            return None;
        }
        let mut entries = Vec::with_capacity(cues.len());
        for (i, &(cue_time_ms, cue_pos)) in cues.iter().enumerate() {
            let abs_pos = seg_data_offset + cue_pos;
            let next_pos = cues
                .get(i + 1)
                .map(|&(_, p)| seg_data_offset + p)
                .unwrap_or(abs_pos.max(data.len() as u64));
            entries.push((
                cue_time_ms as f64 / 1000.0,
                abs_pos,
                next_pos.saturating_sub(abs_pos),
            ));
        }
        let init_end = entries
            .first()
            .map(|e| e.1 as usize)
            .unwrap_or(seg_data_offset as usize);
        return Some(ContainerIndex {
            format: ContainerFormat::Webm,
            duration,
            init_end,
            entries,
            tracks: Vec::new(),
        });
    }

    let boxes = parse_box_list(data, 0, data.len());
    let moov = find_box(&boxes, b"moov")?;
    if let Some(sidx) = find_box(&boxes, b"sidx") {
        if let Some(refs) = parse_sidx(data, sidx.pos, sidx.size) {
            if !refs.is_empty() {
                let init_end = sidx.box_end;
                let mut byte_pos = init_end as u64;
                let mut time_sec = 0.0;
                let mut entries = Vec::with_capacity(refs.len());
                for (dur, sz) in refs {
                    entries.push((time_sec, byte_pos, sz));
                    time_sec += dur;
                    byte_pos += sz;
                }
                if time_sec > 0.0 {
                    return Some(ContainerIndex {
                        format: ContainerFormat::Fmp4,
                        duration: time_sec,
                        init_end,
                        entries,
                        tracks: Vec::new(),
                    });
                }
            }
        }
    }

    let (duration, tracks) = parse_progressive_moov(data, moov.pos, moov.size);
    if duration <= 0.0 || tracks.is_empty() {
        return None;
    }
    let ftyp_size = find_box(&boxes, b"ftyp")
        .filter(|b| b.pos == 0)
        .map(|b| b.size)
        .unwrap_or(0);
    Some(ContainerIndex {
        format: ContainerFormat::Mp4,
        duration,
        init_end: ftyp_size + moov.size + 8,
        entries: Vec::new(),
        tracks,
    })
}

pub fn build_segment_range(
    data: &[u8],
    index: &ContainerIndex,
    start_time: f64,
    end_time: f64,
) -> Option<SegmentRange> {
    let effective_end = if end_time > 0.0 {
        end_time
    } else {
        index.duration
    };
    if start_time < 0.0 || effective_end <= start_time {
        return None;
    }
    match index.format {
        ContainerFormat::Fmp4 => build_fmp4_segment_range(data, start_time, effective_end),
        ContainerFormat::Webm => build_webm_segment_range(data, start_time, effective_end),
        ContainerFormat::Mp4 => {
            build_progressive_segment_range(data, index, start_time, effective_end)
        }
    }
}

fn parse_sidx(data: &[u8], offset: usize, size: usize) -> Option<Vec<(f64, u64)>> {
    let end = (offset + size).min(data.len());
    let mut pos = offset + 8;
    let version = *data.get(pos)?;
    pos += 4;
    pos += 4;
    let timescale = read_u32_be(data, pos)?;
    if timescale == 0 {
        return None;
    }
    pos += 4;
    pos += if version == 0 { 8 } else { 16 };
    pos += 2;
    let ref_count = read_u16_be(data, pos)? as usize;
    pos += 2;

    let mut refs = Vec::with_capacity(ref_count.min(65536));
    for _ in 0..ref_count {
        if pos + 12 > end {
            break;
        }
        let field1 = read_u32_be(data, pos)?;
        let ref_size = (field1 & 0x7FFF_FFFF) as u64;
        let sub_dur = read_u32_be(data, pos + 4)?;
        pos += 12;
        refs.push((sub_dur as f64 / timescale as f64, ref_size));
    }
    Some(refs)
}

fn build_fmp4_segment_range(data: &[u8], start_time: f64, end_time: f64) -> Option<SegmentRange> {
    let boxes = parse_box_list(data, 0, data.len());
    let moov = find_box(&boxes, b"moov")?;
    let sidx = find_box(&boxes, b"sidx")?;
    let refs = parse_sidx(data, sidx.pos, sidx.size)?;
    if refs.is_empty() {
        return None;
    }

    let data_start = sidx.box_end as u64;
    let mut byte_pos = data_start;
    let mut time_sec = 0.0;
    let mut seg_start = data_start;
    let mut seg_end = data_start;
    let mut seg_start_time = 0.0;
    let mut seg_end_time = 0.0;
    let mut found_start = false;

    for (dur, sz) in refs {
        let ref_end = time_sec + dur;
        if !found_start && ref_end > start_time {
            seg_start = byte_pos;
            seg_start_time = time_sec;
            found_start = true;
        }
        byte_pos += sz;
        if ref_end >= end_time {
            seg_end = byte_pos;
            seg_end_time = ref_end;
            break;
        }
        if found_start {
            seg_end = byte_pos;
            seg_end_time = ref_end;
        }
        time_sec = ref_end;
    }
    if seg_end <= seg_start {
        seg_end = byte_pos;
    }
    let seg_duration = (seg_end_time - seg_start_time).max(0.0);

    let init_end = moov.box_end;
    let mut patched = data[..init_end].to_vec();
    let moov_data = &data[moov.pos..init_end];
    patch_moov_duration_in_place(&mut patched, moov.pos, moov_data, seg_duration);

    Some(SegmentRange {
        patched_header: patched,
        seg_start,
        seg_end,
        seg_start_time,
        seg_duration,
    })
}

fn patch_moov_duration_in_place(
    header: &mut [u8],
    moov_offset: usize,
    moov_data: &[u8],
    seg_duration: f64,
) {
    let mut movie_ts = 0u32;
    for b in parse_box_list(moov_data, 8, moov_data.len()) {
        if &b.box_type == b"mvhd" && b.body_start + 4 <= b.box_end {
            let version = moov_data[b.body_start];
            if version == 0 && b.body_start + 20 <= b.box_end {
                movie_ts = read_u32_be(moov_data, b.body_start + 12).unwrap_or(0);
                let new_dur = (seg_duration * movie_ts as f64) as u32 + movie_ts;
                let abs = moov_offset + b.body_start + 16;
                if abs + 4 <= header.len() {
                    header[abs..abs + 4].copy_from_slice(&new_dur.to_be_bytes());
                }
            } else if version == 1 && b.body_start + 32 <= b.box_end {
                movie_ts = read_u32_be(moov_data, b.body_start + 20).unwrap_or(0);
                let new_dur = (seg_duration * movie_ts as f64) as u64 + movie_ts as u64;
                let abs = moov_offset + b.body_start + 24;
                if abs + 8 <= header.len() {
                    header[abs..abs + 8].copy_from_slice(&new_dur.to_be_bytes());
                }
            }
            break;
        }
    }
    if movie_ts == 0 {
        return;
    }
    for b in parse_box_list(moov_data, 8, moov_data.len()) {
        if &b.box_type == b"trak" {
            for tb in parse_box_list(moov_data, b.body_start, b.box_end) {
                if &tb.box_type == b"tkhd" && tb.body_start + 4 <= tb.box_end {
                    let v = moov_data[tb.body_start];
                    if v == 0 && tb.body_start + 24 <= tb.box_end {
                        let d = (seg_duration * movie_ts as f64) as u32 + movie_ts;
                        let abs = moov_offset + tb.body_start + 20;
                        if abs + 4 <= header.len() {
                            header[abs..abs + 4].copy_from_slice(&d.to_be_bytes());
                        }
                    } else if v == 1 && tb.body_start + 36 <= tb.box_end {
                        let d = (seg_duration * movie_ts as f64) as u64 + movie_ts as u64;
                        let abs = moov_offset + tb.body_start + 28;
                        if abs + 8 <= header.len() {
                            header[abs..abs + 8].copy_from_slice(&d.to_be_bytes());
                        }
                    }
                } else if &tb.box_type == b"mdia" {
                    for mb in parse_box_list(moov_data, tb.body_start, tb.box_end) {
                        if &mb.box_type == b"mdhd" && mb.body_start + 4 <= mb.box_end {
                            let v = moov_data[mb.body_start];
                            if v == 0 && mb.body_start + 20 <= mb.box_end {
                                let ts = read_u32_be(moov_data, mb.body_start + 12).unwrap_or(0);
                                let d = (seg_duration * ts as f64) as u32 + ts;
                                let abs = moov_offset + mb.body_start + 16;
                                if abs + 4 <= header.len() {
                                    header[abs..abs + 4].copy_from_slice(&d.to_be_bytes());
                                }
                            } else if v == 1 && mb.body_start + 32 <= mb.box_end {
                                let ts = read_u32_be(moov_data, mb.body_start + 20).unwrap_or(0);
                                let d = (seg_duration * ts as f64) as u64 + ts as u64;
                                let abs = moov_offset + mb.body_start + 24;
                                if abs + 8 <= header.len() {
                                    header[abs..abs + 8].copy_from_slice(&d.to_be_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn parse_progressive_moov(
    data: &[u8],
    moov_offset: usize,
    moov_size: usize,
) -> (f64, Vec<TrackTable>) {
    let mut movie_duration = 0.0;
    let mut tracks = Vec::new();
    let mut track_idx = 0usize;

    for b in parse_box_list(data, moov_offset + 8, moov_offset + moov_size) {
        if &b.box_type == b"mvhd" && b.body_start + 4 <= b.box_end {
            let version = data[b.body_start];
            if version == 0 && b.body_start + 20 <= b.box_end {
                let ts = read_u32_be(data, b.body_start + 12).unwrap_or(0);
                let dur = read_u32_be(data, b.body_start + 16).unwrap_or(0);
                if ts > 0 {
                    movie_duration = dur as f64 / ts as f64;
                }
            } else if version == 1 && b.body_start + 32 <= b.box_end {
                let ts = read_u32_be(data, b.body_start + 20).unwrap_or(0);
                let dur = read_u64_be(data, b.body_start + 24).unwrap_or(0);
                if ts > 0 {
                    movie_duration = dur as f64 / ts as f64;
                }
            }
        } else if &b.box_type == b"trak" {
            if let Some(table) = parse_track_box(data, b.body_start, b.box_end, track_idx) {
                tracks.push(table);
            }
            track_idx += 1;
        }
    }

    if movie_duration <= 0.0 {
        movie_duration = tracks
            .iter()
            .filter(|t| t.timescale > 0)
            .map(|t| t.duration as f64 / t.timescale as f64)
            .fold(0.0_f64, f64::max);
    }
    (movie_duration, tracks)
}

fn parse_track_box(
    data: &[u8],
    start: usize,
    end: usize,
    track_index: usize,
) -> Option<TrackTable> {
    for b in parse_box_list(data, start, end) {
        if &b.box_type == b"mdia" {
            let mut timescale = 0u32;
            let mut duration = 0u64;
            let mut handler_type = [0u8; 4];
            let mut stbl_span = None;

            for sub in parse_box_list(data, b.body_start, b.box_end) {
                if &sub.box_type == b"mdhd" && sub.body_start + 4 <= sub.box_end {
                    let v = data[sub.body_start];
                    if v == 0 && sub.body_start + 20 <= sub.box_end {
                        timescale = read_u32_be(data, sub.body_start + 12).unwrap_or(0);
                        duration = read_u32_be(data, sub.body_start + 16).unwrap_or(0) as u64;
                    } else if v == 1 && sub.body_start + 32 <= sub.box_end {
                        timescale = read_u32_be(data, sub.body_start + 20).unwrap_or(0);
                        duration = read_u64_be(data, sub.body_start + 24).unwrap_or(0);
                    }
                } else if &sub.box_type == b"hdlr" && sub.body_start + 12 <= sub.box_end {
                    handler_type.copy_from_slice(&data[sub.body_start + 8..sub.body_start + 12]);
                } else if &sub.box_type == b"minf" {
                    for mb in parse_box_list(data, sub.body_start, sub.box_end) {
                        if &mb.box_type == b"stbl" {
                            stbl_span = Some((mb.body_start, mb.box_end));
                        }
                    }
                }
            }
            if timescale > 0 {
                if let Some((s_start, s_end)) = stbl_span {
                    return parse_stbl_box(
                        data,
                        s_start,
                        s_end,
                        track_index,
                        handler_type,
                        timescale,
                        duration,
                    );
                }
            }
        }
    }
    None
}

fn parse_stbl_box(
    data: &[u8],
    body_start: usize,
    body_end: usize,
    track_index: usize,
    handler_type: [u8; 4],
    timescale: u32,
    duration: u64,
) -> Option<TrackTable> {
    let mut stsd_box: Vec<u8> = Vec::new();
    let mut stts_entries: Vec<(u32, u32)> = Vec::new();
    let mut ctts_entries: Vec<(u32, i64)> = Vec::new();
    let mut ctts_version = 0u8;
    let mut has_ctts = false;
    let mut sync_samples: Option<HashSet<usize>> = None;
    let mut stsc_entries: Vec<(u32, u32, u32)> = Vec::new();
    let mut default_sample_size = 0u32;
    let mut sample_count = 0usize;
    let mut sample_sizes_list: Vec<u32> = Vec::new();
    let mut chunk_offsets: Vec<u64> = Vec::new();

    for b in parse_box_list(data, body_start, body_end) {
        match &b.box_type {
            b"stsd" => stsd_box = data[b.pos..b.box_end].to_vec(),
            b"stts" if b.body_start + 8 <= b.box_end => {
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                for _ in 0..count {
                    if pos + 8 > b.box_end {
                        break;
                    }
                    stts_entries.push((read_u32_be(data, pos)?, read_u32_be(data, pos + 4)?));
                    pos += 8;
                }
            }
            b"ctts" if b.body_start + 8 <= b.box_end => {
                has_ctts = true;
                ctts_version = data[b.body_start];
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                for _ in 0..count {
                    if pos + 8 > b.box_end {
                        break;
                    }
                    let sc = read_u32_be(data, pos)?;
                    let co = if ctts_version == 1 {
                        read_i32_be(data, pos + 4)? as i64
                    } else {
                        read_u32_be(data, pos + 4)? as i64
                    };
                    ctts_entries.push((sc, co));
                    pos += 8;
                }
            }
            b"stss" if b.body_start + 8 <= b.box_end => {
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                let mut set = HashSet::with_capacity(count.min(65536));
                for _ in 0..count {
                    if pos + 4 > b.box_end {
                        break;
                    }
                    let idx = read_u32_be(data, pos)?.saturating_sub(1) as usize;
                    set.insert(idx);
                    pos += 4;
                }
                sync_samples = Some(set);
            }
            b"stsc" if b.body_start + 8 <= b.box_end => {
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                for _ in 0..count {
                    if pos + 12 > b.box_end {
                        break;
                    }
                    stsc_entries.push((
                        read_u32_be(data, pos)?,
                        read_u32_be(data, pos + 4)?,
                        read_u32_be(data, pos + 8)?,
                    ));
                    pos += 12;
                }
            }
            b"stsz" if b.body_start + 12 <= b.box_end => {
                default_sample_size = read_u32_be(data, b.body_start + 4)?;
                sample_count = read_u32_be(data, b.body_start + 8)? as usize;
                if default_sample_size == 0 {
                    let mut pos = b.body_start + 12;
                    sample_sizes_list.reserve(sample_count.min(1_000_000));
                    for _ in 0..sample_count {
                        if pos + 4 > b.box_end {
                            break;
                        }
                        sample_sizes_list.push(read_u32_be(data, pos)?);
                        pos += 4;
                    }
                }
            }
            b"stco" if b.body_start + 8 <= b.box_end => {
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                for _ in 0..count {
                    if pos + 4 > b.box_end {
                        break;
                    }
                    chunk_offsets.push(read_u32_be(data, pos)? as u64);
                    pos += 4;
                }
            }
            b"co64" if b.body_start + 8 <= b.box_end => {
                let count = read_u32_be(data, b.body_start + 4)? as usize;
                let mut pos = b.body_start + 8;
                for _ in 0..count {
                    if pos + 8 > b.box_end {
                        break;
                    }
                    chunk_offsets.push(read_u64_be(data, pos)?);
                    pos += 8;
                }
            }
            _ => {}
        }
    }

    if stsd_box.is_empty()
        || stts_entries.is_empty()
        || stsc_entries.is_empty()
        || chunk_offsets.is_empty()
        || sample_count == 0
        || sample_count > 5_000_000
    {
        return None;
    }

    let mut sample_sizes = if default_sample_size > 0 {
        vec![default_sample_size; sample_count]
    } else {
        sample_sizes_list
    };
    if sample_sizes.len() != sample_count {
        return None;
    }

    let mut sample_durations = Vec::with_capacity(sample_count);
    for (sc, sd) in stts_entries {
        let take = (sc as usize).min(sample_count.saturating_sub(sample_durations.len()));
        sample_durations.resize(sample_durations.len() + take, sd);
        if sample_durations.len() >= sample_count {
            break;
        }
    }
    if sample_durations.len() < sample_count {
        let last = *sample_durations.last().unwrap_or(&0);
        sample_durations.resize(sample_count, last);
    }

    let mut sample_cts_offsets = if has_ctts {
        let mut list = Vec::with_capacity(sample_count);
        for (sc, co) in ctts_entries {
            let take = (sc as usize).min(sample_count.saturating_sub(list.len()));
            list.resize(list.len() + take, co);
            if list.len() >= sample_count {
                break;
            }
        }
        if list.len() < sample_count {
            list.resize(sample_count, 0);
        }
        Some(list)
    } else {
        None
    };

    let chunk_count = chunk_offsets.len();
    let mut sample_offsets = vec![0u64; sample_count];
    let mut chunk_sample_ranges = Vec::new();
    let mut sample_idx = 0usize;

    for (idx, &(first_chunk, spc, sdi)) in stsc_entries.iter().enumerate() {
        let next_first = stsc_entries
            .get(idx + 1)
            .map(|e| e.0 as usize)
            .unwrap_or(chunk_count + 1);
        let start_chunk = (first_chunk as usize).saturating_sub(1);
        let end_chunk = chunk_count.min(next_first.saturating_sub(1));
        for &offset_base in &chunk_offsets[start_chunk..end_chunk] {
            if sample_idx >= sample_count || spc == 0 {
                break;
            }
            let c_start = sample_idx;
            let c_end = sample_count.min(sample_idx + spc as usize);
            let mut byte_off = offset_base;
            for s in c_start..c_end {
                sample_offsets[s] = byte_off;
                byte_off = byte_off.saturating_add(sample_sizes[s] as u64);
            }
            chunk_sample_ranges.push((c_start, c_end, sdi));
            sample_idx = c_end;
        }
    }

    if sample_idx == 0 {
        return None;
    }
    if sample_idx < sample_count {
        sample_sizes.truncate(sample_idx);
        sample_durations.truncate(sample_idx);
        sample_offsets.truncate(sample_idx);
        if let Some(ref mut cts) = sample_cts_offsets {
            cts.truncate(sample_idx);
        }
    }

    Some(TrackTable {
        track_index,
        handler_type,
        timescale,
        duration,
        stsd_box,
        sample_durations,
        sample_cts_offsets,
        ctts_version,
        sync_samples,
        sample_sizes,
        sample_offsets,
        chunk_sample_ranges,
    })
}

fn find_track_sample_range(
    table: &TrackTable,
    start_time: f64,
    end_time: f64,
    align_to_sync: bool,
) -> (usize, usize, f64, f64) {
    let sample_count = table.sample_sizes.len();
    let ts = table.timescale as f64;
    let start_ticks = start_time * ts;
    let end_ticks = end_time * ts;
    let total_ticks: u64 = table.sample_durations.iter().map(|&d| d as u64).sum();

    let mut dts: u64 = 0;
    let mut s0 = 0usize;
    let mut s0_ticks: u64 = 0;
    let mut s1 = sample_count;
    let mut s1_ticks = total_ticks;

    for (i, &dur) in table.sample_durations.iter().enumerate() {
        let is_sync = table
            .sync_samples
            .as_ref()
            .is_none_or(|set| set.contains(&i));
        if (dts as f64) <= start_ticks && (!align_to_sync || is_sync) {
            s0 = i;
            s0_ticks = dts;
        }
        if (dts as f64) >= end_ticks && i > s0 {
            s1 = i;
            s1_ticks = dts;
            break;
        }
        dts += dur as u64;
    }

    if s1 <= s0 {
        s1 = sample_count;
        s1_ticks = total_ticks;
    }
    let actual_start = s0_ticks as f64 / ts;
    let actual_end = s1_ticks as f64 / ts;
    (s0, s1, actual_start, (actual_end - actual_start).max(0.0))
}

fn build_progressive_segment_range(
    data: &[u8],
    index: &ContainerIndex,
    start_time: f64,
    end_time: f64,
) -> Option<SegmentRange> {
    if index.tracks.is_empty() {
        return None;
    }
    let primary = index
        .tracks
        .iter()
        .find(|t| &t.handler_type == b"vide")
        .unwrap_or(&index.tracks[0]);
    let (p0, p1, seg_start_time, seg_duration) =
        find_track_sample_range(primary, start_time, end_time, true);
    let seg_end_time = seg_start_time + seg_duration;

    let mut slices: Vec<(&TrackTable, usize, usize)> = Vec::with_capacity(index.tracks.len());
    for track in &index.tracks {
        if track.track_index == primary.track_index {
            slices.push((track, p0, p1));
        } else {
            let (t0, t1, _, _) =
                find_track_sample_range(track, seg_start_time, seg_end_time, false);
            slices.push((track, t0, t1));
        }
    }

    let seg_start = slices
        .iter()
        .filter_map(|(t, s0, _)| t.sample_offsets.get(*s0).copied())
        .min()?;
    let seg_end = slices
        .iter()
        .filter_map(|(t, _, s1)| {
            let last = s1.checked_sub(1)?;
            Some(
                t.sample_offsets
                    .get(last)?
                    .saturating_add(*t.sample_sizes.get(last)? as u64),
            )
        })
        .max()?;
    if seg_end <= seg_start {
        return None;
    }

    let boxes = parse_box_list(data, 0, data.len());
    let ftyp_bytes = find_box(&boxes, b"ftyp")
        .map(|b| &data[b.pos..b.box_end])
        .unwrap_or(&[]);
    let moov = find_box(&boxes, b"moov")?;

    let dummy_moov = build_patched_moov(data, moov.pos, moov.size, &slices, seg_duration, 0);
    let new_mdat_data_start = (ftyp_bytes.len() + dummy_moov.len() + 8) as i64;
    let delta = new_mdat_data_start - seg_start as i64;
    let patched_moov = build_patched_moov(data, moov.pos, moov.size, &slices, seg_duration, delta);

    let mdat_payload_size = seg_end - seg_start;
    let mdat_box_size: u32 = if mdat_payload_size + 8 <= u32::MAX as u64 {
        (mdat_payload_size + 8) as u32
    } else {
        0
    };

    let mut patched_header = Vec::with_capacity(ftyp_bytes.len() + patched_moov.len() + 8);
    patched_header.extend_from_slice(ftyp_bytes);
    patched_header.extend_from_slice(&patched_moov);
    patched_header.extend_from_slice(&mdat_box_size.to_be_bytes());
    patched_header.extend_from_slice(b"mdat");

    Some(SegmentRange {
        patched_header,
        seg_start,
        seg_end,
        seg_start_time,
        seg_duration,
    })
}

fn build_patched_moov(
    data: &[u8],
    moov_offset: usize,
    moov_size: usize,
    slices: &[(&TrackTable, usize, usize)],
    seg_duration: f64,
    delta: i64,
) -> Vec<u8> {
    let mut movie_ts = 1000u32;
    let mut payload = Vec::new();
    let mut track_idx = 0usize;

    for b in parse_box_list(data, moov_offset + 8, moov_offset + moov_size) {
        if &b.box_type == b"mvhd" {
            let (patched, ts) =
                patch_mvhd_box(&data[b.pos..b.box_end], b.body_start - b.pos, seg_duration);
            if ts > 0 {
                movie_ts = ts;
            }
            payload.extend_from_slice(&patched);
        } else if &b.box_type == b"trak" {
            if let Some(slice) = slices.iter().find(|(t, _, _)| t.track_index == track_idx) {
                let patched = build_patched_trak(
                    data,
                    b.body_start,
                    b.box_end,
                    *slice,
                    seg_duration,
                    movie_ts,
                    delta,
                );
                payload.extend_from_slice(&patched);
            }
            track_idx += 1;
        } else if &b.box_type != b"mvex" {
            payload.extend_from_slice(&data[b.pos..b.box_end]);
        }
    }
    build_box(b"moov", &payload)
}

fn build_patched_trak(
    data: &[u8],
    start: usize,
    end: usize,
    slice: (&TrackTable, usize, usize),
    seg_duration: f64,
    movie_ts: u32,
    delta: i64,
) -> Vec<u8> {
    let mut payload = Vec::new();
    for b in parse_box_list(data, start, end) {
        if &b.box_type == b"tkhd" {
            payload.extend_from_slice(&patch_tkhd_box(
                &data[b.pos..b.box_end],
                b.body_start - b.pos,
                seg_duration,
                movie_ts,
            ));
        } else if &b.box_type == b"mdia" {
            payload.extend_from_slice(&build_patched_mdia(
                data,
                b.body_start,
                b.box_end,
                slice,
                seg_duration,
                delta,
            ));
        } else if &b.box_type != b"edts" {
            payload.extend_from_slice(&data[b.pos..b.box_end]);
        }
    }
    build_box(b"trak", &payload)
}

fn build_patched_mdia(
    data: &[u8],
    start: usize,
    end: usize,
    slice: (&TrackTable, usize, usize),
    seg_duration: f64,
    delta: i64,
) -> Vec<u8> {
    let mut payload = Vec::new();
    for b in parse_box_list(data, start, end) {
        if &b.box_type == b"mdhd" {
            payload.extend_from_slice(&patch_mdhd_box(
                &data[b.pos..b.box_end],
                b.body_start - b.pos,
                seg_duration,
            ));
        } else if &b.box_type == b"minf" {
            let mut minf_payload = Vec::new();
            for mb in parse_box_list(data, b.body_start, b.box_end) {
                if &mb.box_type == b"stbl" {
                    minf_payload
                        .extend_from_slice(&build_patched_stbl(slice.0, slice.1, slice.2, delta));
                } else {
                    minf_payload.extend_from_slice(&data[mb.pos..mb.box_end]);
                }
            }
            payload.extend_from_slice(&build_box(b"minf", &minf_payload));
        } else {
            payload.extend_from_slice(&data[b.pos..b.box_end]);
        }
    }
    build_box(b"mdia", &payload)
}

fn rle_entries<T: Copy + PartialEq>(values: &[T]) -> Vec<(u32, T)> {
    let mut out = Vec::new();
    let Some(&first) = values.first() else {
        return out;
    };
    let mut prev = first;
    let mut count = 1u32;
    for &v in &values[1..] {
        if v == prev {
            count += 1;
        } else {
            out.push((count, prev));
            prev = v;
            count = 1;
        }
    }
    out.push((count, prev));
    out
}

fn build_patched_stbl(table: &TrackTable, s0: usize, s1: usize, delta: i64) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&table.stsd_box);

    let stts_runs = rle_entries(&table.sample_durations[s0..s1]);
    let mut stts = Vec::with_capacity(8 + stts_runs.len() * 8);
    stts.extend_from_slice(&0u32.to_be_bytes());
    stts.extend_from_slice(&(stts_runs.len() as u32).to_be_bytes());
    for (sc, sd) in stts_runs {
        stts.extend_from_slice(&sc.to_be_bytes());
        stts.extend_from_slice(&sd.to_be_bytes());
    }
    payload.extend_from_slice(&build_box(b"stts", &stts));

    if let Some(ref cts) = table.sample_cts_offsets {
        let ctts_runs = rle_entries(&cts[s0..s1]);
        let mut ctts = Vec::with_capacity(8 + ctts_runs.len() * 8);
        let ver_flags = (table.ctts_version as u32) << 24;
        ctts.extend_from_slice(&ver_flags.to_be_bytes());
        ctts.extend_from_slice(&(ctts_runs.len() as u32).to_be_bytes());
        for (sc, co) in ctts_runs {
            ctts.extend_from_slice(&sc.to_be_bytes());
            if table.ctts_version == 1 {
                ctts.extend_from_slice(&(co as i32).to_be_bytes());
            } else {
                ctts.extend_from_slice(&(co as u32).to_be_bytes());
            }
        }
        payload.extend_from_slice(&build_box(b"ctts", &ctts));
    }

    if let Some(ref sync) = table.sync_samples {
        let mut sliced: Vec<u32> = sync
            .iter()
            .copied()
            .filter(|&s| s >= s0 && s < s1)
            .map(|s| (s - s0 + 1) as u32)
            .collect();
        sliced.sort_unstable();
        if sliced.first() != Some(&1) {
            sliced.insert(0, 1);
        }
        let mut stss = Vec::with_capacity(8 + sliced.len() * 4);
        stss.extend_from_slice(&0u32.to_be_bytes());
        stss.extend_from_slice(&(sliced.len() as u32).to_be_bytes());
        for s in sliced {
            stss.extend_from_slice(&s.to_be_bytes());
        }
        payload.extend_from_slice(&build_box(b"stss", &stss));
    }

    let mut sliced_chunks: Vec<(u32, u32, u64)> = Vec::new();
    for &(c_start, c_end, sdi) in &table.chunk_sample_ranges {
        if c_end <= s0 {
            continue;
        }
        if c_start >= s1 {
            break;
        }
        let sub_start = s0.max(c_start);
        let sub_end = s1.min(c_end);
        let off = (table.sample_offsets[sub_start] as i64 + delta).max(0) as u64;
        sliced_chunks.push(((sub_end - sub_start) as u32, sdi, off));
    }

    let mut stsc_entries: Vec<(u32, u32, u32)> = Vec::new();
    for (idx, &(spc, sdi, _)) in sliced_chunks.iter().enumerate() {
        let same = stsc_entries
            .last()
            .is_some_and(|&(_, p_spc, p_sdi)| p_spc == spc && p_sdi == sdi);
        if !same {
            stsc_entries.push(((idx + 1) as u32, spc, sdi));
        }
    }
    let mut stsc = Vec::with_capacity(8 + stsc_entries.len() * 12);
    stsc.extend_from_slice(&0u32.to_be_bytes());
    stsc.extend_from_slice(&(stsc_entries.len() as u32).to_be_bytes());
    for (fc, spc, sdi) in stsc_entries {
        stsc.extend_from_slice(&fc.to_be_bytes());
        stsc.extend_from_slice(&spc.to_be_bytes());
        stsc.extend_from_slice(&sdi.to_be_bytes());
    }
    payload.extend_from_slice(&build_box(b"stsc", &stsc));

    let sliced_sizes = &table.sample_sizes[s0..s1];
    let mut stsz = Vec::with_capacity(12 + sliced_sizes.len() * 4);
    stsz.extend_from_slice(&0u32.to_be_bytes());
    stsz.extend_from_slice(&0u32.to_be_bytes());
    stsz.extend_from_slice(&(sliced_sizes.len() as u32).to_be_bytes());
    for &sz in sliced_sizes {
        stsz.extend_from_slice(&sz.to_be_bytes());
    }
    payload.extend_from_slice(&build_box(b"stsz", &stsz));

    let use_co64 = sliced_chunks
        .iter()
        .any(|&(_, _, off)| off > u32::MAX as u64);
    if use_co64 {
        let mut co64 = Vec::with_capacity(8 + sliced_chunks.len() * 8);
        co64.extend_from_slice(&0u32.to_be_bytes());
        co64.extend_from_slice(&(sliced_chunks.len() as u32).to_be_bytes());
        for &(_, _, off) in &sliced_chunks {
            co64.extend_from_slice(&off.to_be_bytes());
        }
        payload.extend_from_slice(&build_box(b"co64", &co64));
    } else {
        let mut stco = Vec::with_capacity(8 + sliced_chunks.len() * 4);
        stco.extend_from_slice(&0u32.to_be_bytes());
        stco.extend_from_slice(&(sliced_chunks.len() as u32).to_be_bytes());
        for &(_, _, off) in &sliced_chunks {
            stco.extend_from_slice(&(off as u32).to_be_bytes());
        }
        payload.extend_from_slice(&build_box(b"stco", &stco));
    }

    build_box(b"stbl", &payload)
}

fn patch_mvhd_box(raw: &[u8], body_start: usize, seg_duration: f64) -> (Vec<u8>, u32) {
    let mut patched = raw.to_vec();
    let Some(&version) = patched.get(body_start) else {
        return (patched, 0);
    };
    if version == 0 && body_start + 20 <= patched.len() {
        let ts = read_u32_be(&patched, body_start + 12).unwrap_or(0);
        let new_dur = (seg_duration * ts as f64) as u32;
        patched[body_start + 16..body_start + 20].copy_from_slice(&new_dur.to_be_bytes());
        return (patched, ts);
    }
    if version == 1 && body_start + 32 <= patched.len() {
        let ts = read_u32_be(&patched, body_start + 20).unwrap_or(0);
        let new_dur = (seg_duration * ts as f64) as u64;
        patched[body_start + 24..body_start + 32].copy_from_slice(&new_dur.to_be_bytes());
        return (patched, ts);
    }
    (patched, 0)
}

fn patch_tkhd_box(raw: &[u8], body_start: usize, seg_duration: f64, movie_ts: u32) -> Vec<u8> {
    let mut patched = raw.to_vec();
    let Some(&version) = patched.get(body_start) else {
        return patched;
    };
    if version == 0 && body_start + 24 <= patched.len() {
        let d = (seg_duration * movie_ts as f64) as u32;
        patched[body_start + 20..body_start + 24].copy_from_slice(&d.to_be_bytes());
    } else if version == 1 && body_start + 36 <= patched.len() {
        let d = (seg_duration * movie_ts as f64) as u64;
        patched[body_start + 28..body_start + 36].copy_from_slice(&d.to_be_bytes());
    }
    patched
}

fn patch_mdhd_box(raw: &[u8], body_start: usize, seg_duration: f64) -> Vec<u8> {
    let mut patched = raw.to_vec();
    let Some(&version) = patched.get(body_start) else {
        return patched;
    };
    if version == 0 && body_start + 20 <= patched.len() {
        let ts = read_u32_be(&patched, body_start + 12).unwrap_or(0);
        let d = (seg_duration * ts as f64) as u32;
        patched[body_start + 16..body_start + 20].copy_from_slice(&d.to_be_bytes());
    } else if version == 1 && body_start + 32 <= patched.len() {
        let ts = read_u32_be(&patched, body_start + 20).unwrap_or(0);
        let d = (seg_duration * ts as f64) as u64;
        patched[body_start + 24..body_start + 32].copy_from_slice(&d.to_be_bytes());
    }
    patched
}

fn parse_ebml_varint(data: &[u8], pos: usize) -> Option<(u64, usize)> {
    let first = *data.get(pos)?;
    if first == 0 {
        return None;
    }
    let mut len = 1usize;
    let mut mask = 0x80u8;
    while len <= 8 && (first & mask) == 0 {
        len += 1;
        mask >>= 1;
    }
    if pos + len > data.len() {
        return None;
    }
    let mut val = (first & (mask - 1)) as u64;
    for i in 1..len {
        val = (val << 8) | data[pos + i] as u64;
    }
    Some((val, pos + len))
}

fn parse_ebml_id(data: &[u8], pos: usize) -> Option<(u32, usize)> {
    let first = *data.get(pos)?;
    if first == 0 {
        return None;
    }
    let mut len = 1usize;
    let mut mask = 0x80u8;
    while len <= 4 && (first & mask) == 0 {
        len += 1;
        mask >>= 1;
    }
    if pos + len > data.len() {
        return None;
    }
    let mut val = 0u32;
    for i in 0..len {
        val = (val << 8) | data[pos + i] as u32;
    }
    Some((val, pos + len))
}

fn parse_ebml_uint(data: &[u8], pos: usize, size: usize) -> Option<u64> {
    if size > 8 || pos + size > data.len() {
        return None;
    }
    let mut val = 0u64;
    for &b in &data[pos..pos + size] {
        val = (val << 8) | b as u64;
    }
    Some(val)
}

fn parse_ebml_float(data: &[u8], pos: usize, size: usize) -> Option<f64> {
    if size == 4 {
        let bytes: [u8; 4] = data.get(pos..pos + 4)?.try_into().ok()?;
        Some(f32::from_be_bytes(bytes) as f64)
    } else if size == 8 {
        let bytes: [u8; 8] = data.get(pos..pos + 8)?.try_into().ok()?;
        Some(f64::from_be_bytes(bytes))
    } else {
        None
    }
}

fn find_webm_index_hint(head: &[u8], file_size: u64) -> Option<IndexFetchHint> {
    let (_, pos) = parse_ebml_id(head, 0)?;
    let (ebml_sz, mut pos) = parse_ebml_varint(head, pos)?;
    pos = pos.checked_add(ebml_sz as usize)?;
    let (seg_id, pos2) = parse_ebml_id(head, pos)?;
    if seg_id != EBML_ID_SEGMENT {
        return None;
    }
    let (_, mut pos) = parse_ebml_varint(head, pos2)?;

    while pos < head.len() {
        let Some((elem_id, next_pos)) = parse_ebml_id(head, pos) else {
            break;
        };
        let Some((elem_sz, next_pos)) = parse_ebml_varint(head, next_pos) else {
            break;
        };
        let elem_end = (next_pos as u64).saturating_add(elem_sz);
        if elem_id == EBML_ID_CUES {
            if elem_end <= head.len() as u64 {
                return Some(IndexFetchHint::Ready);
            }
            if elem_end <= MAX_INDEX_SIZE as u64 && (file_size == 0 || elem_end <= file_size) {
                return Some(IndexFetchHint::FetchMore {
                    prefix: head.to_vec(),
                    offset: head.len() as u64,
                    length: elem_end - head.len() as u64,
                });
            }
            return None;
        }
        if elem_id == EBML_ID_CLUSTER {
            return None;
        }
        if elem_end > head.len() as u64 {
            if elem_end <= MAX_INDEX_SIZE as u64 && (file_size == 0 || elem_end <= file_size) {
                return Some(IndexFetchHint::FetchMore {
                    prefix: head.to_vec(),
                    offset: head.len() as u64,
                    length: elem_end - head.len() as u64,
                });
            }
            return None;
        }
        pos = elem_end as usize;
    }
    None
}

type WebmHeaderParsed = (u64, f64, Vec<(u64, u64)>);

fn parse_webm_header(data: &[u8]) -> Option<WebmHeaderParsed> {
    let (_, pos) = parse_ebml_id(data, 0)?;
    let (ebml_sz, mut pos) = parse_ebml_varint(data, pos)?;
    pos = pos.checked_add(ebml_sz as usize)?;
    let (seg_id, pos2) = parse_ebml_id(data, pos)?;
    if seg_id != EBML_ID_SEGMENT {
        return None;
    }
    let (_, mut pos) = parse_ebml_varint(data, pos2)?;
    let seg_data_offset = pos as u64;

    let mut duration = 0.0;
    let mut cues = Vec::new();
    while pos < data.len() {
        let Some((elem_id, next_pos)) = parse_ebml_id(data, pos) else {
            break;
        };
        let Some((elem_sz, next_pos)) = parse_ebml_varint(data, next_pos) else {
            break;
        };
        let elem_end = next_pos.saturating_add(elem_sz as usize);
        if elem_id == EBML_ID_INFO {
            if elem_end > data.len() {
                return None;
            }
            duration = parse_webm_info_duration(data, next_pos, elem_end);
            pos = elem_end;
        } else if elem_id == EBML_ID_CUES {
            if elem_end > data.len() {
                return None;
            }
            cues = parse_webm_cues(data, next_pos, elem_end);
            break;
        } else if elem_id == EBML_ID_CLUSTER {
            break;
        } else {
            pos = elem_end;
        }
    }
    if duration <= 0.0 {
        if let Some(&(last_ms, _)) = cues.last() {
            duration = last_ms as f64 / 1000.0;
        }
    }
    Some((seg_data_offset, duration, cues))
}

fn parse_webm_info_duration(data: &[u8], start: usize, end: usize) -> f64 {
    let mut scale = 1_000_000u64;
    let mut raw_dur = 0.0;
    let mut pos = start;
    while pos < end {
        let Some((id, next)) = parse_ebml_id(data, pos) else {
            break;
        };
        let Some((sz, next)) = parse_ebml_varint(data, next) else {
            break;
        };
        let sz = sz as usize;
        if next + sz > end {
            break;
        }
        if id == EBML_ID_TIMESTAMP_SCALE {
            scale = parse_ebml_uint(data, next, sz)
                .filter(|&v| v > 0)
                .unwrap_or(1_000_000);
        } else if id == EBML_ID_DURATION {
            raw_dur = parse_ebml_float(data, next, sz).unwrap_or(0.0);
        }
        pos = next + sz;
    }
    if raw_dur > 0.0 {
        raw_dur * scale as f64 / 1_000_000_000.0
    } else {
        0.0
    }
}

fn parse_webm_cues(data: &[u8], start: usize, end: usize) -> Vec<(u64, u64)> {
    let mut cues = Vec::new();
    let mut pos = start;
    while pos < end {
        let Some((id, next)) = parse_ebml_id(data, pos) else {
            break;
        };
        let Some((sz, next)) = parse_ebml_varint(data, next) else {
            break;
        };
        let elem_end = next.saturating_add(sz as usize);
        if elem_end > end {
            break;
        }
        if id == EBML_ID_CUE_POINT {
            if let Some(pt) = parse_cue_point(data, next, elem_end) {
                cues.push(pt);
            }
        }
        pos = elem_end;
    }
    cues
}

fn parse_cue_point(data: &[u8], start: usize, end: usize) -> Option<(u64, u64)> {
    let mut cue_time = None;
    let mut cluster_pos = None;
    let mut pos = start;
    while pos < end {
        let (id, next) = parse_ebml_id(data, pos)?;
        let (sz, next) = parse_ebml_varint(data, next)?;
        let sz = sz as usize;
        if next + sz > end {
            break;
        }
        if id == EBML_ID_CUE_TIME {
            cue_time = parse_ebml_uint(data, next, sz);
        } else if id == EBML_ID_CUE_TRACK_POSITIONS {
            let mut p2 = next;
            while p2 < next + sz {
                let Some((id2, n2)) = parse_ebml_id(data, p2) else {
                    break;
                };
                let Some((sz2, n2)) = parse_ebml_varint(data, n2) else {
                    break;
                };
                let sz2 = sz2 as usize;
                if n2 + sz2 > next + sz {
                    break;
                }
                if id2 == EBML_ID_CUE_CLUSTER_POSITION {
                    cluster_pos = parse_ebml_uint(data, n2, sz2);
                    break;
                }
                p2 = n2 + sz2;
            }
        }
        pos = next + sz;
    }
    Some((cue_time?, cluster_pos?))
}

fn build_webm_segment_range(data: &[u8], start_time: f64, end_time: f64) -> Option<SegmentRange> {
    let (seg_data_offset, _, cues) = parse_webm_header(data)?;
    if cues.is_empty() {
        return None;
    }
    let start_ms = start_time * 1000.0;
    let end_ms = end_time * 1000.0;
    let mut seg_start = seg_data_offset + cues.last()?.1;
    let mut seg_end = seg_start;
    let mut seg_start_time = 0.0;
    let mut seg_end_time = 0.0;

    for (i, &(cue_time, cue_pos)) in cues.iter().enumerate() {
        let abs_pos = seg_data_offset + cue_pos;
        if (cue_time as f64) <= start_ms {
            seg_start = abs_pos;
            seg_start_time = cue_time as f64 / 1000.0;
        }
        if (cue_time as f64) <= end_ms {
            seg_end = cues
                .get(i + 1)
                .map(|&(_, p)| seg_data_offset + p)
                .unwrap_or(abs_pos);
            seg_end_time = cues
                .get(i + 1)
                .map(|&(t, _)| t as f64 / 1000.0)
                .unwrap_or(cue_time as f64 / 1000.0);
        }
    }
    if seg_end <= seg_start {
        seg_end = data.len() as u64;
    }
    let header_len = (seg_start as usize).min(data.len());
    Some(SegmentRange {
        patched_header: data[..header_len].to_vec(),
        seg_start,
        seg_end,
        seg_start_time,
        seg_duration: (seg_end_time - seg_start_time).max(0.0),
    })
}

async fn fetch_range(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    offset: u64,
    length: u64,
) -> Result<Vec<u8>, RemoteClipError> {
    if length == 0 {
        return Ok(Vec::new());
    }
    let end = offset.saturating_add(length - 1);
    let mut req = client.get(url);
    if let Some(h) = headers {
        let mut clean = h.clone();
        clean.remove(reqwest::header::RANGE);
        req = req.headers(clean);
    }
    req = req
        .header(reqwest::header::RANGE, format!("bytes={}-{}", offset, end))
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    let resp = tokio::time::timeout(RANGE_TIMEOUT, req.send())
        .await
        .map_err(|_| RemoteClipError::Http("range timeout".into()))?
        .map_err(|e| RemoteClipError::Http(e.to_string()))?;
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(RemoteClipError::RangeNotSupported);
    }
    let bytes = tokio::time::timeout(RANGE_TIMEOUT, resp.bytes())
        .await
        .map_err(|_| RemoteClipError::Http("body timeout".into()))?
        .map_err(|e| RemoteClipError::Http(e.to_string()))?;
    Ok(bytes.to_vec())
}

pub async fn probe_remote_container(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
) -> Result<RemoteClipProbe, RemoteClipError> {
    let probe = probe_remote(client, url, headers, Duration::from_secs(15))
        .await
        .map_err(|e| RemoteClipError::Http(e.to_string()))?;
    if !probe.accept_ranges {
        return Err(RemoteClipError::RangeNotSupported);
    }
    let total_bytes = probe
        .content_length
        .ok_or(RemoteClipError::UnsupportedContainer)?;
    let init_len = INITIAL_PROBE_BYTES.min(total_bytes);
    let mut data = fetch_range(client, url, headers, 0, init_len).await?;

    for _ in 0..3 {
        match find_index_fetch_hint(&data, total_bytes) {
            Some(IndexFetchHint::Ready) => break,
            Some(IndexFetchHint::FetchMore {
                mut prefix,
                offset,
                length,
            }) => {
                let extra = fetch_range(client, url, headers, offset, length).await?;
                prefix.extend_from_slice(&extra);
                data = prefix;
            }
            None => return Err(RemoteClipError::UnsupportedContainer),
        }
    }

    let index = parse_container_index(&data).ok_or(RemoteClipError::UnsupportedContainer)?;
    Ok(RemoteClipProbe {
        format: index.format,
        duration_seconds: index.duration,
        total_bytes,
        header_data: data,
        index: Some(index),
    })
}

pub fn plan_remote_clip(
    probe: &RemoteClipProbe,
    start_time: f64,
    end_time: f64,
) -> Result<(RemoteClipPlan, SegmentRange), RemoteClipError> {
    let index = probe
        .index
        .as_ref()
        .ok_or(RemoteClipError::UnsupportedContainer)?;
    let seg = build_segment_range(&probe.header_data, index, start_time, end_time).ok_or(
        RemoteClipError::InvalidRange {
            start: start_time,
            end: end_time,
        },
    )?;
    let plan = RemoteClipPlan {
        format: index.format,
        total_bytes: probe.total_bytes,
        seg_start: seg.seg_start,
        seg_end: seg.seg_end,
        bytes_to_fetch: seg.seg_end.saturating_sub(seg.seg_start),
        seg_start_time: seg.seg_start_time,
        seg_duration: seg.seg_duration,
    };
    Ok((plan, seg))
}

pub async fn download_remote_clip_bytes(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    seg: &SegmentRange,
    dest_path: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<u64, RemoteClipError> {
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(RemoteClipError::Cancelled);
    }
    let body = fetch_range(
        client,
        url,
        headers,
        seg.seg_start,
        seg.seg_end.saturating_sub(seg.seg_start),
    )
    .await?;
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(RemoteClipError::Cancelled);
    }
    if let Some(parent) = dest_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = dest_path.with_extension("clip.tmp");
    let mut combined = Vec::with_capacity(seg.patched_header.len() + body.len());
    combined.extend_from_slice(&seg.patched_header);
    combined.extend_from_slice(&body);
    let len = combined.len() as u64;
    tokio::fs::write(&tmp, &combined).await?;
    tokio::fs::rename(&tmp, dest_path).await?;
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_progressive_mp4() -> Vec<u8> {
        let ftyp = build_box(b"ftyp", b"isom\x00\x00\x02\x00isom");
        let mut mvhd = vec![0u8; 100];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&10_000u32.to_be_bytes());
        let mvhd_box = build_box(b"mvhd", &mvhd);

        let mut tkhd = vec![0u8; 84];
        tkhd[20..24].copy_from_slice(&10_000u32.to_be_bytes());
        let tkhd_box = build_box(b"tkhd", &tkhd);

        let mut mdhd = vec![0u8; 24];
        mdhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mdhd[16..20].copy_from_slice(&10_000u32.to_be_bytes());
        let mdhd_box = build_box(b"mdhd", &mdhd);

        let mut hdlr = vec![0u8; 24];
        hdlr[8..12].copy_from_slice(b"vide");
        let hdlr_box = build_box(b"hdlr", &hdlr);

        let stsd_box = build_box(b"stsd", &[0u8; 16]);
        let mut stts = Vec::new();
        stts.extend_from_slice(&0u32.to_be_bytes());
        stts.extend_from_slice(&1u32.to_be_bytes());
        stts.extend_from_slice(&10u32.to_be_bytes());
        stts.extend_from_slice(&1000u32.to_be_bytes());
        let stts_box = build_box(b"stts", &stts);

        let mut stss = Vec::new();
        stss.extend_from_slice(&0u32.to_be_bytes());
        stss.extend_from_slice(&2u32.to_be_bytes());
        stss.extend_from_slice(&1u32.to_be_bytes());
        stss.extend_from_slice(&6u32.to_be_bytes());
        let stss_box = build_box(b"stss", &stss);

        let mut stsc = Vec::new();
        stsc.extend_from_slice(&0u32.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes());
        stsc.extend_from_slice(&1u32.to_be_bytes());
        let stsc_box = build_box(b"stsc", &stsc);

        let mut stsz = Vec::new();
        stsz.extend_from_slice(&0u32.to_be_bytes());
        stsz.extend_from_slice(&1000u32.to_be_bytes());
        stsz.extend_from_slice(&10u32.to_be_bytes());
        let stsz_box = build_box(b"stsz", &stsz);

        let build_moov = |base_off: u32| {
            let mut stco = Vec::new();
            stco.extend_from_slice(&0u32.to_be_bytes());
            stco.extend_from_slice(&10u32.to_be_bytes());
            for i in 0..10u32 {
                stco.extend_from_slice(&(base_off + i * 1000).to_be_bytes());
            }
            let stco_box = build_box(b"stco", &stco);
            let mut stbl_p = Vec::new();
            stbl_p.extend_from_slice(&stsd_box);
            stbl_p.extend_from_slice(&stts_box);
            stbl_p.extend_from_slice(&stss_box);
            stbl_p.extend_from_slice(&stsc_box);
            stbl_p.extend_from_slice(&stsz_box);
            stbl_p.extend_from_slice(&stco_box);
            let stbl = build_box(b"stbl", &stbl_p);
            let minf = build_box(b"minf", &stbl);
            let mut mdia_p = Vec::new();
            mdia_p.extend_from_slice(&mdhd_box);
            mdia_p.extend_from_slice(&hdlr_box);
            mdia_p.extend_from_slice(&minf);
            let mdia = build_box(b"mdia", &mdia_p);
            let mut trak_p = Vec::new();
            trak_p.extend_from_slice(&tkhd_box);
            trak_p.extend_from_slice(&mdia);
            let trak = build_box(b"trak", &trak_p);
            let mut moov_p = Vec::new();
            moov_p.extend_from_slice(&mvhd_box);
            moov_p.extend_from_slice(&trak);
            build_box(b"moov", &moov_p)
        };

        let dummy = build_moov(0);
        let mdat_data_start = (ftyp.len() + dummy.len() + 8) as u32;
        let moov = build_moov(mdat_data_start);
        let mut mdat_payload = Vec::with_capacity(10_000);
        for i in 0..10u8 {
            mdat_payload.extend(std::iter::repeat_n(i + 1, 1000));
        }
        let mdat = build_box(b"mdat", &mdat_payload);

        let mut file = Vec::new();
        file.extend_from_slice(&ftyp);
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
        file
    }

    #[test]
    fn parses_progressive_mp4_and_rewrites_moov_for_keyframe_aligned_clip() {
        let mp4 = synthetic_progressive_mp4();
        let idx = parse_container_index(&mp4).unwrap();
        assert_eq!(idx.format, ContainerFormat::Mp4);
        assert!((idx.duration - 10.0).abs() < 0.01);
        assert_eq!(idx.tracks.len(), 1);

        let seg = build_segment_range(&mp4, &idx, 5.0, 8.0).unwrap();
        assert!((seg.seg_start_time - 5.0).abs() < 0.01);
        assert!((seg.seg_duration - 3.0).abs() < 0.01);
        assert_eq!(seg.seg_end - seg.seg_start, 3000);

        let mut clipped = seg.patched_header.clone();
        clipped.extend_from_slice(&mp4[seg.seg_start as usize..seg.seg_end as usize]);
        let reparsed = parse_container_index(&clipped).unwrap();
        assert!((reparsed.duration - 3.0).abs() < 0.01);
        assert_eq!(reparsed.tracks[0].sample_sizes.len(), 3);
        let first_off = reparsed.tracks[0].sample_offsets[0] as usize;
        assert_eq!(&clipped[first_off..first_off + 4], &[6, 6, 6, 6]);
    }

    #[tokio::test]
    async fn probes_and_fetches_only_clip_span_over_http_range() {
        let mp4 = synthetic_progressive_mp4();
        let body = mp4.clone();
        let (base, _log) = crate::core::http_fetcher::test_server::spawn(move |_, req| {
            crate::core::http_fetcher::test_server::serve_bytes(&body, req)
        })
        .await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let url = format!("{base}/video.mp4");
        let probe = probe_remote_container(&client, &url, None).await.unwrap();
        assert_eq!(probe.format, ContainerFormat::Mp4);
        let (plan, seg) = plan_remote_clip(&probe, 5.0, 8.0).unwrap();
        assert_eq!(plan.bytes_to_fetch, 3000);

        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("clip.mp4");
        let written = download_remote_clip_bytes(&client, &url, None, &seg, &out, None)
            .await
            .unwrap();
        assert!(written < mp4.len() as u64);
        let bytes = std::fs::read(&out).unwrap();
        let re = parse_container_index(&bytes).unwrap();
        assert!((re.duration - 3.0).abs() < 0.01);
    }
}
