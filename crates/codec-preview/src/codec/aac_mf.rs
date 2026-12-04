//! Windows Media Foundation AAC-LC encode and decode, using the transforms that
//! ship with Windows.
//!
//! Nothing is linked against Media Foundation at build time: `ole32.dll` and
//! `mfplat.dll` are opened and their entry points resolved on first use, so a
//! machine without Media Foundation reports the codec as unavailable instead of
//! failing to load the plugin. COM and Media Foundation are started and shut
//! down on the worker thread only, through the thread-local `Runtime`.

use super::{Backend, RATE};
use crate::Stereo;
use std::ffi::{c_void, CStr};
use std::mem;
use std::ptr;
use std::sync::{Arc, OnceLock};

const CHANNELS: u32 = 2;
const BITS_PER_SAMPLE: u32 = 16;
/// Largest compressed frame we ever ask a transform to fill.
const OUTPUT_BYTES: u32 = 16_384;
/// Media Foundation time stamps are in 100 ns units.
const HNS_PER_SECOND: i64 = 10_000_000;

const S_OK: i32 = 0;
const S_FALSE: i32 = 1;
const MF_E_TRANSFORM_NEED_MORE_INPUT: i32 = 0xC00D6D72u32 as i32;
const MF_VERSION: u32 = 0x0002_0070;
const MFSTARTUP_FULL: u32 = 0;
const COINIT_MULTITHREADED: u32 = 0;
const CLSCTX_INPROC_SERVER: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// Build a GUID from the 128-bit form used by the Windows SDK metadata.
const fn guid(value: u128) -> Guid {
    Guid {
        data1: (value >> 96) as u32,
        data2: (value >> 80) as u16,
        data3: (value >> 64) as u16,
        data4: [
            (value >> 56) as u8,
            (value >> 48) as u8,
            (value >> 40) as u8,
            (value >> 32) as u8,
            (value >> 24) as u8,
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        ],
    }
}

// Class and interface identifiers, from wmcodecdsp.h and mfidl.h. The names
// match the SDK spellings so a reader can grep either side, which is why they
// are not upper snake case.
#[allow(non_upper_case_globals)]
mod sdk_names {
    use super::guid;
    use super::Guid;

    pub const CLSID_AACMFTEncoder: Guid = guid(0x93af0c51_2275_45d2_a35b_f2ba21caed00);
    pub const CLSID_CMSAACDecMFT: Guid = guid(0x32d186a7_218f_4c75_8876_dd77273a8999);
    pub const IID_IMFTransform: Guid = guid(0xbf94c121_5b05_4e6f_8000_ba598961414d);
    pub const MFMediaType_Audio: Guid = guid(0x73647561_0000_0010_8000_00aa00389b71);
    pub const MFAudioFormat_PCM: Guid = guid(0x00000001_0000_0010_8000_00aa00389b71);
    pub const MFAudioFormat_AAC: Guid = guid(0x00001610_0000_0010_8000_00aa00389b71);
}
use sdk_names::{
    CLSID_AACMFTEncoder, CLSID_CMSAACDecMFT, IID_IMFTransform, MFAudioFormat_AAC,
    MFAudioFormat_PCM, MFMediaType_Audio,
};

// Media type and attribute keys, from mfobjects.h and mfapi.h.
const MF_MT_MAJOR_TYPE: Guid = guid(0x48eba18e_f8c9_4687_bf11_0a74c9f96a8f);
const MF_MT_SUBTYPE: Guid = guid(0xf7e34c9a_42e8_4714_b74b_cb29d72c35e5);
const MF_MT_AUDIO_BITS_PER_SAMPLE: Guid = guid(0xf2deb57f_40fa_4764_aa33_ed4f2d1ff669);
const MF_MT_AUDIO_SAMPLES_PER_SECOND: Guid = guid(0x5faeeae7_0290_4c31_9e8a_c534f68d9dba);
const MF_MT_AUDIO_NUM_CHANNELS: Guid = guid(0x37e48bf5_645e_4c5b_89de_ada9e29b696a);
const MF_MT_AUDIO_AVG_BYTES_PER_SECOND: Guid = guid(0x1aab75c8_cfef_451c_ab95_ac034b8e1731);

