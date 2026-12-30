//! Tells screen readers such as Narrator what is in the window, through UI Automation.
//!
//! What there is comes from `app::parts`; here it gets the shape Windows wants. Nothing
//! of this is loaded until a program asks for it.
//!
//! Every part is a child of the window, and known by its number. Windows calls all of
//! this on the thread of the window: see `ProviderOptions_UseComThreading`.

// Their names are those of the Windows SDK.
#![allow(non_upper_case_globals)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::LibraryLoader::GetProcAddress;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, PostMessageW, WM_APP};
use windows::core::{
    BOOL, BSTR, Error, HRESULT, IUnknown, IUnknownImpl, Interface, PCSTR, PCWSTR, Result,
    implement, s, w,
};

use crate::app::App;
use crate::app::parts::{Part, Role, What};
use crate::shell;
use crate::ui::Id;
use crate::window::with;

/// Posted with the number of a part that is to be pressed: whoever asks for that must
/// not have to wait for what comes of it.
pub const WM_PRESS: u32 = WM_APP + 5;

type Return = unsafe extern "system" fn(HWND, WPARAM, LPARAM, *mut c_void) -> LRESULT;
type Host = unsafe extern "system" fn(HWND, *mut *mut c_void) -> HRESULT;
type Raise = unsafe extern "system" fn(*mut c_void, UIA_EVENT_ID) -> HRESULT;
type Notify = unsafe extern "system" fn(
    *mut c_void,
    NotificationKind,
    NotificationProcessing,
    ManuallyDrop<BSTR>,
    ManuallyDrop<BSTR>,
) -> HRESULT;

/// The functions needed from `UIAutomationCore.dll`.
#[derive(Clone, Copy)]
struct Core {
    answer: Return,
    host: Host,
    raise: Raise,
    /// Not in the oldest versions of Windows 10.
    notify: Option<Notify>,
}

/// What was told last.
#[derive(Default, PartialEq)]
struct Told {
    at: i32,
    change: Option<String>,
    toast: Option<String>,
}

thread_local! {
    /// There once somebody listens.
    static CORE: RefCell<Option<Core>> = const { RefCell::new(None) };
    static TOLD: RefCell<Told> = RefCell::default();
}

type Address = unsafe extern "system" fn() -> isize;

fn load() -> Option<Core> {
    // SAFETY: the signatures are those of the Windows SDK. The library stays loaded.
    unsafe {
        let dll = shell::system_library(w!("UIAutomationCore.dll")).ok()?;
        let get = |name: PCSTR| GetProcAddress(dll, name);
        let answer = get(s!("UiaReturnRawElementProvider"))?;
        let host = get(s!("UiaHostProviderFromHwnd"))?;
        let raise = get(s!("UiaRaiseAutomationEvent"))?;
        let notify = get(s!("UiaRaiseNotificationEvent"));
        Some(Core {
            answer: std::mem::transmute::<Address, Return>(answer),
            host: std::mem::transmute::<Address, Host>(host),
            raise: std::mem::transmute::<Address, Raise>(raise),
            notify: notify.map(|f| std::mem::transmute::<Address, Notify>(f)),
        })
    }
}

fn core() -> Option<Core> {
    CORE.with_borrow(|c| *c)
}

pub fn is_heard() -> bool {
    core().is_some()
}

/// Answers `WM_GETOBJECT`. Also returns whether it is the first time: then the texts of
/// the window are not known yet.
pub fn answer(hwnd: HWND, w: WPARAM, l: LPARAM) -> Option<(LRESULT, bool)> {
    if l.0 as i32 != UiaRootObjectId {
        return None;
    }
    let first = !is_heard();
    if first {
        CORE.set(load());
    }
    let core = core()?;
    let root: IRawElementProviderSimple = Root { window: hwnd.into() }.into();
    // SAFETY: the object lives until after the call, which keeps it alive if needed.
    Some((unsafe { (core.answer)(hwnd, w, l, root.as_raw()) }, first))
}

