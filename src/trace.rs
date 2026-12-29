//! Start-up timing for `--bench`: milliseconds since the process was created.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

static ON: AtomicBool = AtomicBool::new(false);

pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

fn since_start() -> f64 {
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    let [mut created, mut a, mut b, mut c] = [FILETIME::default(); 4];
    // SAFETY: all pointers are valid for the calls.
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut created, &mut a, &mut b, &mut c);
        GetSystemTimePreciseAsFileTime()
    };
    ticks(now).saturating_sub(ticks(created)) as f64 / 10_000.0
}

pub fn mark(what: &str) {
    if ON.load(Ordering::Relaxed) {
        println!("{:7.1} ms  {what}", since_start());
    }
}

/// Called after every frame that contains the picture.
pub fn first_picture() {
    static SEEN: OnceLock<()> = OnceLock::new();
    if ON.load(Ordering::Relaxed) && SEEN.set(()).is_ok() {
        mark("picture drawn");
    }
}

/// Starting is complete: ends a `--bench` run.
pub fn finish() {
    if ON.load(Ordering::Relaxed) {
        std::process::exit(0);
    }
}