// Vtable slot numbers, from the Windows SDK metadata. Every COM object's first
// three slots are IUnknown; each interface below then extends it in a fixed
// order. Each wrapper names the slot it calls.
const SLOT_RELEASE: usize = 2;
const SLOT_SET_UINT32: usize = 21;
const SLOT_SET_GUID: usize = 24;
const SLOT_SET_INPUT_TYPE: usize = 15;
const SLOT_SET_OUTPUT_TYPE: usize = 16;
const SLOT_GET_OUTPUT_CURRENT_TYPE: usize = 18;
const SLOT_PROCESS_INPUT: usize = 24;
const SLOT_PROCESS_OUTPUT: usize = 25;
const SLOT_SET_SAMPLE_TIME: usize = 36;
const SLOT_SET_SAMPLE_DURATION: usize = 38;
const SLOT_CONVERT_TO_CONTIGUOUS_BUFFER: usize = 41;
const SLOT_ADD_BUFFER: usize = 42;
const SLOT_BUFFER_LOCK: usize = 3;
const SLOT_BUFFER_UNLOCK: usize = 4;
const SLOT_BUFFER_SET_CURRENT_LENGTH: usize = 6;

type Hr = i32;

#[repr(C)]
struct OutputDataBuffer {
    stream_id: u32,
    sample: *mut c_void,
    status: u32,
    events: *mut c_void,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(name: *const i8) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
}

fn ok(status: Hr) -> Option<()> {
    matches!(status, S_OK | S_FALSE).then_some(())
}

/// Read the function pointer in `slot` of `this`'s vtable. Slot numbers are the
/// ones named above and come from the Windows SDK metadata.
unsafe fn slot(this: *mut c_void, index: usize) -> *const c_void {
    // A COM object starts with a pointer to its vtable, an array of function
    // pointers; the object therefore points at a pointer to that array.
    let vtable = this.cast::<*const *const c_void>().read();
    vtable.add(index).read()
}

unsafe fn release(this: *mut c_void) {
    if !this.is_null() {
        let call: unsafe extern "system" fn(*mut c_void) -> u32 =
            mem::transmute(slot(this, SLOT_RELEASE));
        let _ = call(this);
    }
}

/// An owned COM pointer, released on drop.
struct Com(*mut c_void);

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}

/// The Media Foundation entry points, resolved once per process. Holding this
/// does not start Media Foundation; `Runtime` does that.
struct Functions {
    co_initialize_ex: unsafe extern "system" fn(*const c_void, u32) -> Hr,
    co_uninitialize: unsafe extern "system" fn(),
    co_create_instance: unsafe extern "system" fn(
        *const Guid,
        *mut c_void,
        u32,
        *const Guid,
        *mut *mut c_void,
    ) -> Hr,
    mf_startup: unsafe extern "system" fn(u32, u32) -> Hr,
    mf_shutdown: unsafe extern "system" fn() -> Hr,
    mf_create_media_type: unsafe extern "system" fn(*mut *mut c_void) -> Hr,
    mf_create_sample: unsafe extern "system" fn(*mut *mut c_void) -> Hr,
    mf_create_memory_buffer: unsafe extern "system" fn(u32, *mut *mut c_void) -> Hr,
}

// Plain code pointers resolved out of a module that stays loaded for the life of
// the process; every call site runs on the worker thread.
unsafe impl Send for Functions {}
unsafe impl Sync for Functions {}

impl Functions {
    fn get() -> Option<Arc<Self>> {
        static FUNCTIONS: OnceLock<Option<Arc<Functions>>> = OnceLock::new();
        FUNCTIONS.get_or_init(Self::load).clone()
    }

