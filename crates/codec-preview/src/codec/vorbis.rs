#![allow(unsafe_code)] // calls into the codec library's C interface
use super::{Backend, RATE};
use crate::Stereo;
use aotuv_lancer_vorbis_sys as ffi;
use ogg_next_sys::ogg_packet;
use std::cell::UnsafeCell;
use std::ffi::c_long;
use std::{mem, ptr};

struct State {
    info: ffi::vorbis_info,
    comment: ffi::vorbis_comment,
    dsp: ffi::vorbis_dsp_state,
    block: ffi::vorbis_block,
}

struct Stream {
    state: Box<UnsafeCell<State>>,
    dsp_initialized: bool,
    block_initialized: bool,
}

impl Stream {
    fn new() -> Self {
        // These C structs contain only scalars and pointers. Their addresses must remain stable.
        let state = UnsafeCell::new(unsafe { mem::zeroed::<State>() });
        let stream = Self {
            state: Box::new(state),
            dsp_initialized: false,
            block_initialized: false,
        };
        let state = stream.state.get();
        unsafe {
            ffi::vorbis_info_init(&raw mut (*state).info);
            ffi::vorbis_comment_init(&raw mut (*state).comment);
        }
        stream
    }

    fn start(&mut self, analysis: bool) -> Option<()> {
        let state = self.state.get();
        unsafe {
            let dsp = &raw mut (*state).dsp;
            let info = &raw mut (*state).info;
            let status = if analysis {
                ffi::vorbis_analysis_init(dsp, info)
            } else {
                ffi::vorbis_synthesis_init(dsp, info)
            };
            success(status)?;
            self.dsp_initialized = true;
            success(ffi::vorbis_block_init(dsp, &raw mut (*state).block))?;
            self.block_initialized = true;
        }
        Some(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let state = self.state.get();
        unsafe {
            if self.block_initialized {
                ffi::vorbis_block_clear(&raw mut (*state).block);
            }
            if self.dsp_initialized {
                ffi::vorbis_dsp_clear(&raw mut (*state).dsp);
            }
            ffi::vorbis_comment_clear(&raw mut (*state).comment);
            ffi::vorbis_info_clear(&raw mut (*state).info);
        }
    }
}

pub(super) struct Vorbis {
    encoder: Stream,
    decoder: Stream,
}

impl Vorbis {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        // The managed encoder accepts low nominal rates but then stops returning packets
        // (48 kb/s was observed to hang). Refuse what the library cannot encode here.
        if bitrate < 64 {
            return None;
        }
        let mut codec = Self {
            encoder: Stream::new(),
            decoder: Stream::new(),
        };
        let enc = codec.encoder.state.get();
        let dec = codec.decoder.state.get();
        unsafe {
            success(ffi::vorbis_encode_init(
                &raw mut (*enc).info,
                2,
                c_long::from(RATE as i32),
                -1,
                c_long::from(bitrate as i32 * 1000),
                -1,
            ))?;
            codec.encoder.start(true)?;
            let mut ids = mem::zeroed();
            let mut comment = mem::zeroed();
            let mut setup = mem::zeroed();
            success(ffi::vorbis_analysis_headerout(
                &raw mut (*enc).dsp,
                &raw mut (*enc).comment,
                &mut ids,
                &mut comment,
                &mut setup,
            ))?;
            for mut header in [ids, comment, setup] {
                success(ffi::vorbis_synthesis_headerin(
                    &raw mut (*dec).info,
                    &raw mut (*dec).comment,
                    &mut header,
                ))?;
            }
            codec.decoder.start(false)?;
        }
        Some(codec)
    }

    fn decode(&mut self, packet: &mut ogg_packet, decoded: &mut Vec<Stereo>) -> Option<()> {
        let dec = self.decoder.state.get();
        unsafe {
            let dsp = &raw mut (*dec).dsp;
            let block = &raw mut (*dec).block;
            success(ffi::vorbis_synthesis(block, packet))?;
            success(ffi::vorbis_synthesis_blockin(dsp, block))?;
            let mut channels = ptr::null_mut();
            let frames = ffi::vorbis_synthesis_pcmout(dsp, &mut channels);
            match frames {
                ..0 => return None,
                0 => return Some(()),
                _ => {}
            }
            let left = *channels;
            let right = *channels.add(1);
            for i in 0..frames as usize {
                decoded.push([*left.add(i), *right.add(i)]);
            }
            success(ffi::vorbis_synthesis_read(dsp, frames))
        }
    }
}

impl Backend for Vorbis {
    fn delay(&self) -> usize {
        // The synthesis stream emits no PCM for the first overlap packet.
        0
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        if input.is_empty() {
            return Some(());
        }
        let enc = self.encoder.state.get();
        unsafe {
            let dsp = &raw mut (*enc).dsp;
            let block = &raw mut (*enc).block;
            let frames = i32::try_from(input.len()).ok()?;
            let channels = ffi::vorbis_analysis_buffer(dsp, frames);
            if channels.is_null() {
                return None;
            }
            let left = *channels;
            let right = *channels.add(1);
            for (i, frame) in input.iter().enumerate() {
                left.add(i).write(frame[0]);
                right.add(i).write(frame[1]);
            }
            success(ffi::vorbis_analysis_wrote(dsp, frames))?;
            let mut packet = mem::zeroed();
            while ffi::vorbis_analysis_blockout(dsp, block) == 1 {
                success(ffi::vorbis_analysis(block, ptr::null_mut()))?;
                success(ffi::vorbis_bitrate_addblock(block))?;
                while ffi::vorbis_bitrate_flushpacket(dsp, &mut packet) == 1 {
                    self.decode(&mut packet, decoded)?;
                }
            }
        }
        Some(())
    }
}

fn success(status: i32) -> Option<()> {
    (status == 0).then_some(())
}
