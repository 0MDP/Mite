//! The window: Mica, a title bar of our own, input, and the effects the
//! application asks for.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

use crate::app::parts::FocusKey;
use crate::app::{Action, App, EditCursor, Effect, PrintStep, Step, Timer};
use crate::field::{Edit, Step as Caret};
use crate::gfx::{self, Composition, Fonts, Gfx, Kind};
use crate::loader::WM_LOADED;
use crate::settings::{Backdrop, Settings};
use crate::ui::{self, Id, Press};
use crate::video::{Player, WM_PREPARED, WM_VIDEO};
use crate::voice::{self, WM_PRESS};
use crate::{icons, setup, shell, trace};

/// How long the window waits for its first picture before it appears without.
const FIRST_PICTURE: Duration = Duration::from_millis(60);
/// Height of the strip at the top edge that resizes the window.
const RESIZE_EDGE: i32 = 5;

/// Posted when the graphics card is ready; `lParam` owns the boxed device. Zero
/// if there is none.
const WM_DEVICE: u32 = WM_APP + 2;

/// What outlives a renderer.
struct Output {
    composition: Composition,
    fonts: Rc<Fonts>,
}

thread_local! {
    static OUTPUT: RefCell<Option<Output>> = const { RefCell::new(None) };
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// When each timer is due. Windows only delivers its own timers while there is
    /// nothing to draw, so while a video plays they are looked after here.
    static DUE: RefCell<Vec<(Timer, Instant)>> = const { RefCell::new(Vec::new()) };
    /// The settings as they were when they were read or written last.
    static SAVED: RefCell<Option<Settings>> = const { RefCell::new(None) };
    /// Style and placement to go back to from full screen, and where its contents were.
    static WINDOWED: RefCell<Option<(isize, WINDOWPLACEMENT, POINT)>> = const { RefCell::new(None) };
}

/// Runs `f` on the state, then carries out the effects it asked for.
/// `None` if the state is in use, which means Windows called us from inside
/// one of our own calls; such messages get the default treatment.
pub(crate) fn with<R>(hwnd: HWND, f: impl FnOnce(&mut App) -> R) -> Option<R> {
    let (result, effects) = APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        let result = f(app);
        if std::mem::take(&mut app.dirty) {
            // SAFETY: only marks the window for repainting.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        }
        Some((result, std::mem::take(&mut app.effects)))
    })?;
    for e in effects {
        run(hwnd, e);
    }
    Some(result)
}

