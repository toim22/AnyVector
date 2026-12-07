//! Frame profiler for finding what makes a frame slow: `ANYVECTOR_PROF=1 anyvector.exe file.cdr` prints the
//! steps of every frame that took over 25 ms (the time between two `lap` calls goes to the later name).

use std::cell::RefCell;
use std::time::Instant;

struct Prof {
    on: bool,
    start: Instant,
    last: Instant,
    laps: Vec<(&'static str, f64)>,
}

thread_local! {
    static P: RefCell<Prof> = RefCell::new(Prof { on: std::env::var_os("ANYVECTOR_PROF").is_some(), start: Instant::now(), last: Instant::now(), laps: vec![] });
}

pub fn begin() {
    P.with(|p| {
        let mut p = p.borrow_mut();
        if p.on {
            p.start = Instant::now();
            p.last = p.start;
            p.laps.clear();
        }
    });
}

pub fn lap(name: &'static str) {
    P.with(|p| {
        let mut p = p.borrow_mut();
        if p.on {
            let now = Instant::now();
            let ms = (now - p.last).as_secs_f64() * 1000.0;
            p.last = now;
            p.laps.push((name, ms));
        }
    });
}

pub fn end() {
    P.with(|p| {
        let mut p = p.borrow_mut();
        if !p.on {
            return;
        }
        let total = p.start.elapsed().as_secs_f64() * 1000.0;
        if total > 25.0 {
            let mut v = p.laps.clone();
            v.retain(|l| l.1 >= 2.0);
            let parts: Vec<String> = v.iter().map(|(n, ms)| format!("{n} {ms:.0}")).collect();
            eprintln!("frame {total:.0} ms: {}", parts.join(", "));
        }
    });
}
