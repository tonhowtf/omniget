use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_foundation::{NSArray, NSError, NSOperatingSystemVersion, NSProcessInfo};

use super::{to_stereo, End, Sound};
use crate::error::{LinkError, Result};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const AUDIO: isize = 1;
const ANSWER: Duration = Duration::from_secs(10);
const WAITING: usize = 64;
const FRAMEWORK: &std::ffi::CStr =
    c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";

#[repr(C)]
#[derive(Clone, Copy)]
struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}

// SAFETY: same layout as CMTime.
unsafe impl Encode for Time {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
    );
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}

#[repr(C)]
struct Buffers {
    count: u32,
    list: [Buffer; 8],
}

#[link(name = "CoreMedia", kind = "framework")]
extern "C" {
    fn CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sample: *const c_void,
        needed: *mut usize,
        list: *mut Buffers,
        size: usize,
        structure: *const c_void,
        memory: *const c_void,
        flags: u32,
        block: *mut *const c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
}

extern "C" {
    fn dlopen(path: *const std::ffi::c_char, mode: i32) -> *mut c_void;
}

pub fn available() -> bool {
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(NSOperatingSystemVersion {
        majorVersion: 13,
        minorVersion: 0,
        patchVersion: 0,
    })
}

enum Heard {
    Samples(Vec<i16>),
    Stopped,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the only state is a thread-safe sender.
    #[unsafe(super(NSObject))]
    #[name = "OmniGetSystemSound"]
    #[ivars = SyncSender<Heard>]
    struct Ear;

    impl Ear {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn sample(&self, _stream: &AnyObject, sample: *const c_void, kind: isize) {
            if kind != AUDIO || sample.is_null() {
                return;
            }
            // SAFETY: ScreenCaptureKit keeps the sample alive during this call.
            let samples = unsafe { samples(sample) };
            if samples.iter().any(|s| *s != 0) {
                let _ = self.ivars().try_send(Heard::Samples(samples));
            }
        }

        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &AnyObject, _error: *const NSError) {
            let _ = self.ivars().try_send(Heard::Stopped);
        }
    }

    unsafe impl NSObjectProtocol for Ear {}
);

impl Ear {
    fn new(to: SyncSender<Heard>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(to);
        // SAFETY: plain NSObject initializer.
        unsafe { msg_send![super(this), init] }
    }
}

// SAFETY: `sample` must be a live CMSampleBuffer holding 32-bit float audio.
unsafe fn samples(sample: *const c_void) -> Vec<i16> {
    let empty = Buffer {
        channels: 0,
        bytes: 0,
        data: std::ptr::null_mut(),
    };
    let mut buffers = Buffers {
        count: 0,
        list: [empty; 8],
    };
    let mut size = 0;
    let measured = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sample,
        &mut size,
        std::ptr::null_mut(),
        0,
        std::ptr::null(),
        std::ptr::null(),
        0,
        std::ptr::null_mut(),
    );
    if measured != 0 || size > std::mem::size_of::<Buffers>() {
        return Vec::new();
    }
    let mut block = std::ptr::null();
    let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sample,
        std::ptr::null_mut(),
        &mut buffers,
        size,
        std::ptr::null(),
        std::ptr::null(),
        0,
        &mut block,
    );
    if status != 0 {
        return Vec::new();
    }
    let planes: Vec<(&[f32], usize)> = buffers
        .list
        .iter()
        .take(buffers.count as usize)
        .filter(|b| !b.data.is_null() && b.data.cast::<f32>().is_aligned())
        .map(|b| {
            (
                std::slice::from_raw_parts(b.data.cast::<f32>(), b.bytes as usize / 4),
                b.channels as usize,
            )
        })
        .collect();
    let heard = match planes.as_slice() {
        [] => Vec::new(),
        [(only, channels)] => to_stereo(only, *channels),
        [(left, _), (right, _), ..] => {
            let woven: Vec<f32> = left
                .iter()
                .zip(*right)
                .flat_map(|(l, r)| [*l, *r])
                .collect();
            to_stereo(&woven, CHANNELS)
        }
    };
    if !block.is_null() {
        CFRelease(block);
    }
    heard
}