fn run(hwnd: HWND, effect: Effect) {
    let mut ok = true;
    // SAFETY: all calls are made on our own live window, from its thread.
    unsafe {
        match effect {
            Effect::Close => {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            Effect::Minimize => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            Effect::ToggleMaximize => {
                let how = if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                let _ = ShowWindow(hwnd, how);
            }
            Effect::ToggleFullscreen => toggle_fullscreen(hwnd),
            Effect::Title(t) => {
                let _ = SetWindowTextW(hwnd, &HSTRING::from(t));
            }
            Effect::SetTimer(t, d) => {
                SetTimer(Some(hwnd), t as usize, d.as_millis() as u32, None);
                set_due(t, Some(Instant::now() + d));
            }
            Effect::StopTimer(t) => {
                let _ = KillTimer(Some(hwnd), t as usize);
                set_due(t, None);
            }
            Effect::Capture(true) => {
                SetCapture(hwnd);
            }
            Effect::Capture(false) => {
                let _ = ReleaseCapture();
            }
            Effect::ShowOpenDialog => {
                let label = with(hwnd, |a| a.s.pictures).unwrap_or_default();
                if let Some(p) = shell::open_dialog(hwnd, label) {
                    with(hwnd, |a| a.open(p));
                }
            }
            Effect::AskPicture => {
                let label = with(hwnd, |a| a.s.pictures).unwrap_or_default();
                if let Some(p) = shell::open_dialog(hwnd, label) {
                    with(hwnd, |a| a.borrow_from(p));
                }
            }
            Effect::Revert(path) => {
                ok = shell::revert(hwnd, &path);
                if ok {
                    with(hwnd, |a| a.on_reverted(&path));
                }
            }
            Effect::AskFolder => {
                if let Some(dir) = shell::folder_dialog(hwnd) {
                    with(hwnd, |a| a.exclude(dir));
                }
            }
            Effect::DropIcons { tell } => {
                if !icons::delete() && tell {
                    with(hwnd, |a| a.notify(a.s.icons_stay));
                }
            }
            Effect::Install { on_desktop } => {
                let exe = setup::install(on_desktop).ok();
                with(hwnd, |a| a.on_installed(exe));
            }
            Effect::Uninstall { forget } => {
                let done = setup::remove(forget).is_ok();
                with(hwnd, |a| a.on_removed(done));
            }
            Effect::Launch(exe) => ok = setup::launch(&exe).is_ok(),
            Effect::MakeDefault => {
                // The installed copy is known already, and is the better choice.
                let known = setup::is_there() && !setup::is_installed();
                ok = (known || setup::introduce().is_ok())
                    && shell::open_link(hwnd, setup::DEFAULT_APPS);
            }
            Effect::SaveSettings => save_settings(hwnd),
            Effect::Save(s) => {
                let saved = shell::save(hwnd, &s);
                ok = saved.is_ok();
                with(hwnd, |a| a.on_saved(s.path, saved.ok().flatten()));
            }
            Effect::Recycle(files) => {
                let gone = shell::recycle(hwnd, &files);
                with(hwnd, |a| a.on_recycled(gone));
                for p in files.iter().filter(|p| !p.exists()) {
                    with(hwnd, |a| a.on_deleted(p));
                }
                with(hwnd, |a| a.resume_video());
            }
            Effect::Destroy(files) => {
                shell::destroy(hwnd, &files);
                for p in files.iter().filter(|p| !p.exists()) {
                    with(hwnd, |a| a.on_deleted(p));
                }
                with(hwnd, |a| a.resume_video());
            }
            Effect::Restore(files) => {
                let back = shell::restore(&files);
                with(hwnd, |a| a.on_restored(&back));
            }
            Effect::Edit(p) => ok = shell::edit(hwnd, &p),
            Effect::OpenLink(url) => ok = shell::open_link(hwnd, &url),
            Effect::LookForDevices => drop(with(hwnd, |a| a.loader.look_for_devices())),
            Effect::AskDriver => {
                // It is not held while the driver asks.
                let ask = with(hwnd, |a| a.driver_question()).flatten();
                if let Some(mode) = ask.and_then(|ask| ask(hwnd)) {
                    with(hwnd, |a| a.on_driver_answer(mode));
                }
            }
            Effect::PrinterSettings => ok = shell::open_link(hwnd, "ms-settings:printers"),
            Effect::Share(p) => ok = shell::share(hwnd, &p).is_ok(),
            Effect::Reveal(p) => ok = shell::reveal(&p),
            Effect::Properties(p) => ok = shell::properties(hwnd, &p),
            Effect::Wallpaper(p) => {
                ok = shell::set_wallpaper(&p);
                if ok {
                    with(hwnd, |a| a.notify(a.s.wallpaper_set));
                }
            }
            Effect::ListHandlers(p) => {
                let list = shell::handlers(&p);
                with(hwnd, |a| a.show_handlers(list));
            }
            Effect::OpenWith(h, p) => ok = shell::open_with(&h, &p),
            Effect::OpenWithDialog(p) => shell::open_with_dialog(hwnd, &p),
            Effect::Backdrop(b) => {
                ok = set_backdrop(hwnd, b);
                if ok {
                    with(hwnd, |a| a.set_backdrop(b));
                    save_settings(hwnd);
                }
            }
            Effect::Frame { dark } => set_dark_frame(hwnd, dark),
            Effect::CopyText(t, message) => {
                ok = shell::copy_text(hwnd, &t);
                if ok {
                    with(hwnd, |a| a.notify(message));
                }
            }
            Effect::Paste => {
                if let Some(t) = shell::paste_text(hwnd) {
                    with(hwnd, |a| a.type_text(&t));
                }
            }
            Effect::DragOut(files) => {
                // Dropped here again, they would be opened.
                DragAcceptFiles(hwnd, false);
                ok = shell::drag(hwnd, &files).is_ok();
                DragAcceptFiles(hwnd, true);
                // Where the pointer is now, nobody has told us.
                with(hwnd, |a| a.on_mouse_leave());
            }
            Effect::CopyFiles(files, pixels) => {
                ok = shell::copy_picture(hwnd, &files, pixels.as_ref());
                if ok {
                    with(hwnd, |a| a.notify(a.s.copied));
                }
            }
            Effect::Prepare(p) => {
                let g = |a: &mut App| {
                    let g = a.gfx.as_ref().filter(|g| g.kind == Kind::Hardware);
                    g.map(|g| g.device.clone())
                };
                let device = with(hwnd, g).flatten();
                let window = hwnd.0 as isize;
                std::thread::spawn(move || {
                    // SAFETY: the thread ends COM only together with itself.
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let hwnd = HWND(window as _);
                    let player = Player::new(hwnd, &p, device, false);
                    let made = Box::into_raw(Box::new((p, player)));
                    let l = LPARAM(made as isize);
                    // SAFETY: taken back at once if the window is gone.
                    if PostMessageW(Some(hwnd), WM_PREPARED, WPARAM(0), l).is_err() {
                        drop(Box::from_raw(made));
                    }
                });
            }
            Effect::Play(p) => {
                let device = |a: &mut App| {
                    let g = a.gfx.as_ref().filter(|g| g.kind == Kind::Hardware);
                    (g.map(|g| g.device.clone()), a.starts())
                };
                let (device, start) = with(hwnd, device).unwrap_or_default();
                // Some videos can be decoded only without the graphics card.
                let player = Player::new(hwnd, &p, device, start);
                with(hwnd, |a| a.on_player(p, player));
            }
            Effect::KeepAwake => {
                SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
            }
        }
    }
    if !ok {
        with(hwnd, |a| a.notify(a.s.failed));
    }
}

fn set_due(t: Timer, at: Option<Instant>) {
    DUE.with_borrow_mut(|due| {
        due.retain(|(other, _)| *other != t);
        due.extend(at.map(|at| (t, at)));
    });
}

/// Timers whose message has not come although it is time.
fn overdue() -> Vec<Timer> {
    let now = Instant::now();
    DUE.with_borrow(|due| due.iter().filter(|(_, at)| *at <= now).map(|(t, _)| *t).collect())
}

unsafe fn toggle_fullscreen(hwnd: HWND) {
    // SAFETY: called with our own live window.
    unsafe {
        let back = WINDOWED.with(|w| w.borrow_mut().take());
        let on = back.is_none();
        let screen = monitor(hwnd).rcMonitor;
        let mut corner = back.map(|b| b.2).unwrap_or_default();
        if on {
            let _ = ClientToScreen(hwnd, &mut corner);
        }
        with(hwnd, |a| {
            // From one corner to the other, on the way there and back.
            let k = if on { 1.0 } else { -1.0 } / a.scale;
            let away = (corner.x - screen.left, corner.y - screen.top);
            a.leap((away.0 as f32 * k, away.1 as f32 * k));
            a.fullscreen = on;
            a.menu = None;
            a.controls = false;
        });
        let flags = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
        if let Some((style, place, _)) = back {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style);
            let _ = SetWindowPlacement(hwnd, &place);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                flags | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        } else {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let mut place = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ = GetWindowPlacement(hwnd, &mut place);
            WINDOWED.with(|w| *w.borrow_mut() = Some((style, place, corner)));
            let frame = (WS_OVERLAPPEDWINDOW | WS_MAXIMIZE).0 as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
            let r = screen;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, w, h, flags);
        }
        with(hwnd, |a| {
            a.maximized = IsZoomed(hwnd).as_bool();
            a.relayout();
        });
    }
}

fn monitor(hwnd: HWND) -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is valid and carries its size.
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info
}

