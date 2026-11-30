//! The wave out service.

use super::{FADE, Feed, Shared};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

#[repr(C, packed)]
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    align: u16,
    bits: u16,
    extra: u16,
}

#[repr(C)]
struct Header {
    data: *mut u8,
    len: u32,
    recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut c_void,
    reserved: usize,
}

#[repr(C)]
struct Time {
    kind: u32,
    value: u32,
    rest: u32,
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn waveOutOpen(
        out: *mut *mut c_void,
        device: u32,
        format: *const Format,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> u32;
    fn waveOutPrepareHeader(out: *mut c_void, header: *mut Header, size: u32) -> u32;
    fn waveOutUnprepareHeader(out: *mut c_void, header: *mut Header, size: u32) -> u32;
    fn waveOutWrite(out: *mut c_void, header: *mut Header, size: u32) -> u32;
    fn waveOutGetPosition(out: *mut c_void, time: *mut Time, size: u32) -> u32;
    fn waveOutReset(out: *mut c_void) -> u32;
    fn waveOutClose(out: *mut c_void) -> u32;
}

const DEFAULT_DEVICE: u32 = u32::MAX;
const TIME_SAMPLES: u32 = 2;
const DONE: u32 = 1;
const BUFFERS: usize = 5;
const SIZE: u32 = size_of::<Header>() as u32;

pub fn play(mut feed: Feed, shared: &Shared) -> Result<(), String> {
    let rate = feed.rate();
    let format = Format {
        tag: 1,
        channels: 2,
        rate,
        bytes_per_second: rate * 4,
        align: 4,
        bits: 16,
        extra: 0,
    };
    let mut out = null_mut();
    // SAFETY: plain values; `out` is written only on success.
    let e = unsafe { waveOutOpen(&mut out, DEFAULT_DEVICE, &format, 0, 0, 0) };
    if e != 0 {
        return Err(format!("no sound device ({e})"));
    }
    let frames = rate as usize / 40;
    let mut sound = vec![vec![0i16; frames * 2]; BUFFERS];
    let mut heads: Vec<Header> = sound
        .iter_mut()
        .map(|b| Header {
            data: b.as_mut_ptr().cast(),
            len: (b.len() * 2) as u32,
            recorded: 0,
            user: 0,
            flags: 0,
            loops: 0,
            next: null_mut(),
            reserved: 0,
        })
        .collect();
    // SAFETY: the headers and what they point to stay where they are until the
    // device is closed, and a buffer is written to only while it is not queued.
    unsafe {
        let mut result = Ok(());
        for h in &mut heads {
            if waveOutPrepareHeader(out, h, SIZE) != 0 {
                result = Err("no sound buffers".to_string());
            }
            h.flags |= DONE;
        }
        let mut until = None;
        while result.is_ok() {
            for (h, b) in heads.iter_mut().zip(&mut sound) {
                // The device sets this flag from its own thread.
                if std::ptr::read_volatile(&raw const h.flags) & DONE == 0 {
                    continue;
                }
                feed.fill(b);
                h.flags &= !DONE;
                if waveOutWrite(out, h, SIZE) != 0 {
                    result = Err("sound stopped".to_string());
                }
            }
            let end = FADE + Duration::from_millis(150);
            if shared.stopping() && Instant::now() > *until.get_or_insert(Instant::now() + end) {
                break;
            }
            let mut t = Time { kind: TIME_SAMPLES, value: 0, rest: 0 };
            let at = Instant::now();
            let ok = waveOutGetPosition(out, &mut t, size_of::<Time>() as u32) == 0;
            if ok && t.kind == TIME_SAMPLES && t.value > 0 {
                shared.heard(at, Duration::from_secs_f64(t.value as f64 / rate as f64));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        waveOutReset(out);
        for h in &mut heads {
            waveOutUnprepareHeader(out, h, SIZE);
        }
        waveOutClose(out);
        result
    }
}