fn load() {
    // SAFETY: loads a system framework by its absolute path; RTLD_LAZY is 1.
    unsafe { dlopen(FRAMEWORK.as_ptr(), 1) };
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass> {
    AnyClass::get(name).ok_or_else(|| LinkError::Unsupported(crate::says::NO_SOUND.into()))
}

fn told(error: *const NSError) -> LinkError {
    // SAFETY: the pointer is either null or an NSError alive for this call.
    let why = unsafe { error.as_ref() }
        .map(|e| e.localizedDescription().to_string())
        .unwrap_or_else(|| "no answer from macOS".into());
    LinkError::Io(format!("sound: {why}"))
}

fn silent() -> LinkError {
    told(std::ptr::null())
}

fn displays(content: &'static AnyClass) -> Result<Retained<AnyObject>> {
    let (tell, answer) = sync_channel(1);
    let done = RcBlock::new(move |found: *mut AnyObject, error: *mut NSError| {
        // SAFETY: the content is alive for this call and is retained before it returns.
        let found = unsafe { Retained::retain(found) };
        let _ = tell.try_send(found.map(Kept).ok_or_else(|| told(error)));
    });
    // SAFETY: documented class method; the block outlives the call because it is copied.
    let _: () = unsafe {
        msg_send![
            content,
            getShareableContentExcludingDesktopWindows: Bool::YES,
            onScreenWindowsOnly: Bool::YES,
            completionHandler: &*done
        ]
    };
    answer
        .recv_timeout(ANSWER)
        .map_err(|_| silent())?
        .map(|kept| kept.0)
}

struct Kept(Retained<AnyObject>);

// SAFETY: SCShareableContent is immutable and only moves to the waiting thread.
unsafe impl Send for Kept {}

struct Stream(Retained<AnyObject>);

impl Stream {
    fn turn(&self, on: bool) -> Result<()> {
        let (tell, answer) = sync_channel(1);
        let done = RcBlock::new(move |error: *mut NSError| {
            let _ = tell.try_send(if error.is_null() {
                Ok(())
            } else {
                Err(told(error))
            });
        });
        // SAFETY: documented instance methods taking a one-argument completion block.
        unsafe {
            if on {
                let _: () = msg_send![&*self.0, startCaptureWithCompletionHandler: &*done];
            } else {
                let _: () = msg_send![&*self.0, stopCaptureWithCompletionHandler: &*done];
            }
        }
        answer.recv_timeout(ANSWER).map_err(|_| silent())?
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.turn(false);
    }
}

// SAFETY: `settings` must be SCStreamConfiguration on macOS 13 or newer.
unsafe fn sound_only(settings: &AnyClass) -> Retained<AnyObject> {
    let settings: Retained<AnyObject> = msg_send![settings, new];
    let slow = Time {
        value: 10,
        scale: 1,
        flags: 1,
        epoch: 0,
    };
    let _: () = msg_send![&*settings, setCapturesAudio: Bool::YES];
    let _: () = msg_send![&*settings, setExcludesCurrentProcessAudio: Bool::YES];
    let _: () = msg_send![&*settings, setSampleRate: RATE as isize];
    let _: () = msg_send![&*settings, setChannelCount: CHANNELS as isize];
    let _: () = msg_send![&*settings, setWidth: 2usize];
    let _: () = msg_send![&*settings, setHeight: 2usize];
    let _: () = msg_send![&*settings, setMinimumFrameInterval: slow];
    settings
}

fn open(ear: &Ear) -> Result<Stream> {
    load();
    let content = displays(class(c"SCShareableContent")?)?;
    let (filter, settings, stream) = (
        class(c"SCContentFilter")?,
        class(c"SCStreamConfiguration")?,
        class(c"SCStream")?,
    );
    let queue = DispatchQueue::new("omniget.sound", DispatchQueueAttr::SERIAL);
    // SAFETY: documented selectors of macOS 13, with matching argument types.
    unsafe {
        let screens: Retained<NSArray<AnyObject>> = msg_send![&*content, displays];
        let screen = screens.firstObject().ok_or_else(silent)?;
        let none = NSArray::<AnyObject>::new();
        let filter: Allocated<AnyObject> = msg_send![filter, alloc];
        let filter: Retained<AnyObject> =
            msg_send![filter, initWithDisplay: &*screen, excludingWindows: &*none];
        let settings = sound_only(settings);
        let stream: Allocated<AnyObject> = msg_send![stream, alloc];
        let stream: Retained<AnyObject> = msg_send![
            stream,
            initWithFilter: &*filter,
            configuration: &*settings,
            delegate: ear
        ];
        let mut error: *mut NSError = std::ptr::null_mut();
        let added: Bool = msg_send![
            &*stream,
            addStreamOutput: ear,
            type: AUDIO,
            sampleHandlerQueue: &*queue,
            error: &mut error
        ];
        if !added.as_bool() {
            return Err(told(error));
        }
        let stream = Stream(stream);
        stream.turn(true)?;
        Ok(stream)
    }
}

pub fn listen(stop: &AtomicBool, heard: &dyn Fn(Sound) -> bool) -> Result<End> {
    // SAFETY: read-only query of the Screen Recording permission.
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        return Err(LinkError::Unsupported(crate::says::NO_SOUND.into()));
    }
    let (to, from) = sync_channel(WAITING);
    let ear = Ear::new(to);
    let _stream = objc2::rc::autoreleasepool(|_| open(&ear))?;
    while !stop.load(Ordering::Relaxed) {
        match from.recv_timeout(Duration::from_millis(100)) {
            Ok(Heard::Samples(samples)) => {
                if !heard(Sound {
                    rate: RATE,
                    samples,
                }) {
                    return Ok(End::Finished);
                }
            }
            Ok(Heard::Stopped) | Err(RecvTimeoutError::Disconnected) => return Ok(End::Reopen),
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    Ok(End::Finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Format {
        rate: f64,
        id: u32,
        flags: u32,
        packet_bytes: u32,
        packet_frames: u32,
        frame_bytes: u32,
        channels: u32,
        bits: u32,
        reserved: u32,
    }

    #[link(name = "CoreMedia", kind = "framework")]
    extern "C" {
        fn CMAudioFormatDescriptionCreate(
            memory: *const c_void,
            format: *const Format,
            layout_size: usize,
            layout: *const c_void,
            cookie_size: usize,
            cookie: *const c_void,
            extensions: *const c_void,
            out: *mut *const c_void,
        ) -> i32;
        fn CMAudioSampleBufferCreateWithPacketDescriptions(
            memory: *const c_void,
            data: *const c_void,
            ready: u8,
            make_ready: *const c_void,
            context: *const c_void,
            format: *const c_void,
            frames: isize,
            at: Time,
            packets: *const c_void,
            out: *mut *const c_void,
        ) -> i32;
        fn CMSampleBufferSetDataBufferFromAudioBufferList(
            sample: *const c_void,
            structure: *const c_void,
            memory: *const c_void,
            flags: u32,
            list: *const Buffers,
        ) -> i32;
    }

    fn through_core_media(planes: &mut [Vec<f32>], channels: u32) -> Vec<i16> {
        let planar = planes.len() > 1;
        let each = if planar { 1 } else { channels };
        let frames = planes[0].len() / each as usize;
        let format = Format {
            rate: f64::from(RATE),
            id: u32::from_be_bytes(*b"lpcm"),
            flags: 1 | 8 | if planar { 32 } else { 0 },
            packet_bytes: 4 * each,
            packet_frames: 1,
            frame_bytes: 4 * each,
            channels,
            bits: 32,
            reserved: 0,
        };
        let mut list = Buffers {
            count: planes.len() as u32,
            list: [Buffer {
                channels: 0,
                bytes: 0,
                data: std::ptr::null_mut(),
            }; 8],
        };
        for (slot, plane) in list.list.iter_mut().zip(planes) {
            *slot = Buffer {
                channels: each,
                bytes: (plane.len() * 4) as u32,
                data: plane.as_mut_ptr().cast(),
            };
        }
        let (nil, start) = (
            std::ptr::null(),
            Time {
                value: 0,
                scale: RATE as i32,
                flags: 1,
                epoch: 0,
            },
        );
        // SAFETY: every pointer is null or outlives the calls, and what is created is released.
        unsafe {
            let (mut described, mut sample) = (nil, nil);
            assert_eq!(
                CMAudioFormatDescriptionCreate(nil, &format, 0, nil, 0, nil, nil, &mut described),
                0
            );
            assert_eq!(
                CMAudioSampleBufferCreateWithPacketDescriptions(
                    nil,
                    nil,
                    0,
                    nil,
                    nil,
                    described,
                    frames as isize,
                    start,
                    nil,
                    &mut sample
                ),
                0
            );
            assert_eq!(
                CMSampleBufferSetDataBufferFromAudioBufferList(sample, nil, nil, 0, &list),
                0
            );
            let heard = samples(sample);
            CFRelease(sample);
            CFRelease(described);
            heard
        }
    }

    #[test]
    fn both_layouts_of_the_system_become_stereo() {
        let expected = [32_767, -32_767, 16_383, 0];
        assert_eq!(
            through_core_media(&mut [vec![1.0, 0.5], vec![-1.0, 0.0]], 2),
            expected
        );
        assert_eq!(
            through_core_media(&mut [vec![1.0, -1.0, 0.5, 0.0]], 2),
            expected
        );
        assert_eq!(
            through_core_media(&mut [vec![1.0, 0.5]], 1),
            [32_767, 32_767, 16_383, 16_383]
        );
    }

    #[test]
    fn the_system_has_what_the_capture_asks_for() {
        if !available() {
            return;
        }
        load();
        // SAFETY: getters that match the properties set by `sound_only`.
        unsafe {
            let settings = sound_only(class(c"SCStreamConfiguration").unwrap());
            let audio: Bool = msg_send![&*settings, capturesAudio];
            let own: Bool = msg_send![&*settings, excludesCurrentProcessAudio];
            let rate: isize = msg_send![&*settings, sampleRate];
            let channels: isize = msg_send![&*settings, channelCount];
            let slow: Time = msg_send![&*settings, minimumFrameInterval];
            assert!(audio.as_bool() && own.as_bool());
            assert_eq!((rate, channels), (48_000, 2));
            assert_eq!((slow.value, slow.scale), (10, 1));
        }
        let stream = class(c"SCStream").unwrap();
        for method in [
            objc2::sel!(initWithFilter:configuration:delegate:),
            objc2::sel!(addStreamOutput:type:sampleHandlerQueue:error:),
            objc2::sel!(startCaptureWithCompletionHandler:),
            objc2::sel!(stopCaptureWithCompletionHandler:),
        ] {
            assert!(stream.instance_method(method).is_some(), "{method}");
        }
        assert!(class(c"SCContentFilter")
            .unwrap()
            .instance_method(objc2::sel!(initWithDisplay:excludingWindows:))
            .is_some());
        assert!(class(c"SCShareableContent")
            .unwrap()
            .class_method(objc2::sel!(getShareableContentExcludingDesktopWindows:onScreenWindowsOnly:completionHandler:))
            .is_some());
    }
}