fn set_dwm<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: T) -> bool {
    // SAFETY: pointer and size describe `value`.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute,
            &value as *const T as *const _,
            size_of::<T>() as u32,
        )
        .is_ok()
    }
}

fn set_dark_frame(hwnd: HWND, dark: bool) {
    set_dwm(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, BOOL::from(dark));
}

/// Asks DWM to paint the backdrop. Mica needs Windows 11 22H2 or later.
pub fn set_backdrop(hwnd: HWND, b: Backdrop) -> bool {
    let kind = match b {
        Backdrop::Plain => DWMSBT_NONE,
        Backdrop::Mica => DWMSBT_MAINWINDOW,
        Backdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
    };
    // Where DWM does not know the attribute, windows are plain anyway.
    set_dwm(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, kind) || b == Backdrop::Plain
}

pub fn create(settings: &Settings, dark: bool) -> Result<HWND> {
    // SAFETY: the class name and procedure stay valid for the whole process.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("MiteWindow");
        // Resource 1 is the application icon, see build.rs.
        let icon = |side| {
            LoadImageW(Some(instance), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_SHARED)
                .map(|h| HICON(h.0))
                .unwrap_or_default()
        };
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: icon(GetSystemMetrics(SM_CXICON)),
            hIconSm: icon(GetSystemMetrics(SM_CXSMICON)),
            lpszClassName: class,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            // All drawing goes through DirectComposition; a GDI surface would
            // only hide the backdrop.
            WS_EX_NOREDIRECTIONBITMAP,
            class,
            &HSTRING::from(crate::APP_NAME),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance),
            None,
        )?;
        place(hwnd, settings);
        set_dark_frame(hwnd, dark);
        DragAcceptFiles(hwnd, true);
        Ok(hwnd)
    }
}

/// Restores the last size and position, unless that is off screen now.
fn place(hwnd: HWND, s: &Settings) {
    // SAFETY: called with our own live window.
    unsafe {
        let rect = s.window.map(|[left, top, right, bottom]| RECT { left, top, right, bottom });
        let visible = rect.filter(|r| {
            // The title bar has to be reachable.
            let grip = POINT { x: (r.left + r.right) / 2, y: r.top + 20 };
            !MonitorFromPoint(grip, MONITOR_DEFAULTTONULL).is_invalid()
        });
        let r = visible.unwrap_or_else(|| {
            let area = monitor(hwnd).rcWork;
            let k = GetDpiForWindow(hwnd) as f32 / 96.0;
            let (aw, ah) = (area.right - area.left, area.bottom - area.top);
            let w = ((1240.0 * k) as i32).min(aw * 9 / 10);
            let h = ((820.0 * k) as i32).min(ah * 9 / 10);
            let (left, top) = (area.left + (aw - w) / 2, area.top + (ah - h) / 2);
            RECT { left, top, right: left + w, bottom: top + h }
        });
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, flags);
    }
}

/// Gets the graphics card ready, which can take longer than everything else.
/// Until it is done, Windows makes others wait who want to draw something.
fn prepare_device(hwnd: HWND) {
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        // Without a usable graphics card, drawing simply stays in software.
        let device = gfx::create_device(Kind::Hardware);
        let device = device.map_or(0, |d| Box::into_raw(Box::new(d)) as isize);
        // SAFETY: the receiver takes ownership; if the window is gone, so is
        // the process in a moment.
        let _ =
            unsafe { PostMessageW(Some(HWND(window as _)), WM_DEVICE, WPARAM(0), LPARAM(device)) };
    });
}

