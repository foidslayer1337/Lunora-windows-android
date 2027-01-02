use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null;

use libloading::{Library, Symbol};

use crate::language::tr;

#[repr(C)]
struct Spec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct Attributes {
    max: u32,
    target: u32,
    prebuffer: u32,
    minimum: u32,
    fragment: u32,
}

type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const Spec, *const c_void, *const Attributes, *mut c_int) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Simple = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type Latency = unsafe extern "C" fn(*mut c_void, *mut c_int) -> u64;
type Free = unsafe extern "C" fn(*mut c_void);

/// A PulseAudio stream. The library is loaded at run time, so the program starts on systems without it.
pub struct Card {
    library: Library,
    stream: *mut c_void,
    rate: u32,
}

const FLOAT_LE: c_int = 5;
const PLAYBACK: c_int = 1;

impl Card {
    pub fn open(rate: u32) -> Result<Card, String> {
        let missing = tr("Brak systemu dźwięku PulseAudio lub PipeWire.", "PulseAudio or PipeWire is not available.");
        unsafe {
            let library = Library::new("libpulse-simple.so.0").map_err(|_| missing)?;
            let frame = 8;
            // The server holds a little more than the engine writes at once.
            let attributes = Attributes { max: u32::MAX, target: rate * frame / 5, prebuffer: rate * frame / 50, minimum: u32::MAX, fragment: u32::MAX };
            let spec = Spec { format: FLOAT_LE, rate, channels: 2 };
            let mut error = 0;
            let stream = {
                let new: Symbol<New> = library.get(b"pa_simple_new\0").map_err(|_| missing)?;
                let (name, title): (&CStr, &CStr) = (c"Lunora", if crate::language::english() { c"Music" } else { c"Muzyka" });
                new(null(), name.as_ptr(), PLAYBACK, null(), title.as_ptr(), &spec, null(), &attributes, &mut error)
            };
            if stream.is_null() { Err(tr("Nie można otworzyć urządzenia dźwiękowego.", "Could not open the sound device.").into()) } else { Ok(Card { library, stream, rate }) }
        }
    }
    pub fn lost(&self) -> bool {
        // The server moves the stream to the new device by itself.
        false
    }
    pub fn pending(&self) -> usize {
        let mut error = 0;
        let micros = unsafe { self.library.get::<Latency>(b"pa_simple_get_latency\0").map_or(0, |f| f(self.stream, &mut error)) };
        if error != 0 { 0 } else { (micros.min(2_000_000) * self.rate as u64 / 1_000_000) as usize }
    }
    pub fn write(&mut self, pcm: &[f32]) -> Result<(), String> {
        let mut error = 0;
        let result = unsafe { self.library.get::<Write>(b"pa_simple_write\0").map_or(-1, |f| f(self.stream, pcm.as_ptr().cast(), size_of_val(pcm), &mut error)) };
        if result < 0 { Err(tr("Utracono połączenie z systemem dźwięku.", "The connection to the sound system was lost.").into()) } else { Ok(()) }
    }
    pub fn start(&mut self) -> Result<(), String> {
        Ok(())
    }
    pub fn pause(&mut self) {}
    pub fn flush(&mut self) {
        let mut error = 0;
        if let Ok(flush) = unsafe { self.library.get::<Simple>(b"pa_simple_flush\0") } {
            unsafe { flush(self.stream, &mut error) };
        }
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if let Ok(free) = unsafe { self.library.get::<Free>(b"pa_simple_free\0") } {
            unsafe { free(self.stream) };
        }
    }
}
