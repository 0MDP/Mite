//! Leaves a report behind when Mite crashes, and offers to send it the next time.
//!
//! Nothing is sent by itself: the form for problems on GitHub opens with the report
//! in it, and whoever has seen it can post it or not. It names no files.
//!
//! The functions are given as addresses in `mite.exe`. With the symbols from the same
//! release, `llvm-symbolizer --relative-address --obj=mite.exe 0x1234` tells where in
//! the code that is.

use std::ffi::c_void;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, RtlCaptureStackBackTrace,
    SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Threading::SetThreadStackGuarantee;
use windows::core::PCWSTR;

use crate::data;

const FILE: &str = "crash.txt";
/// Where it goes once it has been offered.
const SEEN: &str = "last crash.txt";
const FORM: &str = "https://github.com/0MDP/Mite/issues/new?template=1-bug.yml";
/// Windows opens no links that are much longer.
const LONGEST: usize = 1900;
/// Crashes in the first seconds are likely to happen again before there is a window to
/// ask in.
const EARLY: u64 = 8;

static STARTED: OnceLock<Instant> = OnceLock::new();

pub struct Crash {
    text: String,
    /// It happened right after the start.
    pub early: bool,
}

/// From now on, a crash leaves a report.
pub fn watch() {
    let _ = STARTED.set(Instant::now());
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!("{}:{}", short(l.file()), l.line()));
        let words = info.payload();
        let text = words.downcast_ref::<String>().map(String::as_str);
        let what = text.or(words.downcast_ref::<&str>().copied()).unwrap_or("?");
        leave(&format!("panic at {}: {}", at.unwrap_or_default(), without_paths(what)));
        usual(info);
    }));
    // SAFETY: the function lives as long as the program. Some room is kept for it in
    // case the stack is what has run out.
    unsafe {
        let mut room = 64 << 10;
        let _ = SetThreadStackGuarantee(&mut room);
        SetUnhandledExceptionFilter(Some(on_exception));
    }
}

unsafe extern "system" fn on_exception(e: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes both structures, and they live until this returns.
    let record = unsafe { e.as_ref().and_then(|e| e.ExceptionRecord.as_ref()) };
    if let Some(r) = record {
        let at = place(r.ExceptionAddress);
        leave(&format!("exception {:#010x} at {at}", r.ExceptionCode.0));
    }
    // Windows does what it always does.
    EXCEPTION_CONTINUE_SEARCH
}

fn leave(what: &str) {
    // The first one is the cause of the others.
    static LEFT: AtomicBool = AtomicBool::new(false);
    if LEFT.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(dir) = data::folder() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(FILE), report(what));
}

fn report(what: &str) -> String {
    let after = STARTED.get().map_or(0, |t| t.elapsed().as_secs());
    let thread = std::thread::current();
    let mut s = format!(
        "Mite {} {}\nafter {after} s, thread {}\n{what}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        thread.name().unwrap_or("?"),
    );
    let mut frames = [std::ptr::null_mut::<c_void>(); 48];
    // SAFETY: the length is that of the array.
    let n = unsafe { RtlCaptureStackBackTrace(1, &mut frames, None) };
    for at in &frames[..usize::from(n)] {
        let _ = writeln!(s, "{}", place(*at));
    }
    s
}

/// The library an address is in, and how far from its start.
fn place(at: *const c_void) -> String {
    let (mut module, mut name) = (HMODULE::default(), [0; 520]);
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with these flags, any address will do.
    let n = unsafe {
        match GetModuleHandleExW(how, PCWSTR(at as _), &mut module) {
            Ok(()) => GetModuleFileNameW(Some(module), &mut name) as usize,
            Err(_) => return format!("{at:p}"),
        }
    };
    let path = PathBuf::from(String::from_utf16_lossy(&name[..n]));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("{name}+{:#x}", at as usize - module.0 as usize)
}

/// Source files of others are in a folder of whoever has built the program.
fn short(file: &str) -> &str {
    file.rsplit_once("registry").map_or(file, |(_, rest)| rest)
}

/// Names of files and folders are nobody's business.
fn without_paths(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let starts = |s: &str| {
        let b = s.as_bytes();
        s.starts_with("\\\\")
            || b.len() > 2
                && b[0].is_ascii_alphabetic()
                && b[1] == b':'
                && matches!(b[2], b'\\' | b'/')
    };
    while let Some(c) = rest.chars().next() {
        if starts(rest) {
            out.push_str("<path>");
            rest = &rest[rest.find(['"', '\n']).unwrap_or(rest.len())..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// What is left from the last time. It is offered only once.
pub fn take() -> Option<Crash> {
    take_from(&data::folder()?)
}

fn take_from(dir: &Path) -> Option<Crash> {
    let file = dir.join(FILE);
    let text = std::fs::read_to_string(&file).ok()?;
    if std::fs::rename(&file, dir.join(SEEN)).is_err() {
        std::fs::remove_file(&file).ok()?;
    }
    let after = text.split_once("after ").and_then(|(_, s)| s.split(' ').next()?.parse().ok());
    Some(Crash { early: after.is_some_and(|s: u64| s < EARLY), text })
}

impl Crash {
    /// Opens the form with everything that is known.
    pub fn link(&self, windows: &str) -> String {
        let version = self.text.split(' ').nth(1).unwrap_or_default();
        let mut url = format!(
            "{FORM}&title=Crash&version={}&windows={}&report=",
            encoded(version),
            encoded(windows)
        );
        // Whole lines only: the first ones say the most.
        for line in self.text.lines() {
            let line = encoded(line) + "%0A";
            if url.len() + line.len() > LONGEST {
                break;
            }
            url += &line;
        }
        url
    }
}

fn encoded(s: &str) -> String {
    let one = |b: u8| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    };
    s.bytes().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_offered_once() {
        let dir = std::env::temp_dir().join(format!("mite-crash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(take_from(&dir).is_none());
        std::fs::write(dir.join(FILE), report("panic at src\\app.rs:1: oh & no")).unwrap();
        let crash = take_from(&dir).unwrap();
        assert!(crash.early && take_from(&dir).is_none());
        assert!(crash.text.contains(".exe+0x"), "{}", crash.text);
        let link = crash.link("11 26300.1");
        assert!(link.len() <= LONGEST && link.contains("oh%20%26%20no%0A"));
        assert!(link.contains(concat!(
            "&version=",
            env!("CARGO_PKG_VERSION"),
            "&windows=11%2026300.1&"
        )));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reports_name_no_files() {
        let s = "called on Err: \"C:\\\\Users\\\\Max\\\\my cat.jpg\" at ratio 1:2, D:/a b";
        assert_eq!(without_paths(s), "called on Err: \"<path>\" at ratio 1:2, <path>");
        assert_eq!(without_paths("\\\\nas\\photos\\я.png\nnext"), "<path>\nnext");
        assert_eq!(short("C:\\u\\.cargo\\registry\\src\\x\\lib.rs"), "\\src\\x\\lib.rs");
    }
}
