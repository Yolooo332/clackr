use clackr::engine::{Key, Rules, Session, Target};
use clackr::ui::bench::Rig;
use clackr::ui::typing::Layout;
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::time::Instant;

fn text(words: usize) -> Target {
    Target::prose(&"another little word ".repeat(words / 3 + 1))
}

fn bench(c: &mut Criterion) {
    let now = Instant::now();
    c.bench_function("engine on_key", |b| {
        b.iter_batched_ref(
            || Session::new(text(200), Rules::default(), false),
            |s| {
                for k in ['a', 'n', 'o', 't', 'x', ' ', 'l', 'i', 't', 't'] {
                    s.on_key(Key::Char(k), now);
                }
            },
            BatchSize::SmallInput,
        )
    });
    c.bench_function("layout 200 words", |b| {
        let s = Session::new(text(200), Rules::default(), false);
        b.iter(|| Layout::default().update(&s, 76, 0, false))
    });
    for (w, h) in [(80, 24), (200, 60)] {
        let mut rig = Rig::new(w, h, std::io::sink());
        c.bench_function(&format!("key to frame {w}x{h}"), |b| b.iter(|| rig.key()));
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