    fn load() -> Option<Arc<Self>> {
        unsafe {
            let ole32 = LoadLibraryA(c"ole32.dll".as_ptr());
            if ole32.is_null() {
                return None;
            }
            let mfplat = LoadLibraryA(c"mfplat.dll".as_ptr());
            if mfplat.is_null() {
                return None;
            }
            let loaded = Some(Arc::new(Self {
                co_initialize_ex: transmute(symbol(ole32, c"CoInitializeEx")?),
                co_uninitialize: transmute(symbol(ole32, c"CoUninitialize")?),
                co_create_instance: transmute(symbol(ole32, c"CoCreateInstance")?),
                mf_startup: transmute(symbol(mfplat, c"MFStartup")?),
                mf_shutdown: transmute(symbol(mfplat, c"MFShutdown")?),
                mf_create_media_type: transmute(symbol(mfplat, c"MFCreateMediaType")?),
                mf_create_sample: transmute(symbol(mfplat, c"MFCreateSample")?),
                mf_create_memory_buffer: transmute(symbol(mfplat, c"MFCreateMemoryBuffer")?),
            }));
            // The modules deliberately stay loaded: unloading would invalidate
            // the entry points above while any backend still holds them.
            loaded
        }
    }

    /// Start COM and Media Foundation on this thread. The returned guard shuts
    /// them down again when the worker thread exits.
    fn start(self: &Arc<Self>) -> Option<()> {
        thread_local! {
            static RUNTIME: Option<Runtime> = Runtime::begin();
        }
        RUNTIME.with(|runtime| runtime.as_ref().map(|_| ()))
    }

    unsafe fn create_transform(&self, class: &Guid) -> Option<Com> {
        let mut out: *mut c_void = ptr::null_mut();
        ok((self.co_create_instance)(
            class,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IMFTransform,
            &mut out,
        ))?;
        (!out.is_null()).then_some(Com(out))
    }

    unsafe fn media_type(&self) -> Option<Com> {
        let mut out: *mut c_void = ptr::null_mut();
        ok((self.mf_create_media_type)(&mut out))?;
        (!out.is_null()).then_some(Com(out))
    }
}

struct Runtime {
    functions: Arc<Functions>,
}

impl Runtime {
    fn begin() -> Option<Self> {
        let functions = Functions::get()?;
        ok(unsafe { (functions.co_initialize_ex)(ptr::null(), COINIT_MULTITHREADED) })?;
        if !ok(unsafe { (functions.mf_startup)(MF_VERSION, MFSTARTUP_FULL) }).is_some() {
            unsafe { (functions.co_uninitialize)() };
            return None;
        }
        Some(Self { functions })
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Runs on the thread that called `begin`, which is the worker thread.
        unsafe {
            (self.functions.mf_shutdown)();
            (self.functions.co_uninitialize)();
        }
    }
}

unsafe fn transmute<T>(address: *const c_void) -> T {
    mem::transmute_copy(&address)
}

unsafe fn symbol(module: *mut c_void, name: &CStr) -> Option<*const c_void> {
    let address = GetProcAddress(module, name.as_ptr());
    (!address.is_null()).then_some(address.cast_const().cast())
}

/// Typed wrappers over the handful of COM methods we call. Each names its slot.
unsafe fn set_uint32(this: *mut c_void, key: &Guid, value: u32) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, *const Guid, u32) -> Hr =
        transmute(slot(this, SLOT_SET_UINT32));
    ok(call(this, key, value))
}

unsafe fn set_guid(this: *mut c_void, key: &Guid, value: &Guid) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, *const Guid, *const Guid) -> Hr =
        transmute(slot(this, SLOT_SET_GUID));
    ok(call(this, key, value))
}

unsafe fn set_input_type(this: *mut c_void, ty: *mut c_void) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> Hr =
        transmute(slot(this, SLOT_SET_INPUT_TYPE));
    ok(call(this, 0, ty, 0))
}

