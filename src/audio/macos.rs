//! Core Audio's queue service. The framework is loaded when first needed, since
//! linking to it would slow down every start.

use super::{FADE, Feed, Shared};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[repr(C)]
struct Format {
    rate: f64,
    id: u32,
    flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}

#[repr(C)]
struct Buffer {
    capacity: u32,
    data: *mut c_void,
    size: u32,
    // More follows that is not used here.
}

#[repr(C)]
#[derive(Default)]
struct Stamp {
    sample: f64,
    rest: [u64; 7],
}

type Queue = *mut c_void;
type Callback = unsafe extern "C" fn(*mut c_void, Queue, *mut Buffer);

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

struct Api {
    new: unsafe extern "C" fn(
        *const Format,
        Callback,
        *mut c_void,
        *const c_void,
        *const c_void,
        u32,
        *mut Queue,
    ) -> i32,
    allocate: unsafe extern "C" fn(Queue, u32, *mut *mut Buffer) -> i32,
    enqueue: unsafe extern "C" fn(Queue, *mut Buffer, u32, *const c_void) -> i32,
    start: unsafe extern "C" fn(Queue, *const c_void) -> i32,
    time: unsafe extern "C" fn(Queue, *const c_void, *mut Stamp, *mut u8) -> i32,
    stop: unsafe extern "C" fn(Queue, u8) -> i32,
    dispose: unsafe extern "C" fn(Queue, u8) -> i32,
}

const FRAMEWORK: &CStr = c"/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox";
const RTLD_LAZY: c_int = 1;

/// # Safety
/// `T` must be the type of the function called `name`.
unsafe fn find<T: Copy>(lib: *mut c_void, name: &CStr) -> Result<T, String> {
    assert_eq!(size_of::<T>(), size_of::<*mut c_void>());
    // SAFETY: the handle comes from dlopen and the name ends with NUL.
    let p = unsafe { dlsym(lib, name.as_ptr()) };
    if p.is_null() {
        return Err(format!("no {}", name.to_string_lossy()));
    }
    // SAFETY: not null, and the caller vouches for the type.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&p) })
}

fn api() -> Result<Api, String> {
    // SAFETY: a system framework that stays loaded; the signatures are those of
    // AudioQueue.h.
    unsafe {
        let lib = dlopen(FRAMEWORK.as_ptr(), RTLD_LAZY);
        if lib.is_null() {
            return Err("no audio service".into());
        }
        Ok(Api {
            new: find(lib, c"AudioQueueNewOutput")?,
            allocate: find(lib, c"AudioQueueAllocateBuffer")?,
            enqueue: find(lib, c"AudioQueueEnqueueBuffer")?,
            start: find(lib, c"AudioQueueStart")?,
            time: find(lib, c"AudioQueueGetCurrentTime")?,
            stop: find(lib, c"AudioQueueStop")?,
            dispose: find(lib, c"AudioQueueDispose")?,
        })
    }
}

struct Context {
    feed: Mutex<Feed>,
    enqueue: unsafe extern "C" fn(Queue, *mut Buffer, u32, *const c_void) -> i32,
}

unsafe extern "C" fn refill(user: *mut c_void, queue: Queue, buffer: *mut Buffer) {
    // SAFETY: `user` is the Context in `play`, which outlives the queue, and the
    // queue hands over a buffer it is done with.
    unsafe {
        let cx = &*(user as *const Context);
        let b = &mut *buffer;
        let out = std::slice::from_raw_parts_mut(b.data.cast::<i16>(), b.capacity as usize / 2);
        match cx.feed.lock() {
            Ok(mut feed) => feed.fill(out),
            Err(_) => out.fill(0),
        }
        b.size = b.capacity;
        (cx.enqueue)(queue, buffer, 0, null());
    }
}

const BUFFERS: usize = 3;

pub fn play(feed: Feed, shared: &Shared) -> Result<(), String> {
    let api = api()?;
    let rate = feed.rate();
    let format = Format {
        rate: rate as f64,
        id: u32::from_be_bytes(*b"lpcm"),
        // Signed whole numbers, packed.
        flags: 4 | 8,
        bytes_per_packet: 4,
        frames_per_packet: 1,
        bytes_per_frame: 4,
        channels: 2,
        bits: 16,
        reserved: 0,
    };
    let cx = Box::new(Context { feed: Mutex::new(feed), enqueue: api.enqueue });
    let user = (&raw const *cx).cast_mut().cast::<c_void>();
    let check = |what, status| match status {
        0 => Ok(()),
        e => Err(format!("no sound: {what} gave {e}")),
    };
    let mut queue: Queue = null_mut();
    // SAFETY: everything passed lives until the queue is disposed of below.
    unsafe {
        check("queue", (api.new)(&format, refill, user, null(), null(), 0, &mut queue))?;
        let begin = || {
            for _ in 0..BUFFERS {
                let mut b = null_mut();
                check("buffer", (api.allocate)(queue, rate / 40 * 4, &mut b))?;
                refill(user, queue, b);
            }
            check("start", (api.start)(queue, null()))
        };
        let result = begin();
        while result.is_ok() && !shared.stopping() {
            std::thread::sleep(Duration::from_millis(30));
            let mut now = Stamp::default();
            let at = Instant::now();
            if (api.time)(queue, null(), &mut now, null_mut()) == 0 && now.sample > 0.0 {
                shared.heard(at, Duration::from_secs_f64(now.sample / rate as f64));
            }
        }
        if result.is_ok() {
            std::thread::sleep(FADE + Duration::from_millis(100));
        }
        (api.stop)(queue, 1);
        (api.dispose)(queue, 1);
        drop(cx);
        result
    }
}
