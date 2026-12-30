//! A fast photo viewer for Windows 11.
//!
//! `window` owns the window and feeds input to `app`, which holds the state.
//! `ui` and `view` compute where things go, `paint` draws them with `gfx`.
//! `loader` runs `decode`, `ocr` and `folder` on background threads, and
//! `shell` talks to the rest of Windows. `cast` shows files on a TV and `search`
//! looks for pictures on the web, both with the help of `web`.
//! `edit` changes pictures, `studio` has that done in the background, `model` runs
//! the networks some of it needs, and `fetch` downloads them.

#![windows_subsystem = "windows"]

mod alike;
mod app;
mod cast;
mod catalog;
mod codes;
mod crash;
mod data;
mod decode;
mod drawing;
mod edit;
mod export;
mod fetch;
mod field;
mod folder;
mod gallery;
mod gfx;
mod i18n;
mod icons;
mod loader;
mod loudness;
mod map;
mod meaning;
mod model;
mod motion;
mod ocr;
mod originals;
mod paint;
mod people;
mod places;
mod printing;
mod remembered;
mod rescue;
mod scenery;
#[cfg(test)]
mod scenes;
mod search;
mod seeker;
mod settings;
mod setup;
mod shell;
mod sizes;
mod sound;
mod strip;
mod studio;
mod trace;
mod ui;
mod update;
mod video;
mod view;
mod voice;
mod web;
mod window;
mod written;

use std::path::PathBuf;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IDYES, MB_ICONERROR, MB_ICONWARNING, MB_YESNO, MessageBoxW, SM_CXSCREEN,
    SM_CYSCREEN,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

use catalog::{Place, Query};
use loader::{Job, Loader};
use setup::Task;

/// Shown to people.
pub const APP_NAME: &str = "Mite";
/// Names the settings folder.
pub const APP_ID: &str = "mite";

fn main() {
    crash::watch();
    let (mut path, mut welcome) = (None, false);
    let (mut task, mut quiet) = (setup::is_setup().then_some(Task::Install), false);
    for arg in std::env::args_os().skip(1) {
        // Prints how long starting took, then exits.
        if arg == "--bench" {
            trace::enable();
        // Shows the window that is there the first time, whatever has been chosen.
        } else if arg == "--welcome" {
            welcome = true;
        // Puts Mite among the programs of the user, or takes it away.
        } else if setup::is_switch(&arg, "install") {
            task = Some(Task::Install);
        } else if setup::is_switch(&arg, "uninstall") {
            task = Some(Task::Remove);
        // Without any window.
        } else if setup::is_switch(&arg, "quiet") {
            quiet = true;
        } else {
            path = Some(PathBuf::from(arg));
        }
    }
    if let Some(task) = task {
        let done = if quiet { quietly(task) } else { run_setup(task) };
        return done.unwrap_or_else(|e| if quiet { std::process::exit(1) } else { fatal(&e) });
    }
    if let Err(e) = run(path, welcome) {
        fatal(&e);
    }
}

fn quietly(task: Task) -> Result<()> {
    // SAFETY: first COM call of this thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    Ok(setup::quietly(task)?)
}

/// A window that is there for nothing else.
fn run_setup(task: Task) -> Result<()> {
    // SAFETY: first COM call of this thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    // As it was, except for what would keep it from being seen or have it do more.
    let mut settings = settings::Settings::load();
    (settings.icons, settings.maximized) = (None, false);
    let dark = settings.scheme.dark().unwrap_or_else(shell::dark_mode);
    let hwnd = window::create(&settings, dark)?;
    let mica = window::set_backdrop(hwnd, settings.backdrop);
    let mica = mica && settings.backdrop != settings::Backdrop::Plain;
    let theme = paint::Theme { dark, accent: shell::accent(dark), mica };
    let motion = settings.motion;
    let strings = i18n::strings(settings.language);
    let mut app = app::App::new(Loader::new((1920, 1080)), strings, theme, settings);
    app.set_motion(motion);
    app.start_setup(task, true);
    window::start(hwnd, app, false)?;
    window::message_loop();
    Ok(())
}