/// The window is about to go.
pub fn leave(hwnd: HWND) {
    if let Some(core) = CORE.take() {
        // SAFETY: this is how Windows is told to let go of everything about it.
        unsafe { (core.answer)(hwnd, WPARAM(0), LPARAM(0), std::ptr::null_mut()) };
    }
}

/// Where the keyboard is has to be told again.
pub fn forget() {
    TOLD.take();
}

/// Tells what has changed since the last time. Not to be called while the state is in
/// use: whoever listens asks about it at once.
pub fn follow(hwnd: HWND) {
    // SAFETY: plain query.
    let front = unsafe { GetForegroundWindow() } == hwnd;
    let Some(core) = core().filter(|_| front) else { return };
    let now = with(hwnd, |a| {
        let all = a.parts();
        let part = a.focused_in(&all);
        Told {
            at: part.map_or(0, |p| p.what.number()),
            change: part.and_then(|p| a.change_of(p)),
            toast: a.toast.clone(),
        }
    });
    let Some(now) = now else { return };
    let (at, moved) = (now.at, TOLD.with_borrow(|t| t.at != now.at));
    let say = TOLD.with_borrow(|t| {
        let change = now.change.clone().filter(|_| !moved && now.change != t.change);
        let toast = now.toast.clone().filter(|_| now.toast != t.toast);
        [change, toast]
    });
    TOLD.set(now);
    let element: IRawElementProviderSimple = Element { window: hwnd.into(), number: at }.into();
    // SAFETY: the object lives until after the calls; the texts are only lent.
    unsafe {
        if moved {
            let _ = (core.raise)(element.as_raw(), UIA_AutomationFocusChangedEventId);
        }
        for text in say.into_iter().flatten() {
            let Some(notify) = core.notify else { continue };
            let (text, id) = (BSTR::from(text), BSTR::from("mite"));
            let _ = notify(
                element.as_raw(),
                NotificationKind_Other,
                NotificationProcessing_ImportantMostRecent,
                std::mem::transmute_copy(&text),
                std::mem::transmute_copy(&id),
            );
        }
    }
}

fn gone() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

/// The answer is that there is none.
fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}

/// From the units of the window to the pixels of the screen.
fn on_screen(hwnd: HWND, r: crate::ui::Rect, scale: f32) -> UiaRect {
    let mut corner = POINT::default();
    // SAFETY: plain query about our own window.
    let _ = unsafe { ClientToScreen(hwnd, &mut corner) };
    let k = f64::from(scale);
    UiaRect {
        left: f64::from(corner.x) + f64::from(r.x) * k,
        top: f64::from(corner.y) + f64::from(r.y) * k,
        width: f64::from(r.w) * k,
        height: f64::from(r.h) * k,
    }
}

// ---- The window ----

/// Its handle, as a number: Windows wants objects that any thread could hold.
#[derive(Clone, Copy)]
struct Window(isize);

impl From<HWND> for Window {
    fn from(hwnd: HWND) -> Self {
        Self(hwnd.0 as isize)
    }
}

impl Window {
    fn get(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    Agile = false
)]
struct Root {
    window: Window,
}

