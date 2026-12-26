use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::error::{LinkError, Result};

const REOPEN: Duration = Duration::from_millis(300);
const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Finished,
    Reopen,
}

pub struct Sound {
    pub rate: u32,
    pub samples: Vec<i16>,
}

impl Sound {
    pub fn packet(&self) -> (Vec<u8>, Vec<u8>) {
        let mut head = Vec::with_capacity(8);
        head.extend_from_slice(&self.rate.to_be_bytes());
        head.extend_from_slice(&[2, 0, 0, 0]);
        let body = self.samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        (head, body)
    }
}

pub fn available() -> bool {
    #[cfg(target_os = "macos")]
    return platform::available();
    #[cfg(not(target_os = "macos"))]
    cfg!(any(target_os = "windows", target_os = "linux"))
}

pub struct Listener {
    stop: Arc<AtomicBool>,
}

impl Listener {
    pub fn start(
        heard: impl Fn(Sound) -> bool + Send + 'static,
        failed: impl Fn(LinkError) + Send + 'static,
    ) -> Result<Self> {
        if !available() {
            return Err(LinkError::Unsupported(crate::says::NO_SOUND.into()));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name("link-audio".into())
            .spawn(move || {
                keep_listening(&flag, &|| platform::listen(&flag, &heard), &failed, RETRY);
            })?;
        Ok(Self { stop })
    }
}

fn keep_listening(
    stop: &AtomicBool,
    listen: &dyn Fn() -> Result<End>,
    failed: &dyn Fn(LinkError),
    retry: Duration,
) {
    let mut told = false;
    while !stop.load(Ordering::Relaxed) {
        let pause = match listen() {
            Ok(End::Finished) => return,
            Ok(End::Reopen) => {
                told = false;
                REOPEN
            }
            Err(e) => {
                if !std::mem::replace(&mut told, true) {
                    failed(e);
                }
                retry
            }
        };
        std::thread::sleep(pause);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn to_stereo(frames: &[f32], channels: usize) -> Vec<i16> {
    let level = |v: f32| (v.clamp(-1.0, 1.0) * 32_767.0) as i16;
    frames
        .chunks_exact(channels.max(1))
        .flat_map(|frame| {
            let left = frame[0];
            let right = frame.get(1).copied().unwrap_or(left);
            [level(left), level(right)]
        })
        .collect()
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    use super::{to_stereo, End, Sound};
    use crate::error::{LinkError, Result};

    struct Com;

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: balances the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
    }

    fn failed(e: windows::core::Error) -> LinkError {
        LinkError::Io(format!("sound: {}", e.message()))
    }

    pub fn listen(stop: &AtomicBool, heard: &dyn Fn(Sound) -> bool) -> Result<End> {
        // SAFETY: COM is started for this thread and the interfaces below never leave it.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(failed)?
        };
        let _com = Com;
        session(stop, heard)
    }

    // SAFETY: the caller has started COM on this thread.
    unsafe fn name_of(device: &IMMDevice) -> Option<String> {
        let id = device.GetId().ok()?;
        let name = id.to_string().ok();
        CoTaskMemFree(Some(id.as_ptr().cast()));
        name
    }

    fn session(stop: &AtomicBool, heard: &dyn Fn(Sound) -> bool) -> Result<End> {
        // SAFETY: every pointer returned by WASAPI is used only between GetBuffer and
        // ReleaseBuffer, and the mix format is copied before it is freed.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(failed)?;
            let device = devices
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(failed)?;
            let opened = name_of(&device);
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(failed)?;
            let format = client.GetMixFormat().map_err(failed)?;
            let WAVEFORMATEX {
                nChannels: channels,
                nSamplesPerSec: rate,
                wBitsPerSample: bits,
                wFormatTag: kind,
                ..
            } = *format;
            let float = bits == 32
                && (u32::from(kind) == WAVE_FORMAT_IEEE_FLOAT
                    || (u32::from(kind) == WAVE_FORMAT_EXTENSIBLE
                        && std::ptr::addr_of!((*format.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat)
                            .read_unaligned()
                            == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT));
            let started = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                format,
                None,
            );
            CoTaskMemFree(Some(format.cast()));
            started.map_err(failed)?;
            if !float {
                return Err(LinkError::Unsupported("unknown sound format".into()));
            }
            let capture: IAudioCaptureClient = client.GetService().map_err(failed)?;
            client.Start().map_err(failed)?;
            let channels = usize::from(channels);
            let mut checked = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                if checked.elapsed() > Duration::from_secs(1) {
                    checked = Instant::now();
                    let now = devices
                        .GetDefaultAudioEndpoint(eRender, eConsole)
                        .ok()
                        .and_then(|device| name_of(&device));
                    if now != opened {
                        let _ = client.Stop();
                        return Ok(End::Reopen);
                    }
                }
                let mut samples = Vec::new();
                loop {
                    let Ok(waiting) = capture.GetNextPacketSize() else {
                        return Ok(End::Reopen);
                    };
                    if waiting == 0 {
                        break;
                    }
                    let mut data = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    if capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .is_err()
                    {
                        return Ok(End::Reopen);
                    }
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                        let values = std::slice::from_raw_parts(
                            data.cast::<f32>(),
                            frames as usize * channels,
                        );
                        samples.extend(to_stereo(values, channels));
                    }
                    if capture.ReleaseBuffer(frames).is_err() {
                        return Ok(End::Reopen);
                    }
                }
                if !samples.is_empty() && !heard(Sound { rate, samples }) {
                    let _ = client.Stop();
                    return Ok(End::Finished);
                }
            }
            let _ = client.Stop();
            Ok(End::Finished)
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{End, Sound};
    use crate::error::{LinkError, Result};

