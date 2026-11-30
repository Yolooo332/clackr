//! The engine must not allocate while a key is handled.

use clackr::engine::{Key, Rules, Session, Target};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
fn on_key_never_allocates() {
    let target = Target::prose(&"some words to type ".repeat(100));
    let mut s = Session::new(target, Rules::default(), false);
    let t0 = Instant::now();
    let keys = ['s', 'o', 'm', 'x', ' ', 'q'];
    let before = ALLOCS.load(Ordering::Relaxed);
    for i in 0..1500u64 {
        let k = match i % 9 {
            7 => Key::Backspace,
            8 => Key::DeleteWord,
            n => Key::Char(keys[n as usize % keys.len()]),
        };
        s.on_key(k, t0 + Duration::from_millis(i * 10));
    }
    assert_eq!(ALLOCS.load(Ordering::Relaxed), before);
    assert!(s.presses() > 500);
}
