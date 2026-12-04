//! Worker-owned native codec streams. Each feeds successive 48 kHz stereo frames.

#[cfg(target_os = "macos")]
mod aac;
#[cfg(target_os = "linux")]
mod aac_fdk;
#[cfg(target_os = "windows")]
mod aac_mf;
mod mp3;
mod opus;
mod vorbis;

use crate::{resample::Resampler, Stereo};

const RATE: u32 = 48_000;

pub(super) trait Backend {
    /// Number of leading decoded frames to discard so frame zero matches input frame zero.
    fn delay(&self) -> usize;
    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()>;
}

/// AAC is whatever the system or the user provides: AudioToolbox on macOS,
/// Media Foundation on Windows, and a user-installed `libfdk-aac` on Linux. No
/// AAC code is compiled in and no AAC library is shipped.
pub(super) fn supported(codec: usize) -> bool {
    if codec == 3 {
        return cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        ));
    }
    codec <= 2
}

pub(super) fn available(codec: usize) -> bool {
    if codec == 3 {
        static SYSTEM_AAC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        return *SYSTEM_AAC.get_or_init(|| open(3, 128).is_some());
    }
    supported(codec)
}

pub(super) fn open(codec: usize, bitrate: u32) -> Option<Box<dyn Backend>> {
    match codec {
        0 => Some(Box::new(opus::Opus::new(bitrate)?)),
        1 => Some(Box::new(vorbis::Vorbis::new(bitrate)?)),
        2 => Some(Box::new(mp3::Mp3::new(bitrate)?)),
        #[cfg(target_os = "macos")]
        3 => Some(Box::new(aac::Aac::new(bitrate)?)),
        #[cfg(target_os = "windows")]
        3 => Some(Box::new(aac_mf::Aac::new(bitrate)?)),
        #[cfg(target_os = "linux")]
        3 => Some(Box::new(aac_fdk::Aac::new(bitrate)?)),
        _ => None,
    }
}

pub(super) struct Pipeline {
    backend: Box<dyn Backend>,
    input: Resampler,
    output: Resampler,
    native_in: Vec<Stereo>,
    native_out: Vec<Stereo>,
    skip: usize,
}

impl Pipeline {
    pub(super) fn new(backend: Box<dyn Backend>, host_rate: f64) -> Self {
        let skip = backend.delay();
        Self {
            backend,
            input: Resampler::new(host_rate, f64::from(RATE)),
            output: Resampler::new(f64::from(RATE), host_rate),
            native_in: Vec::new(),
            native_out: Vec::new(),
            skip,
        }
    }

    pub(super) fn feed(&mut self, input: &[Stereo], output: &mut Vec<Stereo>) -> Option<()> {
        self.native_in.clear();
        self.native_out.clear();
        self.input.feed(input, &mut self.native_in);
        // Leave headroom for overs while keeping hostile float input inside native codec ranges.
        for frame in &mut self.native_in {
            *frame = frame.map(|sample| crate::finite(sample).clamp(-8.0, 8.0));
        }
        self.backend.feed(&self.native_in, &mut self.native_out)?;
        let skip = self.skip.min(self.native_out.len());
        self.skip -= skip;
        self.output.feed(&self.native_out[skip..], output);
        Some(())
    }
}
