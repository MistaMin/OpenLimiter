#![allow(unsafe_code)] // calls into the codec library's C interface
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
/// `CLSID_AACMFTEncoder` accepts only 16-bit integer PCM on its input stream.
const ENCODER_PCM_BITS: u32 = 16;
/// `CLSID_CMSAACDecMFT` supports 32-bit IEEE float output, keeping > 0 dBFS overshoots unclipped.
const DECODER_FLOAT_BITS: u32 = 32;
const AAC_FRAME_SAMPLES: usize = 1024;
/// Largest compressed or decoded frame we ever ask a transform to fill when it reports no size.
const OUTPUT_BYTES: u32 = 16_384;
/// Media Foundation time stamps are in 100 ns units.
const HNS_PER_SECOND: i64 = 10_000_000;

const MF_E_NOTACCEPTING: i32 = 0xC00D36B5u32 as i32;
const MF_E_NO_MORE_TYPES: i32 = 0xC00D36B9u32 as i32;
const MF_E_TRANSFORM_STREAM_CHANGE: i32 = 0xC00D6D61u32 as i32;
const MF_E_TRANSFORM_NEED_MORE_INPUT: i32 = 0xC00D6D72u32 as i32;
const MFT_MESSAGE_NOTIFY_BEGIN_STREAMING: u32 = 0x1000_0000;
const MFT_MESSAGE_NOTIFY_START_OF_STREAM: u32 = 0x1000_0003;
const MFT_OUTPUT_STREAM_PROVIDES_SAMPLES: u32 = 0x0000_0100;
const MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE: u32 = 0x0000_0300;
const MF_16_BYTE_ALIGNMENT: u32 = 0x0000_000F;
const MF_VERSION: u32 = 0x0002_0070;
const MFSTARTUP_NOSOCKET: u32 = 1;
const COINIT_MULTITHREADED: u32 = 0;
const CLSCTX_INPROC_SERVER: u32 = 1;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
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

// Class, interface, major-type, and subtype identifiers from wmcodecdsp.h,
// mftransform.h, and mfapi.h. The names match the SDK spellings so a reader can
// grep either side, which is why they are not upper snake case.
#[allow(non_upper_case_globals)]
mod sdk_names {
    use super::guid;
    use super::Guid;

    pub const CLSID_AACMFTEncoder: Guid = guid(0x93af0c51_2275_45d2_a35b_f2ba21caed00);
    pub const CLSID_CMSAACDecMFT: Guid = guid(0x32d186a7_218f_4c75_8876_dd77273a8999);
    pub const IID_IMFTransform: Guid = guid(0xbf94c121_5b05_4e6f_8000_ba598961414d);
    pub const MFMediaType_Audio: Guid = guid(0x73647561_0000_0010_8000_00aa00389b71);
    pub const MFAudioFormat_PCM: Guid = guid(0x00000001_0000_0010_8000_00aa00389b71);
    pub const MFAudioFormat_Float: Guid = guid(0x00000003_0000_0010_8000_00aa00389b71);
    pub const MFAudioFormat_AAC: Guid = guid(0x00001610_0000_0010_8000_00aa00389b71);
}
use sdk_names::{
    CLSID_AACMFTEncoder, CLSID_CMSAACDecMFT, IID_IMFTransform, MFAudioFormat_AAC,
    MFAudioFormat_Float, MFAudioFormat_PCM, MFMediaType_Audio,
};

// Media type attribute keys, from mfapi.h.
const MF_MT_MAJOR_TYPE: Guid = guid(0x48eba18e_f8c9_4687_bf11_0a74c9f96a8f);
const MF_MT_SUBTYPE: Guid = guid(0xf7e34c9a_42e8_4714_b74b_cb29d72c35e5);
const MF_MT_AUDIO_BITS_PER_SAMPLE: Guid = guid(0xf2deb57f_40fa_4764_aa33_ed4f2d1ff669);
const MF_MT_AUDIO_SAMPLES_PER_SECOND: Guid = guid(0x5faeeae7_0290_4c31_9e8a_c534f68d9dba);
const MF_MT_AUDIO_NUM_CHANNELS: Guid = guid(0x37e48bf5_645e_4c5b_89de_ada9e29b696a);
const MF_MT_AUDIO_AVG_BYTES_PER_SECOND: Guid = guid(0x1aab75c8_cfef_451c_ab95_ac034b8e1731);
const MF_MT_AUDIO_BLOCK_ALIGNMENT: Guid = guid(0x322de230_9eeb_43bd_ab7a_ff412251541d);

