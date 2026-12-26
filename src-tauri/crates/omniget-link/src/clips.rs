use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

use arboard::{Clipboard, ImageData};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

use crate::error::{LinkError, Result};
use crate::proto::{MAX_BLOB, MAX_TEXT};

const LOOK_EVERY: Duration = Duration::from_millis(350);
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_WAITING: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image {
        width: u32,
        height: u32,
        png: Vec<u8>,
    },
    Files(Vec<PathBuf>),
}

impl Content {
    fn fingerprint(&self) -> u64 {
        let mut hash = xxhash_rust::xxh3::Xxh3::new();
        match self {
            Self::Text(text) => {
                hash.update(b"t");
                hash.update(text.as_bytes());
            }
            Self::Image { width, height, png } => {
                hash.update(b"i");
                hash.update(&width.to_be_bytes());
                hash.update(&height.to_be_bytes());
                hash.update(png);
            }
            Self::Files(paths) => {
                hash.update(b"f");
                for path in paths {
                    hash.update(path.as_os_str().as_encoded_bytes());
                    hash.update(&[0]);
                }
            }
        }
        hash.digest()
    }
}

fn clip_error(e: arboard::Error) -> LinkError {
    LinkError::Io(format!("clipboard: {e}"))
}

#[cfg(target_os = "windows")]
fn mark() -> Option<u64> {
    // SAFETY: takes no arguments and only reads a counter.
    let mark = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (mark != 0).then_some(u64::from(mark))
}

#[cfg(target_os = "macos")]
fn mark() -> Option<u64> {
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    Some(board.changeCount() as u64)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn mark() -> Option<u64> {
    None
}

fn found<T>(asked: std::result::Result<T, arboard::Error>) -> Result<Option<T>> {
    match asked {
        Ok(content) => Ok(Some(content)),
        Err(e @ arboard::Error::ClipboardOccupied) => Err(clip_error(e)),
        Err(_) => Ok(None),
    }
}

fn read_from(board: &mut Clipboard) -> Result<Option<Content>> {
    if let Some(paths) = found(board.get().file_list())?.filter(|p| !p.is_empty()) {
        return Ok(Some(Content::Files(paths)));
    }
    if let Some(text) = found(board.get_text())?.filter(|t| !t.is_empty()) {
        return Ok((text.len() <= MAX_TEXT).then_some(Content::Text(text)));
    }
    if cfg!(target_os = "linux") {
        return Ok(None);
    }
    let Some(image) = found(board.get_image())? else {
        return Ok(None);
    };
    let (width, height) = (image.width as u32, image.height as u32);
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Ok(None);
    }
    let mut png = Vec::new();
    PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Sub)
        .write_image(&image.bytes, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| LinkError::Io(e.to_string()))?;
    Ok((png.len() <= MAX_BLOB).then_some(Content::Image { width, height, png }))
}

fn write_to(board: &mut Clipboard, content: &Content) -> Result<()> {
    match content {
        Content::Text(text) => board.set_text(text.as_str()).map_err(clip_error),
        Content::Files(paths) => board.set().file_list(paths).map_err(clip_error),
        Content::Image { png, .. } => {
            let image = decode(png)?;
            board
                .set_image(ImageData {
                    width: image.width() as usize,
                    height: image.height() as usize,
                    bytes: Cow::Owned(image.into_raw()),
                })
                .map_err(clip_error)
        }
    }
}

pub fn read() -> Result<Option<Content>> {
    read_from(&mut Clipboard::new().map_err(clip_error)?)
}

pub fn write(content: &Content) -> Result<()> {
    write_to(&mut Clipboard::new().map_err(clip_error)?, content)
}

fn decode(png: &[u8]) -> Result<image::RgbaImage> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(MAX_PIXELS * 4);
    reader.limits(limits);
    Ok(reader
        .decode()
        .map_err(|e| LinkError::Protocol(format!("clipboard picture: {e}")))?
        .into_rgba8())
}

trait Board {
    fn mark(&mut self) -> Option<u64>;
    fn read(&mut self) -> Result<Option<Content>>;
    fn write(&mut self, content: &Content) -> Result<()>;
}

#[derive(Default)]
struct System(Option<Clipboard>);

impl System {
    fn board(&mut self) -> Result<&mut Clipboard> {
        match &mut self.0 {
            Some(board) => Ok(board),
            missing => Ok(missing.insert(Clipboard::new().map_err(clip_error)?)),
        }
    }
}

impl Board for System {
    fn mark(&mut self) -> Option<u64> {
        mark()
    }

    fn read(&mut self) -> Result<Option<Content>> {
        read_from(self.board()?)
    }

    fn write(&mut self, content: &Content) -> Result<()> {
        write_to(self.board()?, content)
    }
}

struct Memory {
    mark: Option<u64>,
    print: u64,
}

impl Memory {
    fn news(&mut self, board: &mut dyn Board) -> Option<Content> {
        let now = board.mark();
        if now.is_some() && now == self.mark {
            return None;
        }
        // WHY: another program may still be writing, so a refused read is tried again on the next look.
        let content = board.read().ok()?;
        self.mark = now;
        let content = content?;
        let print = content.fingerprint();
        (std::mem::replace(&mut self.print, print) != print).then_some(content)
    }

    fn put(&mut self, board: &mut dyn Board, content: &Content) -> Result<()> {
        self.print = content.fingerprint();
        board.write(content)?;
        self.mark = board.mark();
        Ok(())
    }
}

pub struct Watch {
    paused: Arc<AtomicBool>,
    incoming: mpsc::SyncSender<Content>,
}

