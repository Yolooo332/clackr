//! The engine must not allocate while a key is handled.

use clackr::engine::{Key, Rules, Session, Target};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

struct Counting;

thread_local! {
    // Per thread: the test harness allocates on its own threads meanwhile.
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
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
    drop(std::hint::black_box(Box::new(1u8)));
    assert!(ALLOCS.get() > 0, "the counter does not count");
    let before = ALLOCS.get();
    for i in 0..1500u64 {
        let k = match i % 9 {
            7 => Key::Backspace,
            8 => Key::DeleteWord,
            n => Key::Char(keys[n as usize % keys.len()]),
        };
        s.on_key(k, t0 + Duration::from_millis(i * 10));
    }
    assert_eq!(ALLOCS.get(), before);
    assert!(s.presses() > 500);
}