impl Root {
    fn child(
        &self,
        pick: impl FnOnce(&App, &[Part]) -> Option<i32>,
    ) -> Result<IRawElementProviderFragment> {
        let number = with(self.window.get(), |a| pick(a, &a.parts())).flatten();
        number.map_or_else(nothing, |number| Ok(Element { window: self.window, number }.into()))
    }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        nothing()
    }

    fn GetPropertyValue(&self, _: UIA_PROPERTY_ID) -> Result<VARIANT> {
        // Windows knows what there is to say about a window.
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        let core = core().ok_or(E_FAIL)?;
        let mut out = std::ptr::null_mut();
        // SAFETY: the function returns this interface if it succeeds.
        unsafe {
            (core.host)(self.window.get(), &mut out).ok()?;
            Ok(IRawElementProviderSimple::from_raw(out))
        }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.child(|_, all| {
            let part = match direction {
                NavigateDirection_FirstChild => all.first(),
                NavigateDirection_LastChild => all.last(),
                _ => None,
            };
            Some(part?.what.number())
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // That of the window.
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT { x: x as i32, y: y as i32 };
        // SAFETY: plain query about our own window.
        let _ = unsafe { ScreenToClient(self.window.get(), &mut p) };
        self.child(|a, all| {
            let (x, y) = (p.x as f32 / a.scale, p.y as f32 / a.scale);
            let there = all.iter().filter(|p| !p.hidden && p.rect.contains(x, y));
            // What lies on something is smaller, except for a menu.
            let size = |p: &&Part| match p.role {
                Role::MenuItem => 0.0,
                _ => p.rect.w * p.rect.h,
            };
            Some(there.min_by(|a, b| size(a).total_cmp(&size(b)))?.what.number())
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.child(|a, all| Some(a.focused_in(all)?.what.number()))
    }
}

// ---- Everything in it ----

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider,
    IRangeValueProvider,
    IValueProvider,
    Agile = false
)]
struct Element {
    window: Window,
    number: i32,
}

impl Element {
    fn part<R>(&self, f: impl FnOnce(&App, &Part) -> R) -> Result<R> {
        let found = with(self.window.get(), |a| {
            let all = a.parts();
            let part = all.iter().find(|p| p.what.number() == self.number)?;
            Some(f(a, part))
        });
        found.flatten().ok_or_else(gone)
    }

    fn press(&self) -> Result<()> {
        self.part(|_, _| ())?;
        // SAFETY: posting to a window that is gone fails harmlessly.
        unsafe {
            PostMessageW(Some(self.window.get()), WM_PRESS, WPARAM(0), LPARAM(self.number as isize))
        }
    }
}

fn kind(p: &Part) -> UIA_CONTROLTYPE_ID {
    match p.role {
        Role::Content => UIA_ImageControlTypeId,
        Role::Button => UIA_ButtonControlTypeId,
        Role::Switch => UIA_CheckBoxControlTypeId,
        Role::Option => match p.what {
            What::Button(Id::Tab(_) | Id::Topic(_) | Id::Room(_)) => UIA_TabItemControlTypeId,
            _ => UIA_RadioButtonControlTypeId,
        },
        Role::Slider => UIA_SliderControlTypeId,
        Role::Field => UIA_EditControlTypeId,
        Role::Tile => UIA_ListItemControlTypeId,
        Role::MenuItem => UIA_MenuItemControlTypeId,
        Role::Text => UIA_TextControlTypeId,
    }
}

/// Whether there is more to do with a part than to read it.
fn patterns(p: &Part) -> &'static [UIA_PATTERN_ID] {
    match p.role {
        Role::Button | Role::Content => &[UIA_InvokePatternId],
        Role::Switch if p.on.is_some() => &[UIA_TogglePatternId],
        Role::Switch => &[UIA_InvokePatternId],
        Role::Option => &[UIA_SelectionItemPatternId, UIA_InvokePatternId],
        Role::Slider if p.at.is_some() => &[UIA_RangeValuePatternId],
        Role::Field => &[UIA_ValuePatternId, UIA_InvokePatternId],
        Role::Tile if p.on.is_some() => &[UIA_InvokePatternId, UIA_SelectionItemPatternId],
        Role::Tile => &[UIA_InvokePatternId],
        Role::MenuItem if p.on.is_some() => &[UIA_TogglePatternId, UIA_InvokePatternId],
        Role::MenuItem => &[UIA_InvokePatternId],
        Role::Slider | Role::Text => &[],
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        if !self.part(|_, p| patterns(p).contains(&id))? {
            return nothing();
        }
        Ok(match id {
            UIA_InvokePatternId => self.to_interface::<IInvokeProvider>().into(),
            UIA_TogglePatternId => self.to_interface::<IToggleProvider>().into(),
            UIA_SelectionItemPatternId => self.to_interface::<ISelectionItemProvider>().into(),
            UIA_RangeValuePatternId => self.to_interface::<IRangeValueProvider>().into(),
            _ => self.to_interface::<IValueProvider>().into(),
        })
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.part(|a, p| match id {
            UIA_NamePropertyId => VARIANT::from(p.name.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(kind(p).0),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsEnabledPropertyId => VARIANT::from(true),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(p.role != Role::Text),
            UIA_HasKeyboardFocusPropertyId => {
                let all = a.parts();
                VARIANT::from(a.focused_in(&all).is_some_and(|f| f.what == p.what))
            }
            UIA_IsOffscreenPropertyId => VARIANT::from(p.hidden),
            UIA_PositionInSetPropertyId => {
                p.count.map_or_else(VARIANT::default, |(i, _)| VARIANT::from(i as i32))
            }
            UIA_SizeOfSetPropertyId => {
                p.count.map_or_else(VARIANT::default, |(_, n)| VARIANT::from(n as i32))
            }
            UIA_FrameworkIdPropertyId => VARIANT::from(crate::APP_NAME),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if direction == NavigateDirection_Parent {
            return Ok(Root { window: self.window }.into());
        }
        let step = match direction {
            NavigateDirection_NextSibling => 1,
            NavigateDirection_PreviousSibling => -1,
            _ => return nothing(),
        };
        let number = with(self.window.get(), |a| {
            let all = a.parts();
            let at = all.iter().position(|p| p.what.number() == self.number)?;
            Some(all.get(at.checked_add_signed(step)?)?.what.number())
        });
        number
            .flatten()
            .map_or_else(nothing, |number| Ok(Element { window: self.window, number }.into()))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let id = [UiaAppendRuntimeId as i32, self.number];
        // SAFETY: the array has room for both numbers, and Windows deletes it.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, id.len() as u32);
            if array.is_null() {
                return Err(E_FAIL.into());
            }
            for (i, v) in id.iter().enumerate() {
                SafeArrayPutElement(array, &(i as i32), std::ptr::from_ref(v).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.part(|a, p| on_screen(self.window.get(), p.rect, a.scale))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        with(self.window.get(), |a| a.focus_number(self.number)).ok_or_else(gone)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { window: self.window }.into())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.part(|_, p| if p.on == Some(true) { ToggleState_On } else { ToggleState_Off })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        if self.part(|_, p| p.role == Role::Tile)? {
            // To select a file is not to open it.
            return with(self.window.get(), |a| a.focus_number(self.number)).ok_or_else(gone);
        }
        self.press()
    }

    fn AddToSelection(&self) -> Result<()> {
        self.Select()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(Error::from_hresult(HRESULT(UIA_E_INVALIDOPERATION as i32)))
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.part(|_, p| (p.on == Some(true)).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}

/// In percent.
impl IRangeValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        with(self.window.get(), |a| a.set_part(self.number, value as f32 / 100.0)).ok_or_else(gone)
    }

    fn Value(&self) -> Result<f64> {
        self.part(|_, p| f64::from(p.at.unwrap_or(0.0) * 100.0).round())
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }

    fn Maximum(&self) -> Result<f64> {
        Ok(100.0)
    }

    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }

    fn LargeChange(&self) -> Result<f64> {
        Ok(20.0)
    }

    fn SmallChange(&self) -> Result<f64> {
        Ok(5.0)
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> {
        // Typing goes through the keyboard, as for everybody.
        Err(Error::from_hresult(HRESULT(UIA_E_NOTSUPPORTED as i32)))
    }

    fn Value(&self) -> Result<BSTR> {
        self.part(|_, p| BSTR::from(p.text.as_deref().unwrap_or_default()))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}