/// Connects state and window, draws the first frame and shows the window.
pub fn start(hwnd: HWND, app: App, maximized: bool) -> Result<()> {
    app.loader.attach(hwnd);
    SAVED.with(|s| *s.borrow_mut() = Some(app.settings()));
    APP.with(|a| *a.borrow_mut() = Some(app));
    let output = Output { composition: Composition::new(hwnd)?, fonts: crate::fonts()? };
    OUTPUT.with(|o| *o.borrow_mut() = Some(output));
    use_renderer(hwnd, Kind::Software, &gfx::create_device(Kind::Software)?)?;
    trace::mark("renderer ready");
    // Many thumbnails arrive much sooner if this does not get in their way.
    let gallery = with(hwnd, |a| a.browsing) == Some(true);
    if !gallery {
        prepare_device(hwnd);
    }
    measure(hwnd);

    // Appearing with the picture looks better than appearing without it, and
    // decoding has been running since before the window existed.
    let begun = Instant::now();
    while begun.elapsed() < FIRST_PICTURE {
        with(hwnd, |a| a.on_loaded());
        let ready = |a: &mut App| {
            if a.setup {
                return true;
            }
            if a.browsing {
                return a.gallery.loaded && a.thumbs_ready();
            }
            let poster = a.is_video() && a.current.as_ref().is_some_and(|p| a.thumb(p).is_some());
            poster || a.picture().is_some() || a.error().is_some()
        };
        if with(hwnd, ready) == Some(true) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    render(hwnd);
    if gallery {
        prepare_device(hwnd);
    }
    // SAFETY: shows our own window.
    unsafe {
        let _ = ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = SetForegroundWindow(hwnd);
    }
    trace::mark("window shown");
    Ok(())
}

pub fn message_loop() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is valid; standard message loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Takes over the current client size and DPI.
fn measure(hwnd: HWND) {
    let mut r = RECT::default();
    // SAFETY: `r` is valid; the window is ours.
    let (dpi, zoomed) = unsafe {
        let _ = GetClientRect(hwnd, &mut r);
        (GetDpiForWindow(hwnd), IsZoomed(hwnd).as_bool())
    };
    with(hwnd, |a| {
        a.maximized = zoomed;
        a.resize((r.right.max(1) as u32, r.bottom.max(1) as u32), dpi as f32 / 96.0);
    });
}

fn render(hwnd: HWND) {
    if draw(hwnd).is_err() {
        recover(hwnd);
    }
    voice::follow(hwnd);
}

/// Draws one frame. An error means the graphics device is lost.
fn draw(hwnd: HWND) -> Result<()> {
    let drawn = with(hwnd, |a| {
        let mut moving = a.step();
        // Taken out so that painting can borrow the rest.
        let Some(mut g) = a.gfx.take() else { return Ok(()) };
        if voice::is_heard() {
            g.listen();
        }
        let drawn = g.begin(a.size, a.scale * 96.0).and_then(|()| {
            a.paint(&g);
            g.heard().into_iter().for_each(|words| a.note_words(words));
            moving |= a.flow.end_frame();
            g.end(moving)
        });
        a.gfx = Some(g);
        a.dirty = moving || a.counts_down();
        if a.picture().is_some() {
            trace::first_picture();
        }
        drawn
    });
    drawn.unwrap_or(Ok(()))
}

/// Draws a complete frame with a new renderer and only then puts it on
/// screen, so that the change cannot be seen.
fn use_renderer(hwnd: HWND, kind: Kind, device: &ID3D11Device) -> Result<()> {
    let fonts = OUTPUT.with(|o| o.borrow().as_ref().map(|o| o.fonts.clone()));
    let Some(fonts) = fonts else { return Ok(()) };
    let g = Gfx::new(kind, device, fonts)?;
    with(hwnd, |a| a.set_renderer(g));
    measure(hwnd);
    draw(hwnd)?;
    let shown = with(hwnd, |a| {
        OUTPUT.with(|o| match (o.borrow().as_ref(), &a.gfx) {
            (Some(o), Some(g)) => o.composition.show(g),
            _ => Ok(()),
        })
    });
    shown.unwrap_or(Ok(()))
}

/// The graphics device disappears when its driver is updated or crashes.
fn recover(hwnd: HWND) {
    for kind in [Kind::Hardware, Kind::Software] {
        std::thread::sleep(Duration::from_millis(100));
        if gfx::create_device(kind).and_then(|d| use_renderer(hwnd, kind, &d)).is_ok() {
            return;
        }
    }
    crate::fatal(&windows::core::Error::from_hresult(DXGI_ERROR_DEVICE_REMOVED));
}

fn save_settings(hwnd: HWND) {
    if with(hwnd, |a| a.setup) == Some(true) {
        return;
    }
    let mut place =
        WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // Closed from full screen: remember the window it was before.
    let known = WINDOWED.with(|w| w.borrow().as_ref().map(|(_, p, _)| *p));
    // SAFETY: `place` is valid and carries its size.
    let known =
        known.or_else(|| unsafe { GetWindowPlacement(hwnd, &mut place).ok().map(|()| place) });
    let Some(p) = known else { return };
    // Workspace coordinates exclude a taskbar at the top or left.
    let m = monitor(hwnd);
    let (dx, dy) = (m.rcWork.left - m.rcMonitor.left, m.rcWork.top - m.rcMonitor.top);
    let r = p.rcNormalPosition;
    let maximized = p.showCmd == SW_SHOWMAXIMIZED.0 as u32
        || (p.showCmd == SW_SHOWMINIMIZED.0 as u32 && p.flags.contains(WPF_RESTORETOMAXIMIZED));
    if let Some(settings) = with(hwnd, |a| a.settings()) {
        let window = Some([r.left + dx, r.top + dy, r.right + dx, r.bottom + dy]);
        let before = SAVED.with(|s| s.replace(Some(settings.clone()))).unwrap_or_default();
        Settings { window, maximized, ..settings }.save(&before);
    }
}

/// Folders that were hidden or shown again in another window are so here, too.
fn learn_hidden(hwnd: HWND) {
    let Some(there) = Settings::read() else { return };
    // It is enough to be asked in one window how pictures are to be scanned.
    let learn = |s: &mut Settings| {
        s.scan = s.scan.or(there.scan);
        s.find_text = s.find_text.or(there.find_text);
    };
    SAVED.with(|s| s.borrow_mut().as_mut().map(learn));
    with(hwnd, |a| a.learn_scan(there.scan, there.find_text));
    let there = there.excluded;
    let ours = with(hwnd, |a| a.excluded.clone());
    let unchanged = SAVED.with(|s| s.borrow().as_ref().map(|s| s.excluded.clone())) == ours;
    if unchanged && ours.as_ref() != Some(&there) {
        SAVED.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                s.excluded.clone_from(&there);
            }
        });
        with(hwnd, |a| a.set_excluded(there));
    }
}

fn point(l: LPARAM) -> POINT {
    POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }
}

/// Client pixels to layout units.
fn units(hwnd: HWND, p: POINT) -> (f32, f32) {
    let k = with(hwnd, |a| a.scale).unwrap_or(1.0);
    (p.x as f32 / k, p.y as f32 / k)
}

fn screen_units(hwnd: HWND, l: LPARAM) -> (f32, f32) {
    let mut p = point(l);
    // SAFETY: `p` is valid; the window is ours.
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    units(hwnd, p)
}

fn track_leave(hwnd: HWND, flags: TRACKMOUSEEVENT_FLAGS) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: flags,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: `t` is valid and carries its size.
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

fn caption_button(hit: WPARAM) -> Option<Id> {
    match hit.0 as u32 {
        HTMINBUTTON => Some(Id::Minimize),
        HTMAXBUTTON => Some(Id::Maximize),
        HTCLOSE => Some(Id::Close),
        _ => None,
    }
}

fn hit_test(hwnd: HWND, l: LPARAM) -> u32 {
    let (x, y) = screen_units(hwnd, l);
    with(hwnd, |a| {
        if a.fullscreen {
            return HTCLIENT;
        }
        if !a.maximized && y < RESIZE_EDGE as f32 {
            return match x {
                x if x < 10.0 => HTTOPLEFT,
                x if x > a.width() - 10.0 => HTTOPRIGHT,
                _ => HTTOP,
            };
        }
        // On a maximised window the buttons reach the screen edges, where the
        // pointer lands when it is simply pushed into the corner.
        let close = a.layout.rect(Id::Close).unwrap_or_default();
        let edge = (close.right() - 1.0, close.y);
        let (x, y) = if a.maximized { (x.min(edge.0), y.max(edge.1)) } else { (x, y) };
        match a.layout.hit(x, y) {
            // These answers are what makes Windows offer its snap layouts.
            Some(Id::Minimize) => HTMINBUTTON,
            Some(Id::Maximize) => HTMAXBUTTON,
            Some(Id::Close) => HTCLOSE,
            None if y < ui::TITLE_H && a.menu.is_none() => HTCAPTION,
            _ => HTCLIENT,
        }
    })
    .unwrap_or(HTCLIENT)
}

