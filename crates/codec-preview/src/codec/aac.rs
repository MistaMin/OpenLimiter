#![allow(unsafe_code)] // calls into the codec library's C interface
use super::{Backend, RATE};
use crate::Stereo;
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::mem::{self, size_of};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

const FRAME: usize = 1024;
// A nonzero callback status means the current input is exhausted, with the stream still open.
const NEED_INPUT: i32 = i32::from_be_bytes(*b"more");
const PCM_FORMAT: Format = Format {
    rate: RATE as f64,
    format: u32::from_be_bytes(*b"lpcm"),
    flags: 1 | 8, // Float and packed, native little endian.
    bytes_per_packet: 8,
    frames_per_packet: 1,
    bytes_per_frame: 8,
    channels: 2,
    bits_per_channel: 32,
    reserved: 0,
};
const AAC_FORMAT: Format = Format {
    rate: RATE as f64,
    format: u32::from_be_bytes(*b"aac "),
    flags: 0,
    bytes_per_packet: 0,
    frames_per_packet: FRAME as u32,
    bytes_per_frame: 0,
    channels: 2,
    bits_per_channel: 0,
    reserved: 0,
};

#[repr(C)]
struct Format {
    rate: f64,
    format: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits_per_channel: u32,
    reserved: u32,
}

// AudioBufferList with exactly one interleaved buffer.
#[repr(C)]
struct BufferList {
    buffers: u32,
    buffer: AudioBuffer,
}

#[repr(C)]
struct AudioBuffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}

#[derive(Default)]
#[repr(C)]
struct PacketDescription {
    start: i64,
    variable_frames: u32,
    bytes: u32,
}

type Callback = unsafe extern "C" fn(
    *mut c_void,
    *mut u32,
    *mut BufferList,
    *mut *mut PacketDescription,
    *mut c_void,
) -> i32;

const FRAMEWORK: &CStr = c"/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox";
const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 4;

// From libSystem, which every macOS binary links.
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// The AudioToolbox functions used here, looked up at run time. Nothing may import them at link
/// time: the plugin is a static library that the format shells link with a framework list that
/// does not name AudioToolbox.
struct AudioToolbox {
    new: unsafe extern "C" fn(*const Format, *const Format, *mut *mut c_void) -> i32,
    dispose: unsafe extern "C" fn(*mut c_void) -> i32,
    get_property_info: unsafe extern "C" fn(*mut c_void, u32, *mut u32, *mut u8) -> i32,
    get_property: unsafe extern "C" fn(*mut c_void, u32, *mut u32, *mut c_void) -> i32,
    set_property: unsafe extern "C" fn(*mut c_void, u32, u32, *const c_void) -> i32,
    fill_complex_buffer: unsafe extern "C" fn(
        *mut c_void,
        Callback,
        *mut c_void,
        *mut u32,
        *mut BufferList,
        *mut PacketDescription,
    ) -> i32,
}

impl AudioToolbox {
    /// Loaded on first use, which is on the worker thread, and kept for the life of the process.
    /// `None` when the framework or one of the functions is missing: AAC is then not available.
    fn get() -> Option<&'static Self> {
        static LOADED: OnceLock<Option<AudioToolbox>> = OnceLock::new();
        LOADED.get_or_init(|| Self::load(FRAMEWORK)).as_ref()
    }

    fn load(path: &CStr) -> Option<Self> {
        let library = NonNull::new(unsafe { dlopen(path.as_ptr(), RTLD_NOW | RTLD_LOCAL) })?;
        // Each field's type is the C signature of the function named for it.
        unsafe {
            Some(Self {
                new: symbol(library, c"AudioConverterNew")?,
                dispose: symbol(library, c"AudioConverterDispose")?,
                get_property_info: symbol(library, c"AudioConverterGetPropertyInfo")?,
                get_property: symbol(library, c"AudioConverterGetProperty")?,
                set_property: symbol(library, c"AudioConverterSetProperty")?,
                fill_complex_buffer: symbol(library, c"AudioConverterFillComplexBuffer")?,
            })
        }
    }
}

