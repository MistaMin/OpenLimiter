#![allow(unsafe_code)] // calls into the codec library's C interface
//! AAC-LC encode and decode on Linux through `libfdk-aac`, opened at run time.
//!
//! The declarations below are ours: no `-sys` crate links the library at build
//! time, so the plugin builds and loads on a machine that does not have it. When
//! the library or any entry point is missing the codec reports itself
//! unavailable; nothing panics. Every call happens on the worker thread.

use super::{Backend, RATE};
use crate::Stereo;
use std::ffi::c_void;
use std::mem;
use std::ptr;
use std::sync::{Arc, OnceLock};

const FRAME: usize = 1024;
const CHANNELS: usize = 2;
/// AAC-LC audio object type and the stereo channel mode, from FDK_audio.h.
const AOT_AAC_LC: u32 = 2;
const MODE_2: u32 = 2;
/// Raw AAC access units; the decoder config comes from `aacEncInfo`.
const TT_MP4_RAW: i32 = 0;
const IN_AUDIO_DATA: i32 = 0;
const OUT_BITSTREAM_DATA: i32 = 3;
const OK: i32 = 0;
const DEC_NOT_ENOUGH_BITS: i32 = 0x1002;
const DEC_DECODE_ERROR_START: i32 = 0x4000;
const DEC_DECODE_ERROR_END: i32 = 0x4fff;
/// `aacEncoder_SetParam` selectors, from aacenc_lib.h.
const AACENC_AOT: i32 = 0x0100;
const AACENC_BITRATE: i32 = 0x0101;
const AACENC_SAMPLERATE: i32 = 0x0103;
const AACENC_CHANNELMODE: i32 = 0x0106;
const AACENC_TRANSMUX: i32 = 0x0300;
/// `aacDecoder_SetParam` selectors and the zero-delay concealment method.
const AAC_PCM_LIMITER_ENABLE: i32 = 0x0004;
const AAC_CONCEAL_METHOD: i32 = 0x0100;
const CONCEAL_NOISE: i32 = 1;

#[repr(C)]
struct Info {
    max_out_buf_bytes: u32,
    max_anc_bytes: u32,
    in_buf_fill_level: u32,
    input_channels: u32,
    frame_length: u32,
    /// "Codec delay in PCM samples/channel. Depends on framelength and AOT.
    /// Does not include framing delay for filling up encoder PCM input buffer."
    n_delay: u32,
    n_delay_core: u32,
    conf_buf: [u8; 64],
    conf_size: u32,
}

#[repr(C)]
struct BufDesc {
    num_bufs: i32,
    bufs: *mut *mut c_void,
    buffer_identifiers: *mut i32,
    buf_sizes: *mut i32,
    buf_el_sizes: *mut i32,
}

#[repr(C)]
struct InArgs {
    num_in_samples: i32,
    num_anc_bytes: i32,
}

#[repr(C)]
struct OutArgs {
    num_out_bytes: i32,
    num_in_samples: i32,
    num_anc_bytes: i32,
    bit_res_state: i32,
}

#[repr(C)]
struct StreamInfo {
    sample_rate: i32,
    frame_size: i32,
    num_channels: i32,
    channel_type: *mut i32,
    channel_indices: *mut u8,
    aac_sample_rate: i32,
    profile: i32,
    aot: i32,
    channel_config: i32,
    bit_rate: i32,
    aac_samples_per_frame: i32,
    aac_num_channels: i32,
    ext_aot: i32,
    ext_sampling_rate: i32,
    /// "The number of samples the output is additionally delayed by the decoder."
    output_delay: u32,
}

type Enc = *mut c_void;
type Dec = *mut c_void;