fn key_action(key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> Option<Action> {
    Some(match (key, ctrl, shift, alt) {
        (VK_LEFT | VK_PRIOR | VK_BACK, false, _, false) => Action::Go(-1),
        (VK_RIGHT | VK_NEXT | VK_SPACE, false, _, false) => Action::Go(1),
        (VK_HOME, false, _, false) => Action::First,
        (VK_END, false, _, false) => Action::Last,
        (VK_DELETE, false, false, false) => Action::Delete,
        (VK_ESCAPE, ..) => Action::Escape,
        (VK_F11, ..) | (VK_F, false, _, false) | (VK_RETURN, false, _, false) => Action::Fullscreen,
        (VK_RETURN, false, _, true) => Action::Properties,
        (VK_F5, ..) => Action::Slideshow,
        (VK_OEM_PLUS | VK_ADD, _, _, false) => Action::ZoomStep(1.25),
        (VK_OEM_MINUS | VK_SUBTRACT, _, _, false) => Action::ZoomStep(1.0 / 1.25),
        (VK_0 | VK_NUMPAD0, _, _, false) => Action::Fit,
        (VK_1 | VK_NUMPAD1, _, _, false) => Action::ZoomTo(1.0),
        (VK_R, _, false, false) => Action::Rotate(1),
        (VK_R, _, true, false) => Action::Rotate(3),
        (VK_C, true, false, false) => Action::Copy,
        (VK_C, true, true, false) => Action::CopyPath,
        (VK_A, true, false, false) => Action::PickAll,
        (VK_O, true, _, false) => Action::OpenFile,
        (VK_F, true, _, false) => Action::Search,
        (VK_L, true, _, false) => Action::EditPath,
        (VK_L, false, _, false) => Action::Repeat,
        (VK_Z, true, false, false) => Action::Undo,
        (VK_Z, true, true, false) | (VK_Y, true, _, false) => Action::Redo,
        (VK_B, false, _, false) => Action::Draw,
        (VK_P, true, _, false) => Action::Print,
        (VK_E, true, _, false) => Action::Reveal,
        (VK_S, true, _, false) => Action::SaveAs,
        (VK_B, true, _, false) => Action::Wallpaper,
        (VK_OEM_COMMA, true, _, false) => Action::Settings,
        (VK_W, true, _, false) => Action::Close,
        (VK_E, false, _, false) => Action::Edit,
        (VK_I, false, _, false) => Action::Info,
        (VK_O, false, _, false) => Action::Ocr,
        (VK_T, false, _, false) => Action::Filmstrip,
        (VK_H, false, _, false) => Action::TrayToggle,
        (VK_G, false, _, false) => Action::Gallery,
        _ => return None,
    })
}

/// Keys that mean something else in the gallery.
fn gallery_key(key: VIRTUAL_KEY) -> Option<Action> {
    Some(match key {
        VK_UP => Action::Row(-1),
        VK_DOWN => Action::Row(1),
        VK_RETURN | VK_SPACE => Action::Open,
        VK_BACK => Action::Up,
        _ => return None,
    })
}

/// Keys that mean something else for a video.
fn video_key(key: VIRTUAL_KEY, shift: bool) -> Option<Action> {
    Some(match key {
        VK_SPACE => Action::PlayPause,
        VK_LEFT if shift => Action::Skip(-5.0),
        VK_RIGHT if shift => Action::Skip(5.0),
        VK_UP => Action::Louder(0.05),
        VK_DOWN => Action::Louder(-0.05),
        VK_M => Action::Mute,
        _ => return None,
    })
}

/// What a key does only while the path is typed. Returns whether it was used.
fn path_key(a: &mut App, key: VIRTUAL_KEY) -> bool {
    match key {
        VK_UP => drop(a.menu_key(-1, false)),
        VK_DOWN => drop(a.menu_key(1, false)),
        VK_RETURN if a.menu.as_ref().is_some_and(|m| m.selected.is_some()) => {
            a.menu_key(0, true);
        }
        VK_RETURN => a.enter_path(),
        VK_TAB => a.complete_path(),
        VK_ESCAPE => a.leave_search(false),
        _ => return false,
    }
    true
}

/// What a key does while something is typed. `None` if it
/// means the same as always; otherwise whether Windows is to ignore it.
fn search_key(
    a: &mut App,
    key: VIRTUAL_KEY,
    (ctrl, shift, alt): (bool, bool, bool),
) -> Option<bool> {
    let edit = match (key, ctrl) {
        _ if alt => return Some(false),
        (VK_LEFT, false) => Edit::Go(Caret::Left, shift),
        (VK_RIGHT, false) => Edit::Go(Caret::Right, shift),
        (VK_LEFT, true) => Edit::Go(Caret::WordLeft, shift),
        (VK_RIGHT, true) => Edit::Go(Caret::WordRight, shift),
        (VK_HOME, _) => Edit::Go(Caret::Start, shift),
        (VK_END, _) => Edit::Go(Caret::End, shift),
        (VK_C | VK_X, true) if a.copy_typed() => {
            if key == VK_X {
                a.edit_text(Edit::Delete);
            }
            return Some(true);
        }
        (VK_BACK, word) => Edit::Back { word },
        (VK_DELETE, _) => Edit::Delete,
        (VK_A, true) => Edit::SelectAll,
        (VK_V, true) => {
            a.effects.push(Effect::Paste);
            return Some(true);
        }
        (VK_ESCAPE, _) => {
            match a.search.text().is_empty() {
                true => a.leave_search(false),
                false => a.act(Action::ClearSearch),
            }
            return Some(true);
        }
        (VK_RETURN | VK_DOWN | VK_TAB, _) => {
            a.leave_search(true);
            return Some(true);
        }
        (VK_PRIOR | VK_NEXT, _) | (_, true) => return None,
        (k, _) if (VK_F1.0..=VK_F24.0).contains(&k.0) => return None,
        // Arrives as text, in another message.
        _ => return Some(false),
    };
    a.edit_text(edit);
    Some(true)
}

/// What a key does while the window for saving is open.
fn export_key(a: &mut App, key: VIRTUAL_KEY, ctrl: bool, shift: bool) {
    let step = match key {
        VK_UP => -1,
        VK_DOWN => 1,
        _ => 0,
    };
    match key {
        VK_ESCAPE => a.act(Action::Escape),
        VK_UP | VK_DOWN | VK_RETURN if a.menu_key(step, key == VK_RETURN) => {}
        VK_RETURN => a.act(Action::Export(Step::Save { copy: false })),
        VK_UP | VK_DOWN => {}
        _ if a.typing() => drop(search_key(a, key, (ctrl, shift, false))),
        _ => {}
    }
}

/// The same while one chooses how to print.
fn printing_key(a: &mut App, key: VIRTUAL_KEY) {
    let step = match key {
        VK_UP => -1,
        VK_DOWN => 1,
        _ => 0,
    };
    match key {
        VK_ESCAPE => a.act(Action::Escape),
        VK_UP | VK_DOWN | VK_RETURN if a.menu_key(step, key == VK_RETURN) => {}
        VK_RETURN => a.act(Action::Printing(PrintStep::Press(Press::Go))),
        VK_ADD | VK_OEM_PLUS | VK_UP => a.act(Action::Printing(PrintStep::Press(Press::More))),
        VK_SUBTRACT | VK_OEM_MINUS | VK_DOWN => {
            a.act(Action::Printing(PrintStep::Press(Press::Fewer)));
        }
        _ => {}
    }
}

/// What a key does while a picture is edited.
fn editor_key(a: &mut App, key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
    let (step, enter) = match key {
        VK_UP => (-1, false),
        VK_DOWN | VK_TAB => (1, false),
        VK_RETURN => (0, true),
        _ => (0, false),
    };
    if (step != 0 || enter) && a.menu_key(step, enter) {
        return true;
    }
    let action = match key {
        VK_SPACE => {
            a.hold_original(true);
            return true;
        }
        VK_LEFT | VK_DOWN => Action::Go(-1),
        VK_RIGHT | VK_UP => Action::Go(1),
        VK_S if ctrl && shift => Action::Keep { copy: true },
        VK_S if ctrl => Action::Keep { copy: false },
        _ => match key_action(key, ctrl, shift, false) {
            // Leafing through the pictures would lose what one has done.
            Some(Action::Go(_)) | None => return false,
            Some(action) => action,
        },
    };
    if action != Action::Escape {
        a.menu = None;
    }
    a.act(action);
    true
}

fn on_key(hwnd: HWND, key: VIRTUAL_KEY) -> bool {
    // SAFETY: plain query.
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0.into()) } < 0;
    let (ctrl, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
    with(hwnd, |a| {
        let focus = match key {
            _ if ctrl || alt => None,
            VK_TAB => Some(FocusKey::Tab { back: shift }),
            VK_RETURN | VK_SPACE => Some(FocusKey::Press),
            VK_LEFT | VK_DOWN if !shift => Some(FocusKey::Step(-1.0)),
            VK_RIGHT | VK_UP if !shift => Some(FocusKey::Step(1.0)),
            VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_ESCAPE => Some(FocusKey::Away),
            _ => None,
        };
        if focus.is_some_and(|key| a.focus_key(key)) {
            return true;
        }
        if let Some(q) = a.question.as_ref().filter(|_| !alt) {
            let usual = !q.prefers_no();
            match key {
                VK_ESCAPE => a.act(Action::Escape),
                VK_RETURN => a.act(Action::Answer(usual)),
                VK_SPACE => a.act(Action::NotAgain),
                _ => {}
            }
            return true;
        }
        if a.welcome.is_some() && !alt {
            match key {
                VK_ESCAPE => a.act(Action::Escape),
                VK_RETURN => a.act(Action::Onward),
                _ => {}
            }
            return true;
        }
        if a.prefs.is_some() && !alt {
            match key {
                VK_ESCAPE | VK_BACK => a.act(Action::Escape),
                VK_OEM_COMMA if ctrl => a.act(Action::Settings),
                VK_W if ctrl => a.act(Action::Close),
                VK_UP => a.act(Action::Go(-1)),
                VK_DOWN => a.act(Action::Go(1)),
                VK_PRIOR => a.scroll_settings(4.0),
                VK_NEXT => a.scroll_settings(-4.0),
                _ => {}
            }
            return true;
        }
        if a.export.is_some() && !alt {
            export_key(a, key, ctrl, shift);
            return true;
        }
        if a.printing.is_some() && !alt {
            printing_key(a, key);
            return true;
        }
        if a.editor.is_some() && !alt {
            return editor_key(a, key, ctrl, shift);
        }
        if a.path.active && !alt && path_key(a, key) {
            return true;
        }
        if a.who.active && !alt && matches!(key, VK_RETURN | VK_TAB | VK_DOWN | VK_ESCAPE) {
            a.end_name(key != VK_ESCAPE);
            return true;
        }
        if a.browsing && ctrl && key == VK_V && !a.typing() {
            // Most likely a path.
            a.act(Action::EditPath);
        }
        if a.typing()
            && let Some(used) = search_key(a, key, (ctrl, shift, alt))
        {
            return used;
        }
        let (step, enter) = match key {
            VK_UP => (-1, false),
            VK_DOWN | VK_TAB => (1, false),
            VK_RETURN => (0, true),
            _ => (0, false),
        };
        if (step != 0 || enter) && a.menu_key(step, enter) {
            return true;
        }
        let special = match () {
            _ if ctrl || alt => None,
            _ if a.browsing => gallery_key(key),
            _ if a.is_video() => video_key(key, shift),
            _ => None,
        };
        let action = match special.or_else(|| key_action(key, ctrl, shift, alt)) {
            // Not a neighbour, but a screen further.
            Some(Action::Go(_)) if a.browsing && matches!(key, VK_PRIOR | VK_NEXT) => {
                a.page(if key == VK_NEXT { 1.0 } else { -1.0 });
                return true;
            }
            Some(Action::Copy) if a.shows_text() => Action::CopyPicked,
            Some(action) => action,
            None => return false,
        };
        if action != Action::Escape {
            a.menu = None;
        }
        a.act(action);
        true
    })
    .unwrap_or(false)
}

