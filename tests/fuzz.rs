//! Random taps, long presses, rotations and Escapes all over the app, to
//! catch panics no scripted test thought of. Needs the comics folder:
//! `cargo test --release --test fuzz -- --ignored`; `SEED=n` replays one run.

use std::time::Duration;

use dfui::{Bench, Event};

fn run(seed: u64, steps: usize) {
    let mut x = seed.wrapping_mul(6364136223846793005) ^ 0x9e37_79b9_7f4a_7c15;
    let mut rnd = move |n: u64| {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (x >> 33) % n
    };
    let shelf = comics::shelf::Shelf::temporary(vec![comics::library::default_root()]);
    let mut b = Bench::new(comics::Comics::new(shelf), (1200.0, 800.0));
    let mut size = (1200.0f32, 800.0f32);
    for step in 0..steps {
        let r = rnd(100);
        let what = if r < 6 {
            size = (size.1, size.0);
            b.resize(size);
            format!("rotate to {size:?}")
        } else if r < 14 {
            b.event(Event::Back);
            "Escape".into()
        } else {
            // A quarter of taps go to the header, which random taps would miss.
            let (px, py) = match r < 30 {
                true => ([34.0, size.0 - 130.0, size.0 - 82.0][rnd(3) as usize], 30.0),
                false => (rnd(size.0 as u64) as f32, rnd(size.1 as u64) as f32),
            };
            b.event(Event::PointerDown { x: px, y: py });
            let long = rnd(5) == 0;
            if long {
                b.advance(Duration::from_millis(600));
            }
            b.event(Event::PointerUp { x: px, y: py });
            format!("{} at {px},{py}", if long { "long press" } else { "tap" })
        };
        eprintln!("{step}: {what}");
        b.advance(Duration::from_millis(50 + rnd(400)));
    }
}

#[test]
#[ignore]
fn random_use_never_panics() {
    let config = std::env::temp_dir().join(format!("comics-fuzz-{}", std::process::id()));
    // SAFETY: set before any other thread starts; progress goes there, not
    // to the real config.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &config) };
    match std::env::var("SEED").ok().and_then(|s| s.parse().ok()) {
        Some(seed) => run(seed, 400),
        None => (1..=3).for_each(|seed| run(seed, 400)),
    }
    let _ = std::fs::remove_dir_all(config);
}