impl Watch {
    pub fn start(
        tell_current: bool,
        heard: impl Fn(Content) -> bool + Send + 'static,
    ) -> Result<Self> {
        Self::with(System::default, tell_current, heard)
    }

    fn with<B: Board>(
        board: impl FnOnce() -> B + Send + 'static,
        tell_current: bool,
        heard: impl Fn(Content) -> bool + Send + 'static,
    ) -> Result<Self> {
        let (incoming, inbox) = mpsc::sync_channel::<Content>(MAX_WAITING);
        let paused = Arc::new(AtomicBool::new(false));
        let wait = paused.clone();
        std::thread::Builder::new()
            .name("link-clipboard".into())
            .spawn(move || {
                let mut board = board();
                let mut memory = Memory {
                    mark: None,
                    print: 0,
                };
                if !tell_current {
                    memory.news(&mut board);
                }
                loop {
                    match inbox.recv_timeout(LOOK_EVERY) {
                        Ok(content) => {
                            if let Err(e) = memory.put(&mut board, &content) {
                                tracing::info!("[link] {e}");
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if wait.load(Ordering::Relaxed) {
                        continue;
                    }
                    if memory.news(&mut board).is_some_and(|c| !heard(c)) {
                        break;
                    }
                }
            })?;
        Ok(Self { paused, incoming })
    }

    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }

    pub fn put(&self, content: Content) {
        if self.incoming.try_send(content).is_err() {
            tracing::debug!("[link] a clipboard change was dropped");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    fn picture(shade: u8) -> Content {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[shade, 2, 3, 255], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        Content::Image {
            width: 1,
            height: 1,
            png,
        }
    }

    #[test]
    fn pictures_from_the_network_have_a_size_limit() {
        let Content::Image { mut png, .. } = picture(1) else {
            unreachable!()
        };
        assert_eq!(decode(&png).unwrap().dimensions(), (1, 1));
        png[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        assert!(decode(&png).is_err());
        assert!(decode(b"not a picture").is_err());
    }

    #[test]
    fn different_contents_have_different_fingerprints() {
        let a = Content::Text("a".into());
        let b = Content::Text("b".into());
        let f = Content::Files(vec!["a".into()]);
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), f.fingerprint());
        assert_eq!(a.fingerprint(), Content::Text("a".into()).fingerprint());
        assert_ne!(picture(1).fingerprint(), picture(2).fingerprint());
    }

    #[derive(Default)]
    struct Shelf {
        marks: u64,
        holds: Option<Content>,
        busy: bool,
        repaints: bool,
    }

    #[derive(Clone, Default)]
    struct Pretend(Arc<Mutex<Shelf>>);

    impl Pretend {
        fn copy(&self, content: Content) {
            let mut shelf = self.0.lock().unwrap();
            shelf.marks += 1;
            shelf.holds = Some(content);
        }
    }

    impl Board for Pretend {
        fn mark(&mut self) -> Option<u64> {
            Some(self.0.lock().unwrap().marks)
        }

        fn read(&mut self) -> Result<Option<Content>> {
            let shelf = self.0.lock().unwrap();
            if shelf.busy {
                return Err(LinkError::Io("clipboard: busy".into()));
            }
            Ok(shelf.holds.clone())
        }

        fn write(&mut self, content: &Content) -> Result<()> {
            let repaints = self.0.lock().unwrap().repaints;
            self.copy(if repaints {
                picture(99)
            } else {
                content.clone()
            });
            Ok(())
        }
    }

    fn fresh() -> (Memory, Pretend) {
        let memory = Memory {
            mark: None,
            print: 0,
        };
        (memory, Pretend::default())
    }

    #[test]
    fn two_pictures_of_the_same_size_are_both_told() {
        let (mut memory, mut board) = fresh();
        board.copy(picture(1));
        assert_eq!(memory.news(&mut board), Some(picture(1)));
        assert_eq!(memory.news(&mut board), None);
        board.copy(picture(2));
        assert_eq!(memory.news(&mut board), Some(picture(2)));
    }

    #[test]
    fn a_busy_clipboard_is_read_again() {
        let (mut memory, mut board) = fresh();
        board.copy(Content::Text("copied".into()));
        board.0.lock().unwrap().busy = true;
        assert_eq!(memory.news(&mut board), None);
        board.0.lock().unwrap().busy = false;
        let told = memory.news(&mut board);
        assert_eq!(told, Some(Content::Text("copied".into())));
    }

    #[test]
    fn what_came_from_the_other_side_is_not_sent_back() {
        let (mut memory, mut board) = fresh();
        board.0.lock().unwrap().repaints = true;
        memory.put(&mut board, &picture(1)).unwrap();
        assert_eq!(memory.news(&mut board), None);
        board.copy(Content::Text("mine".into()));
        assert!(memory.news(&mut board).is_some());
    }

    #[test]
    fn the_watcher_writes_and_listens_on_its_own_thread() {
        let (told, news) = mpsc::channel();
        let board = Pretend::default();
        board.copy(Content::Text("old".into()));
        let shelf = board.clone();
        let watch = Watch::with(
            move || shelf,
            false,
            move |content| told.send(content).is_ok(),
        )
        .unwrap();
        watch.put(Content::Text("theirs".into()));
        let started = std::time::Instant::now();
        while board.0.lock().unwrap().holds != Some(Content::Text("theirs".into())) {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        board.copy(Content::Text("mine".into()));
        let first = news.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(first, Content::Text("mine".into()));
    }
}