fn dropped(drop: HDROP) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    // SAFETY: the handle came with WM_DROPFILES and is released here, once.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let files = (0..count)
            .map(|i| {
                let mut buf = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]))
            })
            .collect();
        DragFinish(drop);
        files
    }
}

extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match handle(hwnd, msg, w, l) {
        Some(r) => r,
        // SAFETY: forwards the message unchanged.
        None => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

/// `None` leaves the message to Windows.
fn handle(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    const DONE: Option<LRESULT> = Some(LRESULT(0));
    match msg {
        WM_NCCALCSIZE if w.0 != 0 => {
            // Keep the borders Windows needs for resizing and the shadow, but
            // give the area of the title bar to the client.
            // SAFETY: with a non-zero wParam, lParam points to this structure.
            unsafe {
                let params = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
                if !style.contains(WS_THICKFRAME) {
                    return DONE; // Full screen: no frame at all.
                }
                let top = params.rgrc[0].top;
                DefWindowProcW(hwnd, msg, w, l);
                params.rgrc[0].top = top;
                if IsZoomed(hwnd).as_bool() {
                    // Maximised windows extend past the screen by their border.
                    let dpi = GetDpiForWindow(hwnd);
                    params.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                }
            }
            DONE
        }
        WM_NCHITTEST => {
            // SAFETY: asks Windows about the borders it still owns.
            let border = unsafe { DefWindowProcW(hwnd, msg, w, l) };
            if border.0 as u32 != HTCLIENT {
                return Some(border);
            }
            Some(LRESULT(hit_test(hwnd, l) as isize))
        }
        WM_NCMOUSEMOVE => {
            track_leave(hwnd, TME_LEAVE | TME_NONCLIENT);
            with(hwnd, |a| a.on_caption_hover(caption_button(w)));
            None
        }
        WM_NCMOUSELEAVE => {
            with(hwnd, |a| a.on_caption_hover(None));
            None
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            with(hwnd, |a| {
                a.menu = None;
                a.dirty = true;
            });
            let id = caption_button(w)?;
            with(hwnd, |a| a.pressed = Some(id));
            DONE
        }
        WM_NCLBUTTONUP => {
            let id = caption_button(w)?;
            with(hwnd, |a| {
                if a.pressed.take() == Some(id)
                    && let Some(action) = a.button_action(id)
                {
                    a.act(action);
                }
            });
            DONE
        }
        WM_GETMINMAXINFO => {
            // SAFETY: lParam points to this structure.
            unsafe {
                let k = GetDpiForWindow(hwnd) as f32 / 96.0;
                let info = &mut *(l.0 as *mut MINMAXINFO);
                info.ptMinTrackSize =
                    POINT { x: ((ui::MIN_W + 16.0) * k) as i32, y: ((ui::MIN_H + 8.0) * k) as i32 };
            }
            DONE
        }
        WM_SIZE => {
            with(hwnd, |a| a.set_minimized(w.0 as u32 == SIZE_MINIMIZED));
            if w.0 as u32 != SIZE_MINIMIZED {
                measure(hwnd);
                // At once: waiting for WM_PAINT would show stretched content.
                render(hwnd);
            }
            DONE
        }
        WM_DPICHANGED => {
            // SAFETY: lParam points to the suggested window rectangle.
            unsafe {
                let r = *(l.0 as *const RECT);
                let (cx, cy) = (r.right - r.left, r.bottom - r.top);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, r.left, r.top, cx, cy, flags);
            }
            measure(hwnd);
            DONE
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            // SAFETY: tells Windows the area is up to date, before drawing it,
            // so that an animation can ask for the next frame.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            render(hwnd);
            for t in overdue() {
                with(hwnd, |a| a.on_timer(t));
            }
            DONE
        }
        WM_DEVICE => {
            if l.0 == 0 {
                with(hwnd, |a| a.allow_video());
                return DONE;
            }
            // SAFETY: boxed by the thread that posted the message.
            let device = unsafe { Box::from_raw(l.0 as *mut ID3D11Device) };
            trace::mark("graphics card ready");
            if use_renderer(hwnd, Kind::Hardware, &device).is_err() {
                recover(hwnd);
            }
            with(hwnd, |a| a.allow_video());
            trace::mark("graphics card in use");
            trace::finish();
            DONE
        }
        WM_GETOBJECT => {
            let (answer, first) = voice::answer(hwnd, w, l)?;
            if first {
                // Without a frame, the texts are not known yet.
                render(hwnd);
            }
            Some(answer)
        }
        WM_PRESS => {
            with(hwnd, |a| a.press_number(l.0 as i32));
            DONE
        }
        WM_LOADED => {
            with(hwnd, |a| a.on_loaded());
            DONE
        }
        WM_PREPARED => {
            // SAFETY: boxed by the thread that posted the message.
            let made = unsafe { Box::from_raw(l.0 as *mut (PathBuf, Result<Player>)) };
            with(hwnd, |a| a.on_prepared(made.0, made.1));
            DONE
        }
        WM_VIDEO => {
            // Drawing asks the player for news.
            with(hwnd, |a| a.dirty |= a.video.is_some());
            DONE
        }
        WM_TIMER => {
            let t = Timer::ALL.into_iter().find(|t| *t as usize == w.0)?;
            with(hwnd, |a| a.on_timer(t));
            DONE
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd, TME_LEAVE);
            let (x, y) = units(hwnd, point(l));
            with(hwnd, |a| a.on_mouse_move(x, y));
            DONE
        }
        WM_MOUSELEAVE => {
            with(hwnd, |a| a.on_mouse_leave());
            DONE
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = units(hwnd, point(l));
            with(hwnd, |a| {
                a.ctrl = w.0 as u32 & MK_CONTROL.0 != 0;
                a.shift = w.0 as u32 & MK_SHIFT.0 != 0;
                match msg {
                    WM_LBUTTONDOWN => a.on_mouse_down(x, y),
                    _ => a.on_double_click(x, y),
                }
            });
            DONE
        }
        WM_LBUTTONUP => {
            let (x, y) = units(hwnd, point(l));
            with(hwnd, |a| a.on_mouse_up(x, y));
            DONE
        }
        WM_RBUTTONUP => {
            let (x, y) = units(hwnd, point(l));
            with(hwnd, |a| a.on_right_click(x, y));
            DONE
        }
        WM_CAPTURECHANGED => {
            with(hwnd, |a| a.on_capture_lost());
            DONE
        }
        // Also over the empty parts of the title bar.
        WM_XBUTTONUP | WM_NCXBUTTONUP => {
            let back = (w.0 >> 16) as u16 == XBUTTON1;
            with(hwnd, |a| a.on_side_button(back));
            Some(LRESULT(1))
        }
        WM_MOUSEWHEEL => {
            let (x, y) = screen_units(hwnd, l);
            let ticks = f32::from((w.0 >> 16) as i16) / WHEEL_DELTA as f32;
            let shift = w.0 as u32 & MK_SHIFT.0 != 0;
            let ctrl = w.0 as u32 & MK_CONTROL.0 != 0;
            with(hwnd, |a| a.on_wheel(x, y, ticks, shift, ctrl));
            DONE
        }
        WM_SETCURSOR if l.0 as u32 & 0xffff == HTCLIENT => {
            let (hide, shape) = with(hwnd, |a| {
                let shape = match a.hover {
                    Some(Id::Search | Id::Path | Id::PersonName | Id::Side(_)) => Some(IDC_IBEAM),
                    Some(Id::Credit | Id::Terms | Id::CodeCard | Id::FaceCard) => Some(IDC_HAND),
                    Some(Id::MapCredit) => Some(IDC_HAND),
                    Some(Id::Canvas) if a.is_mapped() => a.lit_at().map(|_| IDC_HAND),
                    Some(Id::Canvas) if a.on_letters() => Some(IDC_IBEAM),
                    // The size of the pen is drawn instead.
                    Some(Id::Canvas) if a.pen_shown() => return (true, None),
                    Some(Id::Canvas) if a.editor.is_some() => match a.edit_cursor() {
                        EditCursor::Usual => None,
                        EditCursor::Hidden => return (true, None),
                        EditCursor::Cross => Some(IDC_CROSS),
                        EditCursor::Move => Some(IDC_SIZEALL),
                        EditCursor::Wide => Some(IDC_SIZEWE),
                        EditCursor::High => Some(IDC_SIZENS),
                        EditCursor::Falling => Some(IDC_SIZENWSE),
                        EditCursor::Rising => Some(IDC_SIZENESW),
                    },
                    Some(Id::FilmGrip) => Some(IDC_SIZENS),
                    Some(Id::PanelEdge) => Some(IDC_SIZEWE),
                    Some(Id::Panel) if a.points_at_fact() => Some(IDC_HAND),
                    _ => None,
                };
                (a.fullscreen && !a.controls && !a.board.open, shape)
            })?;
            // SAFETY: no cursor hides it; the class cursor is the default.
            (hide || shape.is_some()).then(|| unsafe {
                let shape = shape.filter(|_| !hide);
                SetCursor(shape.and_then(|s| LoadCursorW(None, s).ok()));
                LRESULT(1)
            })
        }
        // Held down, it would close one thing after the other.
        WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 && l.0 & (1 << 30) != 0 => DONE,
        WM_KEYDOWN | WM_SYSKEYDOWN => on_key(hwnd, VIRTUAL_KEY(w.0 as u16)).then_some(LRESULT(0)),
        WM_KEYUP if w.0 as u16 == VK_SPACE.0 => {
            with(hwnd, |a| a.hold_original(false));
            None
        }
        WM_CHAR => {
            let c = char::from_u32(w.0 as u32).filter(|c| !c.is_control());
            if let Some(c) = c {
                with(hwnd, |a| a.type_text(c.encode_utf8(&mut [0; 4])));
            }
            DONE
        }
        // Without this, Alt+Enter beeps after it has been handled.
        WM_SYSCHAR if w.0 == 13 => DONE,
        WM_DROPFILES => {
            let files = dropped(HDROP(w.0 as _));
            with(hwnd, |a| a.on_drop(files));
            DONE
        }
        WM_ACTIVATE => {
            let active = w.0 & 0xffff != 0;
            if active {
                learn_hidden(hwnd);
                voice::forget();
            }
            with(hwnd, |a| {
                a.hold_original(false);
                if active { a.refresh() } else { a.forget_prepared() }
            });
            None
        }
        WM_DEVICECHANGE if matches!(w.0 as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) => {
            // Perhaps a USB stick.
            with(hwnd, |a| a.browsing.then(|| a.refresh()));
            None
        }
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            if let Some(dark) = with(hwnd, |a| {
                a.set_theme();
                a.set_motion(a.motion);
                a.theme.dark
            }) {
                set_dark_frame(hwnd, dark);
            }
            None
        }
        WM_CLOSE => {
            if with(hwnd, |a| a.may_close()) == Some(false) {
                // SAFETY: the question has to be seen; the window is ours.
                unsafe {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                }
                return DONE;
            }
            save_settings(hwnd);
            None
        }
        WM_DESTROY => {
            voice::leave(hwnd);
            if let Some(mut app) = APP.with(|a| a.borrow_mut().take()) {
                app.leave_tv();
                if app.updater.restart {
                    let shown = app.current.take().filter(|_| !app.browsing);
                    let _ = setup::restart(shown.as_deref());
                }
            }
            OUTPUT.with(|o| o.borrow_mut().take());
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
            DONE
        }
        _ => None,
    }
}