unsafe fn set_output_type(this: *mut c_void, ty: *mut c_void) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> Hr =
        transmute(slot(this, SLOT_SET_OUTPUT_TYPE));
    ok(call(this, 0, ty, 0))
}

unsafe fn get_output_current_type(this: *mut c_void) -> Option<Com> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> Hr =
        transmute(slot(this, SLOT_GET_OUTPUT_CURRENT_TYPE));
    let mut out: *mut c_void = ptr::null_mut();
    ok(call(this, 0, &mut out))?;
    (!out.is_null()).then_some(Com(out))
}

unsafe fn process_input(this: *mut c_void, sample: *mut c_void) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> Hr =
        transmute(slot(this, SLOT_PROCESS_INPUT));
    ok(call(this, 0, sample, 0))
}

unsafe fn set_sample_time(this: *mut c_void, time: i64) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, i64) -> Hr =
        transmute(slot(this, SLOT_SET_SAMPLE_TIME));
    ok(call(this, time))
}

unsafe fn set_sample_duration(this: *mut c_void, duration: i64) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, i64) -> Hr =
        transmute(slot(this, SLOT_SET_SAMPLE_DURATION));
    ok(call(this, duration))
}

unsafe fn add_buffer(this: *mut c_void, buffer: *mut c_void) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hr =
        transmute(slot(this, SLOT_ADD_BUFFER));
    ok(call(this, buffer))
}

unsafe fn buffer_lock(this: *mut c_void) -> Option<(*mut u8, u32)> {
    let call: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32, *mut u32) -> Hr =
        transmute(slot(this, SLOT_BUFFER_LOCK));
    let mut data: *mut u8 = ptr::null_mut();
    let mut maximum = 0_u32;
    let mut current = 0_u32;
    ok(call(this, &mut data, &mut maximum, &mut current))?;
    (!data.is_null()).then_some((data, current))
}

unsafe fn buffer_unlock(this: *mut c_void) {
    let call: unsafe extern "system" fn(*mut c_void) -> Hr =
        transmute(slot(this, SLOT_BUFFER_UNLOCK));
    let _ = call(this);
}

unsafe fn buffer_set_length(this: *mut c_void, length: u32) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, u32) -> Hr =
        transmute(slot(this, SLOT_BUFFER_SET_CURRENT_LENGTH));
    ok(call(this, length))
}

/// Pull every output sample the transform will give right now. Each element is
/// one output sample's payload. An empty vector means it wants more input.
unsafe fn drain(functions: &Functions, this: *mut c_void) -> Option<Vec<Vec<u8>>> {
    let call: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *mut OutputDataBuffer,
        *mut u32,
    ) -> Hr = transmute(slot(this, SLOT_PROCESS_OUTPUT));
    let mut collected = Vec::new();
    loop {
        let mut raw_buffer: *mut c_void = ptr::null_mut();
        ok((functions.mf_create_memory_buffer)(
            OUTPUT_BYTES,
            &mut raw_buffer,
        ))?;
        let buffer = Com(raw_buffer);
        let mut raw_sample: *mut c_void = ptr::null_mut();
        ok((functions.mf_create_sample)(&mut raw_sample))?;
        let sample = Com(raw_sample);
        add_buffer(sample.0, buffer.0)?;

        let mut descriptor = OutputDataBuffer {
            stream_id: 0,
            sample: sample.0,
            status: 0,
            events: ptr::null_mut(),
        };
        let mut status = 0_u32;
        let result = call(this, 0, 1, &mut descriptor, &mut status);
        if descriptor.sample.is_null() {
            if result == MF_E_TRANSFORM_NEED_MORE_INPUT {
                return Some(collected);
            }
            return ok(result).map(|_| collected);
        }
        // A transform that allocates its own output replaces our pointer; take
        // whichever sample it ended up with and let the Com wrappers release the
        // other reference.
        let produced = if descriptor.sample == sample.0 {
            sample.0
        } else {
            descriptor.sample
        };
        if produced != sample.0 {
            let owned = Com(produced);
            if let Some(bytes) = contiguous_buffer(owned.0) {
                collected.push(bytes);
            }
        } else if let Some(bytes) = contiguous_buffer(sample.0) {
            collected.push(bytes);
        }
        if result == MF_E_TRANSFORM_NEED_MORE_INPUT {
            return Some(collected);
        }
        ok(result)?;
    }
}