struct Fdk {
    enc_open: unsafe extern "C" fn(*mut Enc, u32, u32) -> i32,
    enc_close: unsafe extern "C" fn(*mut Enc) -> i32,
    enc_set_param: unsafe extern "C" fn(Enc, i32, u32) -> i32,
    /// Optional: older libraries may not export the parameter getter.
    /// `UINT aacEncoder_GetParam(HANDLE_AACENCODER, AACENC_PARAM)` returns the value directly.
    enc_get_param: Option<unsafe extern "C" fn(Enc, i32) -> u32>,
    enc_info: unsafe extern "C" fn(Enc, *mut Info) -> i32,
    enc_encode: unsafe extern "C" fn(
        Enc,
        *const BufDesc,
        *const BufDesc,
        *const InArgs,
        *mut OutArgs,
    ) -> i32,
    dec_open: unsafe extern "C" fn(i32, u32) -> Dec,
    dec_set_param: unsafe extern "C" fn(Dec, i32, i32) -> i32,
    dec_config_raw: unsafe extern "C" fn(Dec, *mut *mut u8, *const u32) -> i32,
    dec_fill: unsafe extern "C" fn(Dec, *mut *mut u8, *const u32, *mut u32) -> i32,
    dec_decode_frame: unsafe extern "C" fn(Dec, *mut i16, i32, u32) -> i32,
    dec_stream_info: unsafe extern "C" fn(Dec) -> *mut StreamInfo,
    dec_close: unsafe extern "C" fn(Dec),
}

// Plain code pointers resolved out of a module that stays loaded for the life of
// the process; every call site runs on the worker thread.
unsafe impl Send for Fdk {}
unsafe impl Sync for Fdk {}

/// 0 unknown, 1 getter present, 2 no getter, 3 library missing.
static READBACK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(crate) fn readback_state() -> u8 {
    READBACK.load(std::sync::atomic::Ordering::Acquire)
}

impl Fdk {
    fn get() -> Option<Arc<Self>> {
        static FDK: OnceLock<Option<Arc<Fdk>>> = OnceLock::new();
        let result = FDK.get_or_init(Self::load).clone();
        let state = match &result {
            None => 3,
            Some(api) if api.enc_get_param.is_some() => 1,
            Some(_) => 2,
        };
        READBACK.store(state, std::sync::atomic::Ordering::Release);
        result
    }

    fn load() -> Option<Arc<Self>> {
        unsafe {
            #[link(name = "dl")]
            extern "C" {
                fn dlopen(filename: *const i8, flags: i32) -> *mut c_void;
                fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
            }
            const RTLD_NOW: i32 = 2;
            // Soname 2 matches these declarations; never guess another ABI.
            let library = dlopen(c"libfdk-aac.so.2".as_ptr(), RTLD_NOW);
            if library.is_null() {
                return None;
            }
            Some(Arc::new(Self {
                enc_open: transmute(symbol(library, dlsym, b"aacEncOpen\0")?),
                enc_close: transmute(symbol(library, dlsym, b"aacEncClose\0")?),
                enc_set_param: transmute(symbol(library, dlsym, b"aacEncoder_SetParam\0")?),
                enc_get_param: symbol(library, dlsym, b"aacEncoder_GetParam\0").map(|get| transmute(get)),
                enc_info: transmute(symbol(library, dlsym, b"aacEncInfo\0")?),
                enc_encode: transmute(symbol(library, dlsym, b"aacEncEncode\0")?),
                dec_open: transmute(symbol(library, dlsym, b"aacDecoder_Open\0")?),
                dec_set_param: transmute(symbol(library, dlsym, b"aacDecoder_SetParam\0")?),
                dec_config_raw: transmute(symbol(library, dlsym, b"aacDecoder_ConfigRaw\0")?),
                dec_fill: transmute(symbol(library, dlsym, b"aacDecoder_Fill\0")?),
                dec_decode_frame: transmute(symbol(library, dlsym, b"aacDecoder_DecodeFrame\0")?),
                dec_stream_info: transmute(symbol(library, dlsym, b"aacDecoder_GetStreamInfo\0")?),
                dec_close: transmute(symbol(library, dlsym, b"aacDecoder_Close\0")?),
            }))
        }
    }
}

unsafe fn symbol(
    library: *mut c_void,
    dlsym: unsafe extern "C" fn(*mut c_void, *const u8) -> *mut c_void,
    name: &[u8],
) -> Option<*const c_void> {
    let address = dlsym(library, name.as_ptr());
    (!address.is_null()).then_some(address.cast_const().cast())
}

unsafe fn transmute<T>(address: *const c_void) -> T {
    mem::transmute_copy(&address)
}

pub(super) struct Aac {
    api: Arc<Fdk>,
    encoder: Enc,
    decoder: Dec,
    pending: Vec<Stereo>,
    delay: usize,
}