fn run(path: Option<PathBuf>, welcome: bool) -> Result<()> {
    trace::mark("main");
    let mut crash = if trace::enabled() { None } else { crash::take() };
    if let Some(crash) = crash.take_if(|c| c.early) {
        // In a plain box: a window of Mite may be what does not work.
        offer_report(&crash);
    }
    // SAFETY: first COM call of this thread; plain queries.
    let screen = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        (GetSystemMetrics(SM_CXSCREEN) as u32, GetSystemMetrics(SM_CYSCREEN) as u32)
    };

    // Decoding starts before there is even a window.
    let loader = Loader::new(screen);
    let path = path.map(|p| std::path::absolute(&p).unwrap_or(p));
    let settings = settings::Settings::load();
    let gallery = |place| {
        let how = settings.how_at(&place);
        Query {
            place,
            how,
            only: Default::default(),
            by: Default::default(),
            excluded: settings.excluded.clone(),
            known: None,
        }
    };
    let first = match &path {
        Some(p) if p.is_dir() => Job::Gallery(gallery(Place::Folder(p.clone()))),
        Some(p) if folder::is_video(p) => Job::Thumb(p.clone(), loader::THUMBS[0]),
        Some(p) => Job::Preview(p.clone()),
        None => Job::Gallery(gallery(Place::Home)),
    };
    loader.urgent(first.clone());
    if path.is_none() {
        // Much faster than looking through all folders, which goes on meanwhile.
        loader.urgent(Job::Remembered(gallery(Place::Home)));
        loader.warm_up();
    }
    let dark = settings.scheme.dark().unwrap_or_else(shell::dark_mode);
    let hwnd = window::create(&settings, dark)?;
    let painted = window::set_backdrop(hwnd, settings.backdrop);
    let mica = painted && settings.backdrop != settings::Backdrop::Plain;
    trace::mark("window created");

    let theme = paint::Theme { dark, accent: shell::accent(dark), mica };
    let maximized = settings.maximized;
    // Until somebody has answered.
    let welcome = welcome || settings.icons.is_none() && !trace::enabled();
    let motion = settings.motion;
    let mut app = app::App::new(loader, i18n::strings(settings.language), theme, settings);
    app.set_motion(motion);
    app.expect(first);
    if welcome {
        app.start_welcome();
    }
    match path {
        Some(p) => app.open(p),
        None => app.open_gallery(Place::Home),
    }
    if let Some(crash) = crash {
        app.offer_report(crash.link(&windows_version()));
    }
    if !trace::enabled() {
        app.look_for_updates();
    }
    window::start(hwnd, app, maximized)?;
    std::thread::spawn(shell::set_file_icon);
    window::message_loop();
    Ok(())
}

pub fn fonts() -> Result<std::rc::Rc<gfx::Fonts>> {
    gfx::Fonts::new(is_windows_11()).map(std::rc::Rc::new)
}

fn is_windows_11() -> bool {
    about_windows(w!("CurrentBuildNumber")).parse::<u32>().is_ok_and(|build| build >= 22000)
}

/// Such as "25H2, 26200".
fn windows_version() -> String {
    let [name, build] = [w!("DisplayVersion"), w!("CurrentBuildNumber")].map(about_windows);
    format!("{name}, {build}")
}

/// Asks whether to report a crash, without any window of our own.
fn offer_report(crash: &crash::Crash) {
    let s = i18n::strings(settings::Settings::load().language);
    let text = HSTRING::from(format!("{}\n\n{}", s.crashed, s.crashed_note));
    // SAFETY: the strings outlive the call.
    let answer =
        unsafe { MessageBoxW(None, &text, &HSTRING::from(APP_NAME), MB_YESNO | MB_ICONWARNING) };
    if answer == IDYES {
        shell::open_link(Default::default(), &crash.link(&windows_version()));
    }
}

fn about_windows(value: PCWSTR) -> String {
    let mut buf = [0u16; 16];
    let mut len = size_of_val(&buf) as u32;
    // SAFETY: `len` holds the size of `buf` in bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            value,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    let text = String::from_utf16_lossy(&buf);
    if r.is_ok() { text.trim_end_matches('\0').to_owned() } else { String::new() }
}

/// Reports an error there is no way to continue from.
pub fn fatal(e: &windows::core::Error) -> ! {
    // SAFETY: the strings outlive the call.
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), &HSTRING::from(APP_NAME), MB_ICONERROR);
    }
    std::process::exit(1)
}