unsafe fn contiguous_buffer(sample: *mut c_void) -> Option<Vec<u8>> {
    let call: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hr =
        transmute(slot(sample, SLOT_CONVERT_TO_CONTIGUOUS_BUFFER));
    let mut raw: *mut c_void = ptr::null_mut();
    ok(call(sample, &mut raw))?;
    if raw.is_null() {
        return None;
    }
    let buffer = Com(raw);
    let bytes = buffer_lock(buffer.0)
        .map(|(data, length)| std::slice::from_raw_parts(data, length as usize).to_vec());
    buffer_unlock(buffer.0);
    bytes
}

pub(super) struct Aac {
    functions: Arc<Functions>,
    encoder: Com,
    decoder: Com,
    clock: i64,
    delay: usize,
}

impl Aac {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        // The transform publishes no priming delay, so it is measured on a
        // throwaway pair and the real pair is built afterwards.
        let delay = {
            let mut probe = Self::build(bitrate)?;
            measure_delay(&mut probe)?
        };
        let mut this = Self::build(bitrate)?;
        this.delay = delay;
        Some(this)
    }

    fn build(bitrate: u32) -> Option<Self> {
        let functions = Functions::get()?;
        functions.start()?;
        let encoder = unsafe { functions.create_transform(&CLSID_AACMFTEncoder)? };
        let decoder = unsafe { functions.create_transform(&CLSID_CMSAACDecMFT)? };
        let pcm_in = pcm_type(&functions)?;
        let aac_out = aac_type(&functions, bitrate)?;
        unsafe {
            set_input_type(encoder.0, pcm_in.0)?;
            set_output_type(encoder.0, aac_out.0)?;
        }
        // The encoder's output type carries the decoder configuration a raw AAC
        // stream needs, so it becomes the decoder's input type unchanged.
        let configured = unsafe { get_output_current_type(encoder.0)? };
        let pcm_out = pcm_type(&functions)?;
        unsafe {
            set_input_type(decoder.0, configured.0)?;
            set_output_type(decoder.0, pcm_out.0)?;
        }
        Some(Self {
            functions,
            encoder,
            decoder,
            clock: 0,
            delay: 0,
        })
    }

    fn encode(&mut self, input: &[Stereo]) -> Option<Vec<Vec<u8>>> {
        let bytes = pcm_bytes(input);
        let sample = self.sample(bytes.as_slice(), input.len())?;
        unsafe {
            process_input(self.encoder.0, sample.0)?;
            drain(&self.functions, self.encoder.0)
        }
    }

    fn decode(&mut self, au: &[u8], frames: usize) -> Option<Vec<Stereo>> {
        let sample = self.sample(au, frames)?;
        unsafe {
            process_input(self.decoder.0, sample.0)?;
            let mut decoded = Vec::new();
            for block in drain(&self.functions, self.decoder.0)? {
                decoded.extend(pcm_frames(&block)?);
            }
            Some(decoded)
        }
    }

    /// Wrap `bytes` in a sample carrying a time and a duration. The encoder
    /// rejects a sample without either, and a zero duration makes its output
    /// call divide by zero, so the duration is never allowed to reach zero.
    fn sample(&mut self, bytes: &[u8], frames: usize) -> Option<Com> {
        let functions = &self.functions;
        let mut raw_sample: *mut c_void = ptr::null_mut();
        ok(unsafe { (functions.mf_create_sample)(&mut raw_sample) })?;
        let sample = Com(raw_sample);
        let mut raw_buffer: *mut c_void = ptr::null_mut();
        ok(unsafe { (functions.mf_create_memory_buffer)(bytes.len() as u32, &mut raw_buffer) })?;
        let buffer = Com(raw_buffer);
        unsafe {
            let (data, _) = buffer_lock(buffer.0)?;
            ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            buffer_unlock(buffer.0);
            buffer_set_length(buffer.0, bytes.len() as u32)?;
            add_buffer(sample.0, buffer.0)?;
            let duration = HNS_PER_SECOND * frames as i64 / i64::from(RATE);
            set_sample_time(sample.0, HNS_PER_SECOND * self.clock / i64::from(RATE))?;
            set_sample_duration(sample.0, duration.max(1))?;
        }
        self.clock += frames as i64;
        Some(sample)
    }
}

