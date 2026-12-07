//! Playing a sound file (plan.md 6.9), on a background thread.
//!
//! Media Foundation decodes the file (MP3, WAV and whatever else Windows
//! can read) to PCM, and WASAPI plays it on the default **communications**
//! device: Windows treats that as a call and turns other audio down while it
//! plays, as the original did. If that device cannot be used, the default
//! device is tried instead.
//!
//! Behaviour from: original SoundEffects.DuckingMp3Player (NAudio WasapiOut
//! on the communications endpoint).

use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, ERole, IAudioClient, IAudioRenderClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCommunications, eConsole, eRender,
};
use windows::Win32::Media::MediaFoundation::{
    IMFSourceReader, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION,
    MFAudioFormat_PCM, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFCreateWaveFormatExFromMFMediaType, MFMediaType_Audio, MFSTARTUP_LITE, MFShutdown, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::core::HSTRING;

/// WASAPI's buffer: long enough not to stutter, short enough to stop
/// promptly.
const BUFFER: Duration = Duration::from_millis(300);
/// How often the buffer is topped up.
const POLL: Duration = Duration::from_millis(40);
/// Sounds are alerts: anything longer is cut off.
const LONGEST: Duration = Duration::from_secs(60);

/// Plays `path` without waiting for it. Problems are logged.
pub fn play(path: impl Into<PathBuf>) {
    let path = path.into();
    let spawned = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            tracing::info!("playing {}", path.display());
            if let Err(error) = play_now(&path) {
                tracing::warn!("could not play {}: {error}", path.display());
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("could not start playing a sound: {error}");
    }
}

fn play_now(path: &Path) -> windows::core::Result<()> {
    if !path.is_file() {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_INVALIDARG,
            "the file does not exist",
        ));
    }
    // SAFETY: per-thread COM and Media Foundation start-up, undone below on
    // the same thread.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = MFStartup(MF_VERSION, MFSTARTUP_LITE).and_then(|()| {
            let result = match play_on(path, eCommunications) {
                Ok(()) => Ok(()),
                Err(error) => {
                    tracing::info!(
                        "the communications device did not work ({error}); using the default device"
                    );
                    play_on(path, eConsole)
                }
            };
            let _ = MFShutdown();
            result
        });
        CoUninitialize();
        result
    }
}

/// Decodes `path` and plays it to the end on the default device for `role`.
fn play_on(path: &Path, role: ERole) -> windows::core::Result<()> {
    const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
    // SAFETY: COM calls on interfaces created here, on this thread. Raw
    // pointers come from these APIs, are used within their documented
    // lifetimes (the wave format until it is freed, sample buffers while
    // locked, the render buffer between GetBuffer and ReleaseBuffer), and
    // copies never exceed the sizes the APIs report.
    unsafe {
        let reader: IMFSourceReader =
            MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(AUDIO, true)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        reader.SetCurrentMediaType(AUDIO, None, &wanted)?;
        let actual = reader.GetCurrentMediaType(AUDIO)?;

        let mut format: *mut WAVEFORMATEX = std::ptr::null_mut();
        MFCreateWaveFormatExFromMFMediaType(&actual, &mut format, None, 0)?;

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, role)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // Shared mode converts our PCM to the device's format.
        let initialised = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            (BUFFER.as_nanos() / 100) as i64,
            0,
            format,
            None,
        );
        let frame_bytes = usize::from((*format).nBlockAlign).max(1);
        let rate = (*format).nSamplesPerSec;
        CoTaskMemFree(Some(format as *const _));
        initialised?;

        let buffer_frames = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        let longest_frames = u64::from(rate) * LONGEST.as_secs();

        let mut pending: Vec<u8> = Vec::new();
        let mut ended = false;
        let mut started = false;
        let mut played_frames: u64 = 0;
        loop {
            // Decode until there is a buffer's worth waiting, or the end.
            while !ended && pending.len() < buffer_frames as usize * frame_bytes {
                let mut flags = 0u32;
                let mut sample = None;
                reader.ReadSample(AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    ended = true;
                }
                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer()?;
                    let mut data = std::ptr::null_mut();
                    let mut length = 0u32;
                    buffer.Lock(&mut data, None, Some(&mut length))?;
                    pending.extend_from_slice(std::slice::from_raw_parts(data, length as usize));
                    buffer.Unlock()?;
                }
            }

            let free = buffer_frames - client.GetCurrentPadding()?;
            let frames = (free as usize).min(pending.len() / frame_bytes);
            if frames > 0 {
                let target = render.GetBuffer(frames as u32)?;
                std::ptr::copy_nonoverlapping(pending.as_ptr(), target, frames * frame_bytes);
                render.ReleaseBuffer(frames as u32, 0)?;
                pending.drain(..frames * frame_bytes);
                played_frames += frames as u64;
            }
            if !started {
                client.Start()?;
                started = true;
            }
            let out_of_sound = ended && pending.len() < frame_bytes;
            if out_of_sound || played_frames >= longest_frames {
                // Let what is queued finish.
                while client.GetCurrentPadding()? > 0 {
                    std::thread::sleep(POLL);
                }
                break;
            }
            std::thread::sleep(POLL);
        }
        client.Stop()?;
        Ok(())
    }
}
