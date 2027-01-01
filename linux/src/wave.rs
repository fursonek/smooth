//! Monitor the specifically named sink via pipewire-pulse. Never open the
//! default recording source. Nothing is saved or sent except five amplitudes.
use crate::audio::BANDS;
use std::{
    ffi::{c_char, c_void, CString},
    io::{self, Write},
    ptr::null,
};
const N: usize = 1024;
include!(concat!(env!("OUT_DIR"), "/spectrum.rs"));
#[repr(C)]
struct Format {
    sample: i32,
    rate: u32,
    channels: u8,
}
#[link(name = "libpulse-simple.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn pa_simple_new(
        server: *const c_char,
        app: *const c_char,
        dir: i32,
        dev: *const c_char,
        name: *const c_char,
        spec: *const Format,
        map: *const c_void,
        attr: *const c_void,
        error: *mut i32,
    ) -> *mut c_void;
    fn pa_simple_read(s: *mut c_void, data: *mut c_void, size: usize, error: *mut i32) -> i32;
    fn pa_simple_free(s: *mut c_void);
}
pub fn listen(name: String) -> io::Result<()> {
    if !name.ends_with(".monitor") || name.len() < 9 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = CString::new(name)?;
    let format = Format { sample: 5, rate: 32000, channels: 1 }; // PA_SAMPLE_FLOAT32LE
    let mut err = 0;
    let stream = unsafe { pa_simple_new(null(), c"Smooth output meter".as_ptr(), 2, name.as_ptr(), c"Playback spectrum".as_ptr(), &format, null(), null(), &mut err) };
    if stream.is_null() {
        return Ok(());
    }
    let mut block = [0f32; N];
    let mut dance = Dance::default();
    let mut out = io::stdout().lock();
    while unsafe { pa_simple_read(stream, block.as_mut_ptr().cast(), size_of_val(&block), &mut err) } >= 0 {
        let db = if block.iter().all(|v| *v == 0.) { [SILENCE; BANDS] } else { bands(&block, 0, format.rate as f32) };
        if let Some(v) = dance.step(db) {
            if writeln!(out, "{v:?}").is_err() {
                break;
            }
        }
    }
    unsafe { pa_simple_free(stream) };
    Ok(())
}