// Vtable slot numbers, from the Windows SDK metadata. Every COM object's first
// three slots are IUnknown; each interface below then extends it in a fixed
// order. Each wrapper names the slot it calls.
const SLOT_RELEASE: usize = 2;
const SLOT_GET_UINT32: usize = 7;
const SLOT_GET_GUID: usize = 10;
const SLOT_SET_UINT32: usize = 21;
const SLOT_SET_GUID: usize = 24;
const SLOT_GET_INPUT_STREAM_INFO: usize = 6;
const SLOT_GET_OUTPUT_STREAM_INFO: usize = 7;
const SLOT_GET_OUTPUT_AVAILABLE_TYPE: usize = 14;
const SLOT_SET_INPUT_TYPE: usize = 15;
const SLOT_SET_OUTPUT_TYPE: usize = 16;
const SLOT_GET_OUTPUT_CURRENT_TYPE: usize = 18;
const SLOT_PROCESS_MESSAGE: usize = 23;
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
#[derive(Clone, Copy, Default)]
struct InputStreamInfo {
    max_latency: i64,
    flags: u32,
    size: u32,
    max_lookahead: u32,
    alignment: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct OutputStreamInfo {
    flags: u32,
    size: u32,
    alignment: u32,
}

#[repr(C)]
struct OutputDataBuffer {
    stream_id: u32,
    sample: *mut c_void,
    status: u32,
    events: *mut c_void,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExA(name: *const i8, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
}

fn ok(status: Hr) -> Option<()> {
    (status >= 0).then_some(())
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
    mf_create_aligned_memory_buffer: unsafe extern "system" fn(u32, u32, *mut *mut c_void) -> Hr,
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
        Self::load_from(c"ole32.dll", c"mfplat.dll")
    }