/// The function `name` of `library`. `F` must be a function pointer type matching it.
unsafe fn symbol<F: Copy>(library: NonNull<c_void>, name: &CStr) -> Option<F> {
    let address = NonNull::new(unsafe { dlsym(library.as_ptr(), name.as_ptr()) })?;
    Some(unsafe { mem::transmute_copy(&address) })
}

struct Converter {
    api: &'static AudioToolbox,
    handle: NonNull<c_void>,
    callback: Box<UnsafeCell<CallbackBuffer>>,
}

#[derive(Default)]
struct CallbackBuffer {
    bytes: Vec<u8>,
    description: PacketDescription,
}

impl Converter {
    fn new(from: &Format, to: &Format) -> Option<Self> {
        let api = AudioToolbox::get()?;
        let mut converter = ptr::null_mut();
        success(unsafe { (api.new)(from, to, &mut converter) })?;
        Some(Self {
            api,
            handle: NonNull::new(converter)?,
            callback: Box::default(),
        })
    }

    fn set(&self, property: [u8; 4], bytes: &[u8]) -> Option<()> {
        success(unsafe {
            (self.api.set_property)(
                self.handle.as_ptr(),
                u32::from_be_bytes(property),
                bytes.len() as u32,
                bytes.as_ptr().cast(),
            )
        })
    }

    fn property(&self, property: [u8; 4]) -> Option<Vec<u8>> {
        let property = u32::from_be_bytes(property);
        let mut size = 0;
        unsafe {
            success((self.api.get_property_info)(
                self.handle.as_ptr(),
                property,
                &mut size,
                ptr::null_mut(),
            ))?;
            let mut data = vec![0_u8; size as usize];
            success((self.api.get_property)(
                self.handle.as_ptr(),
                property,
                &mut size,
                data.as_mut_ptr().cast(),
            ))?;
            data.truncate(size as usize);
            Some(data)
        }
    }

    fn fill(
        &self,
        input: &mut Input<'_>,
        packets: &mut u32,
        output: &mut [u8],
        description: Option<&mut PacketDescription>,
    ) -> Option<()> {
        let mut buffer = BufferList {
            buffers: 1,
            buffer: AudioBuffer {
                channels: 2,
                bytes: output.len() as u32,
                data: output.as_mut_ptr().cast(),
            },
        };
        let mut context = CallbackContext {
            input,
            buffer: self.callback.get(),
        };
        let status = unsafe {
            (self.api.fill_complex_buffer)(
                self.handle.as_ptr(),
                supply,
                ptr::from_mut(&mut context).cast(),
                packets,
                &mut buffer,
                description.map_or(ptr::null_mut(), ptr::from_mut),
            )
        };
        matches!(status, 0 | NEED_INPUT).then_some(())
    }
}

impl Drop for Converter {
    fn drop(&mut self) {
        unsafe { (self.api.dispose)(self.handle.as_ptr()) };
    }
}

struct Input<'a> {
    remaining: &'a [u8],
    packet_bytes: usize,
}

impl<'a> Input<'a> {
    fn new(bytes: &'a [u8], packet_bytes: usize) -> Self {
        Self {
            remaining: bytes,
            packet_bytes,
        }
    }
}

struct CallbackContext<'a, 'b> {
    input: &'a mut Input<'b>,
    buffer: *mut CallbackBuffer,
}

unsafe extern "C" fn supply(
    _: *mut c_void,
    packets: *mut u32,
    buffer: *mut BufferList,
    description: *mut *mut PacketDescription,
    context: *mut c_void,
) -> i32 {
    // All callback pointers come from the synchronous converter call above.
    unsafe {
        let context = &mut *context.cast::<CallbackContext<'_, '_>>();
        let input = &mut *context.input;
        let storage = &mut *context.buffer;
        let count = (*packets as usize).min(input.remaining.len() / input.packet_bytes);
        let (bytes, remaining) = input.remaining.split_at(count * input.packet_bytes);
        input.remaining = remaining;
        *packets = count as u32;
        (*buffer).buffers = 1;
        (*buffer).buffer.channels = 2;
        // Input memory belongs to the converter until it calls back again.
        storage.bytes.clear();
        storage.bytes.extend_from_slice(bytes);
        (*buffer).buffer.bytes = storage.bytes.len() as u32;
        (*buffer).buffer.data = if bytes.is_empty() {
            ptr::null_mut()
        } else {
            storage.bytes.as_mut_ptr().cast()
        };
        if !description.is_null() && count != 0 {
            storage.description.bytes = bytes.len() as u32;
            *description = &mut storage.description;
        }
        if count == 0 {
            NEED_INPUT
        } else {
            0
        }
    }
}