    pub fn listen(stop: &AtomicBool, heard: &dyn Fn(Sound) -> bool) -> Result<End> {
        let mut end = End::Reopen;
        let mut child = omniget_core::core::process::std_command("parec")
            .args([
                "--device=@DEFAULT_MONITOR@",
                "--format=s16le",
                "--rate=48000",
                "--channels=2",
                "--latency-msec=20",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| LinkError::Unsupported("PulseAudio tools are not installed".into()))?;
        let mut buffer = [0u8; 3840];
        if let Some(out) = child.stdout.as_mut() {
            while !stop.load(Ordering::Relaxed) && out.read_exact(&mut buffer).is_ok() {
                let samples: Vec<i16> = buffer
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                if samples.iter().all(|s| *s == 0) {
                    continue;
                }
                if !heard(Sound {
                    rate: 48_000,
                    samples,
                }) {
                    end = End::Finished;
                    break;
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        Ok(end)
    }
}

#[cfg(target_os = "macos")]
#[path = "audio/macos.rs"]
mod platform;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform {
    use std::sync::atomic::AtomicBool;

    use super::{End, Sound};
    use crate::error::{LinkError, Result};

    pub fn listen(_: &AtomicBool, _: &dyn Fn(Sound) -> bool) -> Result<End> {
        Err(LinkError::Unsupported("sound".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_device_is_told_once_and_the_sound_comes_back() {
        use std::cell::{Cell, RefCell};
        let missing = || Err(LinkError::Io("no device".into()));
        let turns = RefCell::new(vec![
            Ok(End::Finished),
            missing(),
            Ok(End::Reopen),
            missing(),
            missing(),
            missing(),
        ]);
        let told = Cell::new(0);
        let stop = AtomicBool::new(false);
        keep_listening(
            &stop,
            &|| turns.borrow_mut().pop().unwrap(),
            &|_| told.set(told.get() + 1),
            Duration::ZERO,
        );
        assert!(turns.borrow().is_empty());
        assert_eq!(told.get(), 2);
        stop.store(true, Ordering::Relaxed);
        keep_listening(&stop, &|| panic!("stopped"), &|_| {}, Duration::ZERO);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "plays a sound and needs the Screen Recording permission"]
    fn this_mac_hears_what_it_plays() {
        let (tell, heard) = std::sync::mpsc::channel();
        let trouble = tell.clone();
        let listener = Listener::start(
            move |sound| tell.send(Ok(sound)).is_ok(),
            move |e| {
                let _ = trouble.send(Err(e));
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_secs(1));
        let mut player = omniget_core::core::process::std_command("afplay")
            .arg("/System/Library/Sounds/Submarine.aiff")
            .spawn()
            .unwrap();
        let sound = heard.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(sound.rate, 48_000);
        assert!(sound.samples.len().is_multiple_of(2));
        player.wait().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let frames: usize = heard
            .try_iter()
            .flatten()
            .map(|s| s.samples.len() / 2)
            .sum();
        assert!((12_000..200_000).contains(&frames), "{frames}");
        drop(listener);
        assert!(loop {
            match heard.recv_timeout(Duration::from_secs(5)) {
                Ok(_) => {}
                Err(e) => break e == std::sync::mpsc::RecvTimeoutError::Disconnected,
            }
        });
    }

    #[test]
    fn any_layout_becomes_stereo() {
        assert_eq!(
            to_stereo(&[1.0, -1.0, 0.5, 9.0, 9.0, 9.0], 6),
            [32_767, -32_767]
        );
        assert_eq!(to_stereo(&[0.5], 1), [16_383, 16_383]);
        assert_eq!(to_stereo(&[2.0, -2.0], 2), [32_767, -32_767]);
    }
}