    fn load_from(ole32_name: &CStr, mfplat_name: &CStr) -> Option<Arc<Self>> {
        unsafe {
            let ole32 = LoadLibraryExA(
                ole32_name.as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if ole32.is_null() {
                return None;
            }
            let mfplat = LoadLibraryExA(
                mfplat_name.as_ptr(),
                ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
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
                mf_create_aligned_memory_buffer: transmute(symbol(
                    mfplat,
                    c"MFCreateAlignedMemoryBuffer",
                )?),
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
        if ok(unsafe { (functions.mf_startup)(MF_VERSION, MFSTARTUP_NOSOCKET) }).is_none() {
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
unsafe fn get_uint32(this: *mut c_void, key: &Guid) -> Option<u32> {
    let call: unsafe extern "system" fn(*mut c_void, *const Guid, *mut u32) -> Hr =
        transmute(slot(this, SLOT_GET_UINT32));
    let mut value = 0_u32;
    ok(call(this, key, &mut value))?;
    Some(value)
}

unsafe fn get_guid(this: *mut c_void, key: &Guid) -> Option<Guid> {
    let call: unsafe extern "system" fn(*mut c_void, *const Guid, *mut Guid) -> Hr =
        transmute(slot(this, SLOT_GET_GUID));
    let mut value = guid(0);
    ok(call(this, key, &mut value))?;
    Some(value)
}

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

unsafe fn get_input_stream_info(this: *mut c_void) -> Option<InputStreamInfo> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut InputStreamInfo) -> Hr =
        transmute(slot(this, SLOT_GET_INPUT_STREAM_INFO));
    let mut info = InputStreamInfo::default();
    ok(call(this, 0, &mut info))?;
    Some(info)
}

unsafe fn get_output_stream_info(this: *mut c_void) -> Option<OutputStreamInfo> {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut OutputStreamInfo) -> Hr =
        transmute(slot(this, SLOT_GET_OUTPUT_STREAM_INFO));
    let mut info = OutputStreamInfo::default();
    ok(call(this, 0, &mut info))?;
    Some(info)
}

unsafe fn get_output_available_type(this: *mut c_void, index: u32) -> Result<Com, Hr> {
    let call: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> Hr =
        transmute(slot(this, SLOT_GET_OUTPUT_AVAILABLE_TYPE));
    let mut out: *mut c_void = ptr::null_mut();
    let status = call(this, 0, index, &mut out);
    if ok(status).is_some() && !out.is_null() {
        Ok(Com(out))
    } else {
        Err(status)
    }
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

unsafe fn process_message(this: *mut c_void, message: u32) -> Option<()> {
    let call: unsafe extern "system" fn(*mut c_void, u32, usize) -> Hr =
        transmute(slot(this, SLOT_PROCESS_MESSAGE));
    ok(call(this, message, 0))
}

unsafe fn process_input_raw(this: *mut c_void, sample: *mut c_void) -> Hr {
    let call: unsafe extern "system" fn(*mut c_void, u32, *mut c_void, u32) -> Hr =
        transmute(slot(this, SLOT_PROCESS_INPUT));
    call(this, 0, sample, 0)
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

unsafe fn copy_into_buffer(this: *mut c_void, bytes: &[u8]) -> Option<()> {
    let lock: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32, *mut u32) -> Hr =
        transmute(slot(this, SLOT_BUFFER_LOCK));
    let mut data: *mut u8 = ptr::null_mut();
    let mut maximum = 0_u32;
    let mut current = 0_u32;
    ok(lock(this, &mut data, &mut maximum, &mut current))?;
    let copied = if !data.is_null() && bytes.len() <= maximum as usize {
        if !bytes.is_empty() {
            ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        }
        Some(())
    } else {
        None
    };
    buffer_unlock(this);
    copied
}

unsafe fn copy_from_buffer(this: *mut c_void) -> Option<Vec<u8>> {
    let lock: unsafe extern "system" fn(*mut c_void, *mut *mut u8, *mut u32, *mut u32) -> Hr =
        transmute(slot(this, SLOT_BUFFER_LOCK));
    let mut data: *mut u8 = ptr::null_mut();
    let mut maximum = 0_u32;
    let mut current = 0_u32;
    ok(lock(this, &mut data, &mut maximum, &mut current))?;
    let bytes = (!data.is_null() && current <= maximum)
        .then(|| std::slice::from_raw_parts(data, current as usize).to_vec());
    buffer_unlock(this);
    bytes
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

/// Convert an MFT byte alignment requirement (`cbAlignment`, 0 or a power of two)
/// into the `MF_*_BYTE_ALIGNMENT` mask (`alignment - 1`) expected by
/// `MFCreateAlignedMemoryBuffer`, using at least 16-byte SIMD alignment.
fn alignment_mask(alignment: u32) -> u32 {
    alignment
        .max(16)
        .checked_next_power_of_two()
        .map_or(MF_16_BYTE_ALIGNMENT, |power| power - 1)
}

/// Select the 32-bit float stereo 48 kHz output media type on `decoder`, preferring
/// the transform's own enumerated type (with channel mask and derived attributes)
/// and falling back to an explicit media type if enumeration is not used.
unsafe fn configure_decoder_output(
    functions: &Functions,
    decoder: *mut c_void,
) -> Option<OutputStreamInfo> {
    let mut chosen: Option<Com> = None;
    for index in 0..64 {
        match get_output_available_type(decoder, index) {
            Ok(candidate) => {
                let matches = get_guid(candidate.0, &MF_MT_MAJOR_TYPE) == Some(MFMediaType_Audio)
                    && get_guid(candidate.0, &MF_MT_SUBTYPE) == Some(MFAudioFormat_Float)
                    && get_uint32(candidate.0, &MF_MT_AUDIO_BITS_PER_SAMPLE)
                        == Some(DECODER_FLOAT_BITS)
                    && get_uint32(candidate.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND) == Some(RATE)
                    && get_uint32(candidate.0, &MF_MT_AUDIO_NUM_CHANNELS) == Some(CHANNELS);
                if matches {
                    chosen = Some(candidate);
                    break;
                }
            }
            Err(MF_E_NO_MORE_TYPES) => break,
            Err(_) => break,
        }
    }
    let ty = match chosen {
        Some(found) => found,
        None => float_type(functions)?,
    };
    set_output_type(decoder, ty.0)?;
    get_output_stream_info(decoder)
}

unsafe fn start_streaming(this: *mut c_void) -> Option<()> {
    process_message(this, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING)?;
    process_message(this, MFT_MESSAGE_NOTIFY_START_OF_STREAM)
}

/// Deliver `sample` to `this`, draining first if the transform reports
/// `MF_E_NOTACCEPTING`, then pull all available output payloads.
unsafe fn push_and_drain(
    functions: &Functions,
    this: *mut c_void,
    sample: *mut c_void,
    out_info: &mut OutputStreamInfo,
    renegotiate_float: bool,
) -> Option<Vec<Vec<u8>>> {
    let mut collected = Vec::new();
    let status = process_input_raw(this, sample);
    if status == MF_E_NOTACCEPTING {
        collected.extend(drain(functions, this, out_info, renegotiate_float)?);
        ok(process_input_raw(this, sample))?;
    } else {
        ok(status)?;
    }
    collected.extend(drain(functions, this, out_info, renegotiate_float)?);
    Some(collected)
}

/// Pull every output sample the transform will give right now. Each element is
/// one output sample's payload. An empty vector means it wants more input.
unsafe fn drain(
    functions: &Functions,
    this: *mut c_void,
    out_info: &mut OutputStreamInfo,
    renegotiate_float: bool,
) -> Option<Vec<Vec<u8>>> {
    let call: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *mut OutputDataBuffer,
        *mut u32,
    ) -> Hr = transmute(slot(this, SLOT_PROCESS_OUTPUT));
    let mut collected = Vec::new();
    let mut stream_changes = 0_u8;
    loop {
        let provides_samples = out_info.flags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES != 0;
        let caller_sample = if provides_samples {
            None
        } else {
            let capacity = out_info.size.max(OUTPUT_BYTES);
            let mut raw_buffer: *mut c_void = ptr::null_mut();
            ok((functions.mf_create_aligned_memory_buffer)(
                capacity,
                alignment_mask(out_info.alignment),
                &mut raw_buffer,
            ))?;
            let buffer = Com(raw_buffer);
            let mut raw_sample: *mut c_void = ptr::null_mut();
            ok((functions.mf_create_sample)(&mut raw_sample))?;
            let sample = Com(raw_sample);
            add_buffer(sample.0, buffer.0)?;
            Some(sample)
        };

        let mut descriptor = OutputDataBuffer {
            stream_id: 0,
            sample: caller_sample.as_ref().map_or(ptr::null_mut(), |s| s.0),
            status: 0,
            events: ptr::null_mut(),
        };
        let mut status = 0_u32;
        let result = call(this, 0, 1, &mut descriptor, &mut status);
        // Any event collection allocated by the transform belongs to the caller.
        let _events = Com(descriptor.events);
        // If the transform allocates output samples, take ownership of any returned pointer.
        let mft_sample = if provides_samples && !descriptor.sample.is_null() {
            Some(Com(descriptor.sample))
        } else {
            None
        };
        if result == MF_E_TRANSFORM_NEED_MORE_INPUT {
            return Some(collected);
        }
        if result == MF_E_TRANSFORM_STREAM_CHANGE {
            stream_changes += 1;
            if stream_changes > 4 {
                return None;
            }
            *out_info = if renegotiate_float {
                configure_decoder_output(functions, this)?
            } else {
                get_output_stream_info(this)?
            };
            continue;
        }
        ok(result)?;
        if descriptor.status & MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE != 0 {
            continue;
        }
        let Some(active) = mft_sample
            .as_ref()
            .map(|s| s.0)
            .or_else(|| caller_sample.as_ref().map(|s| s.0))
        else {
            continue;
        };
        let bytes = contiguous_buffer(active)?;
        if !bytes.is_empty() {
            collected.push(bytes);
        }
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
    copy_from_buffer(buffer.0)
}

pub(super) struct Aac {
    functions: Arc<Functions>,
    encoder: Com,
    decoder: Com,
    encoder_in: InputStreamInfo,
    encoder_out: OutputStreamInfo,
    decoder_in: InputStreamInfo,
    decoder_out: OutputStreamInfo,
    encode_clock: i64,
    decode_clock: i64,
    delay: usize,
}

/// Media Foundation is started per thread, but the system encoder is a process-wide service;
/// opening and measuring two AAC rates at once from the probe and the worker can wedge it. One
/// open at a time; the measured delay is then cached, so the worker's open is cheap.
static OPEN: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Aac {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        let _open = OPEN.lock().unwrap_or_else(|poison| poison.into_inner());
        // Build first: an unavailable rate must not pay for the delay measurement.
        let mut this = Self::build(bitrate)?;
        crate::codec::mark_measuring(3, bitrate);
        this.delay = cached_delay(bitrate)?;
        Some(this)
    }

    /// Capability probe: build the transform pair without the expensive priming-delay
    /// measurement. That is paid once, by `new`, when the rate is first actually used.
    pub(super) fn probe(bitrate: u32) -> Option<Self> {
        let _open = OPEN.lock().unwrap_or_else(|poison| poison.into_inner());
        Self::build(bitrate)
    }

    fn build(bitrate: u32) -> Option<Self> {
        let functions = Functions::get()?;
        functions.start()?;
        let encoder = unsafe { functions.create_transform(&CLSID_AACMFTEncoder)? };
        let decoder = unsafe { functions.create_transform(&CLSID_CMSAACDecMFT)? };
        let pcm_in = pcm_type(&functions)?;
        let aac_out = aac_type(&functions, bitrate)?;
        let (encoder_in, encoder_out) = unsafe {
            set_input_type(encoder.0, pcm_in.0)?;
            set_output_type(encoder.0, aac_out.0)?;
            // The transform may negotiate a different average rate; this choice is only
            // available if it echoes the requested bytes per second.
            let negotiated = get_output_current_type(encoder.0)?;
            let chosen = get_uint32(negotiated.0, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND);
            if chosen != Some(bitrate.checked_mul(1000)? / 8) {
                return None;
            }
            (
                get_input_stream_info(encoder.0)?,
                get_output_stream_info(encoder.0)?,
            )
        };
        // The encoder's output type carries the decoder configuration a raw AAC
        // stream needs, so it becomes the decoder's input type unchanged.
        let configured = unsafe { get_output_current_type(encoder.0)? };
        let (decoder_in, decoder_out) = unsafe {
            set_input_type(decoder.0, configured.0)?;
            let out_info = configure_decoder_output(&functions, decoder.0)?;
            let in_info = get_input_stream_info(decoder.0)?;
            start_streaming(encoder.0)?;
            start_streaming(decoder.0)?;
            (in_info, out_info)
        };
        Some(Self {
            functions,
            encoder,
            decoder,
            encoder_in,
            encoder_out,
            decoder_in,
            decoder_out,
            encode_clock: 0,
            decode_clock: 0,
            delay: 0,
        })
    }

    fn encode(&mut self, input: &[Stereo]) -> Option<Vec<Vec<u8>>> {
        let bytes = pcm_bytes(input);
        let sample = build_sample(
            &self.functions,
            &mut self.encode_clock,
            &self.encoder_in,
            &bytes,
            input.len(),
        )?;
        unsafe {
            push_and_drain(
                &self.functions,
                self.encoder.0,
                sample.0,
                &mut self.encoder_out,
                false,
            )
        }
    }

    fn decode(&mut self, au: &[u8]) -> Option<Vec<Stereo>> {
        let sample = build_sample(
            &self.functions,
            &mut self.decode_clock,
            &self.decoder_in,
            au,
            AAC_FRAME_SAMPLES,
        )?;
        unsafe {
            let mut decoded = Vec::new();
            for block in push_and_drain(
                &self.functions,
                self.decoder.0,
                sample.0,
                &mut self.decoder_out,
                true,
            )? {
                decoded.extend(float_frames(&block)?);
            }
            Some(decoded)
        }
    }
}

/// Wrap `bytes` in an aligned sample carrying a time and a duration. The encoder
/// rejects a sample without either, and a zero duration makes its output call
/// divide by zero, so the duration is never allowed to reach zero.
fn build_sample(
    functions: &Functions,
    clock: &mut i64,
    stream_info: &InputStreamInfo,
    bytes: &[u8],
    frames: usize,
) -> Option<Com> {
    let length = u32::try_from(bytes.len()).ok()?;
    let capacity = length.max(stream_info.size).max(1);
    let mut raw_sample: *mut c_void = ptr::null_mut();
    ok(unsafe { (functions.mf_create_sample)(&mut raw_sample) })?;
    let sample = Com(raw_sample);
    let mut raw_buffer: *mut c_void = ptr::null_mut();
    ok(unsafe {
        (functions.mf_create_aligned_memory_buffer)(
            capacity,
            alignment_mask(stream_info.alignment),
            &mut raw_buffer,
        )
    })?;
    let buffer = Com(raw_buffer);
    unsafe {
        copy_into_buffer(buffer.0, bytes)?;
        buffer_set_length(buffer.0, length)?;
        add_buffer(sample.0, buffer.0)?;
        let start = ((*clock as i128 * i128::from(HNS_PER_SECOND)) / i128::from(RATE)) as i64;
        let next = clock.checked_add(i64::try_from(frames).ok()?)?;
        let end = ((next as i128 * i128::from(HNS_PER_SECOND)) / i128::from(RATE)) as i64;
        set_sample_time(sample.0, start)?;
        set_sample_duration(sample.0, (end - start).max(1))?;
        *clock = next;
    }
    Some(sample)
}

impl Backend for Aac {
    fn delay(&self) -> usize {
        self.delay
    }

    fn feed(&mut self, input: &[Stereo], decoded: &mut Vec<Stereo>) -> Option<()> {
        if input.is_empty() {
            return Some(());
        }
        for au in self.encode(input)? {
            decoded.extend(self.decode(&au)?);
        }
        Some(())
    }
}

/// Byte widths derived directly from the declared media types above.
const ENCODER_SAMPLE_BYTES: usize = (ENCODER_PCM_BITS / 8) as usize;
const ENCODER_FRAME_BYTES: usize = CHANNELS as usize * ENCODER_SAMPLE_BYTES;
const DECODER_SAMPLE_BYTES: usize = (DECODER_FLOAT_BITS / 8) as usize;
const DECODER_FRAME_BYTES: usize = CHANNELS as usize * DECODER_SAMPLE_BYTES;

fn pcm_type(functions: &Functions) -> Option<Com> {
    let ty = unsafe { functions.media_type()? };
    unsafe {
        set_guid(ty.0, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(ty.0, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BITS_PER_SAMPLE, ENCODER_PCM_BITS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
    }
    Some(ty)
}

fn float_type(functions: &Functions) -> Option<Com> {
    let ty = unsafe { functions.media_type()? };
    let block_align = DECODER_FRAME_BYTES as u32;
    unsafe {
        set_guid(ty.0, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(ty.0, &MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BITS_PER_SAMPLE, DECODER_FLOAT_BITS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)?;
        set_uint32(ty.0, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * block_align)?;
    }
    Some(ty)
}

fn aac_type(functions: &Functions, bitrate: u32) -> Option<Com> {
    let ty = unsafe { functions.media_type()? };
    let bytes_per_second = bitrate.checked_mul(1000)? / 8;
    unsafe {
        set_guid(ty.0, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        set_guid(ty.0, &MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        set_uint32(ty.0, &MF_MT_AUDIO_BITS_PER_SAMPLE, ENCODER_PCM_BITS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        set_uint32(ty.0, &MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
        set_uint32(ty.0, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
    }
    Some(ty)
}

fn pcm_bytes(frames: &[Stereo]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(frames.len() * ENCODER_FRAME_BYTES);
    for frame in frames {
        for sample in frame {
            bytes.extend_from_slice(&pcm_sample(*sample).to_le_bytes());
        }
    }
    bytes
}

/// `CLSID_AACMFTEncoder` takes 16-bit PCM only, so encoder input overs clip at full scale.
fn pcm_sample(sample: f32) -> i16 {
    (crate::finite(sample) * 32768.0)
        .round()
        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
}

fn float_frames(bytes: &[u8]) -> Option<Vec<Stereo>> {
    if !bytes.len().is_multiple_of(DECODER_FRAME_BYTES) {
        return None;
    }
    let (frames, _) = bytes.as_chunks::<DECODER_FRAME_BYTES>();
    let mut out = Vec::with_capacity(frames.len());
    for frame in frames {
        let left = f32::from_le_bytes(frame[..DECODER_SAMPLE_BYTES].try_into().ok()?);
        let right = f32::from_le_bytes(frame[DECODER_SAMPLE_BYTES..].try_into().ok()?);
        out.push([crate::finite(left), crate::finite(right)]);
    }
    Some(out)
}

const PROBE_WARMUP_FRAMES: usize = 4 * AAC_FRAME_SAMPLES;
const PROBE_BURST_FRAMES: usize = 2 * AAC_FRAME_SAMPLES;
const PROBE_TAIL_FRAMES: usize = 10 * AAC_FRAME_SAMPLES;
const PROBE_TOTAL_FRAMES: usize = PROBE_WARMUP_FRAMES + PROBE_BURST_FRAMES + PROBE_TAIL_FRAMES;
const PROBE_MAX_DELAY: usize = 6 * AAC_FRAME_SAMPLES;

/// Measure the round-trip delay once per bitrate for the life of the process.
fn cached_delay(bitrate: u32) -> Option<usize> {
    static DELAYS: [OnceLock<Option<usize>>; 8] = [const { OnceLock::new() }; 8];
    let slot = match bitrate {
        48 => Some(0),
        64 => Some(1),
        96 => Some(2),
        128 => Some(3),
        160 => Some(4),
        192 => Some(5),
        256 => Some(6),
        320 => Some(7),
        _ => None,
    };
    let compute = || {
        let mut probe = Aac::build(bitrate)?;
        measure_delay(&mut probe)
    };
    match slot {
        Some(index) => *DELAYS[index].get_or_init(compute),
        None => compute(),
    }
}

/// Hann-windowed broadband + multitone probe burst within the AAC-LC passband.
/// Smooth ends avoid triggering short-block transient switching, while broadband
/// detail and high in-band tones give a single-sample cross-correlation peak.
fn probe_burst_sample(index: usize) -> f32 {
    let window =
        0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / PROBE_BURST_FRAMES as f32).cos();
    let mut hash = (index as u32).wrapping_mul(0x9e37_79b9).wrapping_add(1);
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 13;
    let noise = ((hash >> 16) as f32 / 32_768.0 - 1.0) * 0.12;
    let t = index as f32 / RATE as f32;
    let tones = [
        (251.0_f32, 0.16_f32),
        (743.0, 0.14),
        (1327.0, 0.12),
        (2381.0, 0.10),
        (3517.0, 0.09),
        (5107.0, 0.08),
        (7331.0, 0.07),
    ]
    .into_iter()
    .map(|(freq, amp)| amp * (std::f32::consts::TAU * freq * t).sin())
    .sum::<f32>();
    window * (noise + tones)
}

fn correlate_delay(
    reference: &[f32],
    decoded: &[Stereo],
    warmup: usize,
    max_delay: usize,
) -> Option<usize> {
    let ref_energy: f64 = reference
        .iter()
        .map(|&sample| f64::from(sample) * f64::from(sample))
        .sum();
    if ref_energy <= 0.0 {
        return None;
    }
    let mut best_delay = 0_usize;
    let mut best_corr = 0.0_f64;
    for delay in 0..=max_delay {
        let start = warmup + delay;
        let Some(window) = decoded.get(start..start + reference.len()) else {
            break;
        };
        let (dot, wet_energy) =
            reference
                .iter()
                .zip(window)
                .fold((0.0_f64, 0.0_f64), |(dot, wet), (&r, frame)| {
                    let r = f64::from(r);
                    let w = f64::from(frame[0]);
                    (dot + r * w, wet + w * w)
                });
        if wet_energy > 0.0 {
            let corr = dot / (ref_energy * wet_energy).sqrt();
            if corr > best_corr {
                best_corr = corr;
                best_delay = delay;
            }
        }
    }
    (best_corr > 0.75).then_some(best_delay)
}

/// Find the steady-state leading-frame delay of an encoder/decoder pair by
/// placing a Hann-windowed broadband burst well past startup priming and
/// locating it in the decoded stream by normalized cross-correlation.
fn measure_delay(aac: &mut Aac) -> Option<usize> {
    let reference: Vec<f32> = (0..PROBE_BURST_FRAMES).map(probe_burst_sample).collect();
    let mut input = vec![[0.0_f32; 2]; PROBE_TOTAL_FRAMES];
    for (index, &sample) in reference.iter().enumerate() {
        input[PROBE_WARMUP_FRAMES + index] = [sample, sample];
    }
    let mut decoded = Vec::with_capacity(PROBE_TOTAL_FRAMES);
    let mut at = 0;
    while at < PROBE_TOTAL_FRAMES {
        let take = 128.min(PROBE_TOTAL_FRAMES - at);
        aac.feed(&input[at..at + take], &mut decoded)?;
        at += take;
    }
    correlate_delay(&reference, &decoded, PROBE_WARMUP_FRAMES, PROBE_MAX_DELAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_library_or_symbol_returns_none_under_system32_search() {
        assert!(Functions::load_from(c"nonexistent_mf_ole32.dll", c"mfplat.dll").is_none());
        assert!(Functions::load_from(c"ole32.dll", c"kernel32.dll").is_none());
    }

    #[test]
    fn media_type_frame_sizes_and_float_overshoots_round_trip() {
        assert_eq!(ENCODER_FRAME_BYTES, 4);
        assert_eq!(DECODER_FRAME_BYTES, 8);
        assert_eq!(pcm_sample(-1.0), -32768);
        assert_eq!(pcm_sample(-0.5), -16384);
        assert_eq!(pcm_sample(0.5), 16384);
        assert_eq!(pcm_sample(1.25), 32767);

        let over: [Stereo; 2] = [[1.18, -1.09], [f32::NAN, 0.25]];
        let mut raw = Vec::new();
        for frame in over {
            raw.extend_from_slice(&frame[0].to_le_bytes());
            raw.extend_from_slice(&frame[1].to_le_bytes());
        }
        assert!(float_frames(&raw[..7]).is_none());
        let parsed = float_frames(&raw).unwrap();
        assert_eq!(parsed, [[1.18, -1.09], [0.0, 0.25]]);
    }

    #[test]
    fn correlation_probe_finds_exact_delay_despite_startup_fade_in() {
        let reference: Vec<f32> = (0..PROBE_BURST_FRAMES).map(probe_burst_sample).collect();
        for expected in [0_usize, 1024, 1600, 2048, 2112, 3136] {
            let mut decoded = vec![[0.0_f32; 2]; PROBE_TOTAL_FRAMES];
            // Even if the first 1024 samples of the stream are wiped out, the
            // burst sits at PROBE_WARMUP_FRAMES + expected and lands intact.
            for (index, &sample) in reference.iter().enumerate() {
                let pos = PROBE_WARMUP_FRAMES + expected + index;
                let fade = (pos as f32 / 1024.0).min(1.0);
                decoded[pos] = [sample * fade * 0.9, sample * fade * 0.9];
            }
            assert_eq!(
                correlate_delay(&reference, &decoded, PROBE_WARMUP_FRAMES, PROBE_MAX_DELAY),
                Some(expected)
            );
        }
        let silent = vec![[0.0_f32; 2]; PROBE_TOTAL_FRAMES];
        assert_eq!(
            correlate_delay(&reference, &silent, PROBE_WARMUP_FRAMES, PROBE_MAX_DELAY),
            None
        );
    }
}