impl Backend for Aac {
    fn delay(&self) -> usize {
        self.delay
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        if input.is_empty() {
            return Some(());
        }
        let frames = input.len();
        for au in self.encode(input)? {
            decoded.extend(self.decode(&au, frames)?);
        }
        Some(())
    }
}

fn pcm_type(functions: &Functions) -> Option<Com> {
    let ty = unsafe { functions.media_type()? };
    unsafe {
        set_guid(ty.0, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(ty.0, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BITS_PER_SAMPLE, BITS_PER_SAMPLE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
    }
    Some(ty)
}

fn aac_type(functions: &Functions, bitrate: u32) -> Option<Com> {
    let ty = unsafe { functions.media_type()? };
    let bytes_per_second = bitrate.checked_mul(1000)? / 8;
    unsafe {
        set_guid(ty.0, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(ty.0, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BITS_PER_SAMPLE, BITS_PER_SAMPLE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
    }
    Some(ty)
}

/// The transform takes 16-bit interleaved stereo PCM.
const PCM_FRAME_BYTES: usize = size_of::<Stereo>();

fn pcm_bytes(frames: &[Stereo]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size_of_val(frames));
    for frame in frames {
        for sample in frame {
            bytes.extend_from_slice(&pcm_sample(*sample).to_le_bytes());
        }
    }
    bytes
}

/// The transform takes 16-bit PCM, so overs are clipped here.
fn pcm_sample(sample: f32) -> i16 {
    (crate::finite(sample).clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn pcm_frames(bytes: &[u8]) -> Option<Vec<Stereo>> {
    if !bytes.len().is_multiple_of(PCM_FRAME_BYTES) {
        return None;
    }
    let (frames, _) = bytes.as_chunks::<PCM_FRAME_BYTES>();
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames {
        let left = i16::from_le_bytes([frame[0], frame[1]]);
        let right = i16::from_le_bytes([frame[2], frame[3]]);
        out.push([f32::from(left) / 32768.0, f32::from(right) / 32768.0]);
    }
    Some(out)
}

/// Find the leading-frame delay of an encoder/decoder pair by pushing an
/// impulse through it and reading the index at which it comes back.
fn measure_delay(aac: &mut Aac) -> Option<usize> {
    const PROBE_FRAMES: usize = 12 * 1024;
    let mut input = vec![[0.0_f32; 2]; PROBE_FRAMES];
    input[0] = [1.0, 1.0];
    let mut decoded = Vec::new();
    let mut at = 0;
    while at < PROBE_FRAMES {
        let take = 128.min(PROBE_FRAMES - at);
        aac.feed(&input[at..at + take], &mut decoded)?;
        at += take;
    }
    let mut best = 0_usize;
    let mut loudest = 0.0_f32;
    for (index, frame) in decoded.iter().enumerate() {
        let level = frame[0].abs().max(frame[1].abs());
        if level > loudest {
            loudest = level;
            best = index;
        }
    }
    (loudest > 0.05).then_some(best)
}