pub(super) struct Aac {
    encoder: Converter,
    decoder: Converter,
    packet: Vec<u8>,
    delay: usize,
}

impl Aac {
    pub(super) fn new(bitrate: u32) -> Option<Self> {
        let encoder = Converter::new(&PCM_FORMAT, &AAC_FORMAT)?;
        // Ask the converter, rather than setting a rate it may silently clamp. `aebr` is
        // kAudioConverterApplicableEncodeBitRates: AudioValueRange in bits per second. (`abrt` is
        // the decoder-side enum, not this.)
        if let Some(ranges) = encoder.property(*b"aebr") {
            let target = f64::from(bitrate) * 1000.0;
            let applicable = ranges.as_chunks::<16>().0.iter().any(|range| {
                let low = f64::from_ne_bytes(range[..8].try_into().unwrap_or([0; 8]));
                let high = f64::from_ne_bytes(range[8..].try_into().unwrap_or([0; 8]));
                (low..=high).contains(&target)
            });
            if !applicable {
                return None;
            }
        }
        encoder.set(*b"brat", &(bitrate * 1000).to_ne_bytes())?;
        // Read the configured rate back: a converter that answers with another rate has not made
        // this choice, and the module must say unavailable rather than substitute silently.
        let chosen = encoder.property(*b"brat")?;
        let chosen = u32::from_ne_bytes(chosen.get(..4)?.try_into().ok()?);
        if chosen != bitrate * 1000 {
            return None;
        }
        let decoder = Converter::new(&AAC_FORMAT, &PCM_FORMAT)?;
        if let Some(cookie) = encoder.property(*b"cmgc") {
            if !cookie.is_empty() {
                decoder.set(*b"dmgc", &cookie)?;
            }
        }
        let max_packet = encoder.property(*b"xops")?;
        let max_packet = u32::from_ne_bytes(max_packet.as_slice().try_into().ok()?) as usize;
        let prime = encoder.property(*b"prim")?;
        let delay = u32::from_ne_bytes(prime.get(..4)?.try_into().ok()?) as usize;
        Some(Self {
            encoder,
            decoder,
            packet: vec![0; max_packet],
            delay,
        })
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
        // PCM buffers are contiguous pairs of f32 as declared to AudioToolbox.
        let mut pcm = Input::new(
            unsafe { std::slice::from_raw_parts(input.as_ptr().cast(), mem::size_of_val(input)) },
            size_of::<Stereo>(),
        );
        loop {
            let mut description = PacketDescription::default();
            let mut packets = 1;
            self.encoder.fill(
                &mut pcm,
                &mut packets,
                &mut self.packet,
                Some(&mut description),
            )?;
            if packets == 0 {
                return Some(());
            }
            let start = usize::try_from(description.start).ok()?;
            let bytes = description.bytes as usize;
            if bytes == 0 {
                return None;
            }
            let mut compressed =
                Input::new(self.packet.get(start..start.checked_add(bytes)?)?, bytes);
            let mut samples = [[0.0; 2]; FRAME];
            let mut count = FRAME as u32;
            let output = unsafe {
                std::slice::from_raw_parts_mut(
                    samples.as_mut_ptr().cast(),
                    size_of::<[Stereo; FRAME]>(),
                )
            };
            self.decoder
                .fill(&mut compressed, &mut count, output, None)?;
            decoded.extend_from_slice(samples.get(..count as usize)?);
            if !compressed.remaining.is_empty() {
                return None;
            }
        }
    }
}

fn success(status: i32) -> Option<()> {
    (status == 0).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_framework_or_function_means_no_aac() {
        assert!(AudioToolbox::load(c"/nonexistent/AudioToolbox").is_none());
        // A library that is there, without the converter functions.
        assert!(AudioToolbox::load(c"/usr/lib/libSystem.B.dylib").is_none());
        assert!(AudioToolbox::get().is_some());
    }
}
