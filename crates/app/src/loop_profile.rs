//! Opt-in host-loop profiling, enabled with `MIN_NEXT_PROFILE_LOOP=1`.
//!
//! One `info!` line per ~125 ticks reports the average time spent in the tick
//! overall and inside `BrowserEngine::pump`, so idle CPU can be attributed to
//! CEF's message loop or to the GPUI work the loop performs every tick.

use std::sync::OnceLock;
use std::time::Instant;

const REPORT_TICKS: u32 = 125;

struct Window {
    ticks: u32,
    total_us: u128,
    pump_us: u128,
}

impl Window {
    const fn new() -> Self {
        Self {
            ticks: 0,
            total_us: 0,
            pump_us: 0,
        }
    }
}

thread_local! {
    static WINDOW: std::cell::RefCell<Window> = const { std::cell::RefCell::new(Window::new()) };
}

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("MIN_NEXT_PROFILE_LOOP").is_some())
}

pub(crate) fn start() -> Option<Instant> {
    enabled().then(Instant::now)
}

pub(crate) fn pump_ended(start: Option<Instant>) {
    if let Some(start) = start {
        WINDOW.with(|window| window.borrow_mut().pump_us += start.elapsed().as_micros());
    }
}

pub(crate) fn end_tick(start: Option<Instant>) {
    let Some(start) = start else {
        return;
    };
    WINDOW.with(|window| {
        let mut window = window.borrow_mut();
        window.total_us += start.elapsed().as_micros();
        window.ticks += 1;
        if window.ticks >= REPORT_TICKS {
            let ticks = window.ticks as f64;
            tracing::info!(
                "loop: {:.0}us/tick (pump {:.0}us, other {:.0}us)",
                window.total_us as f64 / ticks,
                window.pump_us as f64 / ticks,
                (window.total_us - window.pump_us.min(window.total_us)) as f64 / ticks
            );
            *window = Window::new();
        }
    });
}