impl Aac {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        let api = Fdk::get()?;
        let mut encoder: Enc = ptr::null_mut();
        // Zero modules means every module the library was built with; two is the
        // channel count ceiling we ask for.
        let status = unsafe { (api.enc_open)(&mut encoder, 0, CHANNELS as u32) };
        if status != OK || encoder.is_null() {
            return None;
        }
        let mut this = Self {
            api,
            encoder,
            decoder: ptr::null_mut(),
            pending: Vec::new(),
            delay: 0,
        };
        if !this.configure(bitrate) {
            return None;
        }
        Some(this)
    }

    fn configure(&mut self, bitrate: u32) -> bool {
        let api = &self.api;
        let set = |param, value| unsafe { (api.enc_set_param)(self.encoder, param, value) == OK };
        if !(set(AACENC_AOT, AOT_AAC_LC)
            && set(AACENC_BITRATE, bitrate.saturating_mul(1000))
            && set(AACENC_SAMPLERATE, RATE)
            && set(AACENC_CHANNELMODE, MODE_2)
            && set(AACENC_TRANSMUX, TT_MP4_RAW as u32))
        {
            return false;
        }
        // Apply the parameters before asking for frame size, delay, or decoder configuration.
        if unsafe {
            (api.enc_encode)(
                self.encoder,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null_mut(),
            )
        } != OK
        {
            return false;
        }
        let mut info: Info = unsafe { mem::zeroed() };
        if unsafe { (api.enc_info)(self.encoder, &mut info) } != OK {
            return false;
        }
        // Read the negotiated rate back when the library offers the getter; an older library
        // without it is accepted as having set the requested rate.
        if let Some(get) = api.enc_get_param {
            let chosen = unsafe { get(self.encoder, AACENC_BITRATE) };
            if chosen != bitrate.saturating_mul(1000) {
                return false;
            }
        }
        if info.frame_length as usize != FRAME
            || info.input_channels as usize != CHANNELS
            || info.max_out_buf_bytes == 0
            || info.max_out_buf_bytes as usize > 4 * FRAME
            || info.n_delay == 0
            || info.n_delay as usize > 4 * FRAME
            || info.conf_size == 0
            || info.conf_size as usize > info.conf_buf.len()
        {
            return false;
        }
        // The decoder is opened on the raw access units the encoder emits and is
        // handed the decoder configuration the encoder reports.
        self.decoder = unsafe { (api.dec_open)(TT_MP4_RAW, 1) };
        if self.decoder.is_null() {
            return false;
        }
        let length = info.conf_size;
        let mut conf = info.conf_buf.as_mut_ptr();
        if unsafe { (api.dec_config_raw)(self.decoder, &mut conf, &length) } != OK {
            return false;
        }
        // Noise substitution adds no delay; the limiter must not hide decoded true peaks.
        let set_decoder =
            |param, value| unsafe { (api.dec_set_param)(self.decoder, param, value) == OK };
        if !set_decoder(AAC_CONCEAL_METHOD, CONCEAL_NOISE)
            || !set_decoder(AAC_PCM_LIMITER_ENABLE, 0)
        {
            return false;
        }
        self.delay = info.n_delay as usize;
        true
    }

    /// Feed one encoder frame and return the access units it produced, if any.
    fn encode(&mut self, frames: &[Stereo]) -> Option<Vec<Vec<u8>>> {
        let mut pcm = Vec::with_capacity(frames.len() * CHANNELS);
        for frame in frames {
            for sample in frame {
                pcm.push(pcm_sample(*sample));
            }
        }
        let mut out = vec![0_u8; 4 * FRAME];
        let mut in_buffer = pcm.as_mut_ptr().cast::<c_void>();
        let mut in_id = IN_AUDIO_DATA;
        let mut in_size = (pcm.len() * size_of::<i16>()) as i32;
        let mut in_element = size_of::<i16>() as i32;
        let mut out_buffer = out.as_mut_ptr().cast::<c_void>();
        let mut out_id = OUT_BITSTREAM_DATA;
        let mut out_size = out.len() as i32;
        let mut out_element = size_of::<u8>() as i32;
        let in_desc = BufDesc {
            num_bufs: 1,
            bufs: &mut in_buffer,
            buffer_identifiers: &mut in_id,
            buf_sizes: &mut in_size,
            buf_el_sizes: &mut in_element,
        };
        let out_desc = BufDesc {
            num_bufs: 1,
            bufs: &mut out_buffer,
            buffer_identifiers: &mut out_id,
            buf_sizes: &mut out_size,
            buf_el_sizes: &mut out_element,
        };
        let in_args = InArgs {
            num_in_samples: pcm.len() as i32,
            num_anc_bytes: 0,
        };
        let mut out_args: OutArgs = unsafe { mem::zeroed() };
        let status = unsafe {
            (self.api.enc_encode)(self.encoder, &in_desc, &out_desc, &in_args, &mut out_args)
        };
        if status != OK {
            return None;
        }
        if out_args.num_in_samples != pcm.len() as i32 {
            // A partial consume would desynchronise the frame framing.
            return None;
        }
        let out_bytes = usize::try_from(out_args.num_out_bytes).ok()?;
        if out_bytes > out.len() {
            return None;
        }
        let mut produced = Vec::new();
        if out_bytes > 0 {
            produced.push(out[..out_bytes].to_vec());
        }
        Some(produced)
    }

    /// Decode one access unit into decoded stereo frames.
    fn decode(&mut self, au: &[u8]) -> Option<Vec<Stereo>> {
        let mut input = au.to_vec();
        let mut offset = 0_usize;
        let mut decoded = Vec::with_capacity(FRAME);
        while offset < input.len() {
            let mut pointer = input.get_mut(offset..)?.as_mut_ptr();
            let buffer_size = u32::try_from(input.len() - offset).ok()?;
            let mut valid = buffer_size;
            let fill = unsafe {
                (self.api.dec_fill)(self.decoder, &mut pointer, &buffer_size, &mut valid)
            };
            let consumed = buffer_size.checked_sub(valid)?;
            offset = offset.checked_add(consumed as usize)?;
            if fill == DEC_NOT_ENOUGH_BITS {
                if consumed == 0 || offset == input.len() {
                    return None;
                }
                continue;
            }
            if fill != OK {
                return None;
            }
            let mut pcm = vec![0_i16; FRAME * CHANNELS];
            let status = unsafe {
                (self.api.dec_decode_frame)(self.decoder, pcm.as_mut_ptr(), pcm.len() as i32, 0)
            };
            if status == DEC_NOT_ENOUGH_BITS {
                if consumed == 0 || offset == input.len() {
                    return None;
                }
                continue;
            }
            if status != OK && !(DEC_DECODE_ERROR_START..=DEC_DECODE_ERROR_END).contains(&status) {
                return None;
            }
            let stream = unsafe { (self.api.dec_stream_info)(self.decoder).as_ref() }?;
            if stream.sample_rate != RATE as i32
                || stream.frame_size != FRAME as i32
                || stream.num_channels != CHANNELS as i32
            {
                return None;
            }
            let (frames, _) = pcm.as_chunks::<CHANNELS>();
            for frame in frames {
                decoded.push([f32::from(frame[0]) / 32768.0, f32::from(frame[1]) / 32768.0]);
            }
        }
        Some(decoded)
    }
}

impl Backend for Aac {
    fn delay(&self) -> usize {
        self.delay
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        self.pending.extend_from_slice(input);
        while self.pending.len() >= FRAME {
            let block: Vec<Stereo> = self.pending.drain(..FRAME).collect();
            for au in self.encode(&block)? {
                decoded.extend(self.decode(&au)?);
            }
        }
        Some(())
    }
}

impl Drop for Aac {
    fn drop(&mut self) {
        // Both handles are owned here and every call is on the worker thread.
        unsafe {
            if !self.decoder.is_null() {
                (self.api.dec_close)(self.decoder);
            }
            if !self.encoder.is_null() {
                (self.api.enc_close)(&mut self.encoder);
            }
        }
    }
}

/// FDK takes 16-bit PCM, so overs are clipped here.
fn pcm_sample(sample: f32) -> i16 {
    (crate::finite(sample).clamp(-1.0, 1.0) * 32767.0).round() as i16
}
