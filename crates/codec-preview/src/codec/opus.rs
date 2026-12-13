#![allow(unsafe_code)] // calls into the codec library's C interface
use super::{Backend, RATE};
use crate::Stereo;
use libopus_sys as ffi;
use std::ptr::NonNull;

const FRAME: usize = 960;

pub(super) struct Opus {
    encoder: NonNull<ffi::OpusEncoder>,
    decoder: NonNull<ffi::OpusDecoder>,
    pcm: [Stereo; FRAME],
    used: usize,
    delay: usize,
}

impl Opus {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        let mut error = 0;
        // The native handles and buffers are confined to the codec worker.
        let encoder = NonNull::new(unsafe {
            ffi::opus_encoder_create(
                RATE as i32,
                2,
                ffi::OPUS_APPLICATION_AUDIO as i32,
                &mut error,
            )
        })?;
        let decoder = NonNull::new(unsafe { ffi::opus_decoder_create(RATE as i32, 2, &mut error) });
        let Some(decoder) = decoder else {
            unsafe { ffi::opus_encoder_destroy(encoder.as_ptr()) };
            return None;
        };
        let mut codec = Self {
            encoder,
            decoder,
            pcm: [[0.0; 2]; FRAME],
            used: 0,
            delay: 0,
        };
        let mut delay = 0_i32;
        unsafe {
            if ffi::opus_encoder_ctl(
                encoder.as_ptr(),
                ffi::OPUS_SET_BITRATE_REQUEST as i32,
                (bitrate * 1000) as i32,
            ) != 0
                || ffi::opus_encoder_ctl(
                    encoder.as_ptr(),
                    ffi::OPUS_GET_LOOKAHEAD_REQUEST as i32,
                    &mut delay,
                ) != 0
            {
                return None;
            }
        }
        codec.delay = usize::try_from(delay).ok()?;
        Some(codec)
    }

    fn roundtrip(&mut self, decoded: &mut Vec<Stereo>) -> Option<()> {
        let mut packet = [0_u8; 1276];
        let mut pcm = [[0.0_f32; 2]; FRAME];
        let bytes = unsafe {
            ffi::opus_encode_float(
                self.encoder.as_ptr(),
                self.pcm.as_ptr().cast(),
                FRAME as i32,
                packet.as_mut_ptr(),
                packet.len() as i32,
            )
        };
        if bytes <= 0 {
            return None;
        }
        let frames = unsafe {
            ffi::opus_decode_float(
                self.decoder.as_ptr(),
                packet.as_ptr(),
                bytes,
                pcm.as_mut_ptr().cast(),
                FRAME as i32,
                0,
            )
        };
        decoded.extend_from_slice(pcm.get(..usize::try_from(frames).ok()?)?);
        Some(())
    }
}

impl Backend for Opus {
    fn delay(&self) -> usize {
        self.delay
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        for &frame in input {
            self.pcm[self.used] = frame;
            self.used += 1;
            if self.used == FRAME {
                self.used = 0;
                self.roundtrip(decoded)?;
            }
        }
        Some(())
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        unsafe {
            ffi::opus_encoder_destroy(self.encoder.as_ptr());
            ffi::opus_decoder_destroy(self.decoder.as_ptr());
        }
    }
}
