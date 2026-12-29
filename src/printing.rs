//! Puts photos on paper: which printers there are, what they can do, where the photos
//! are on a sheet, and the printing itself.
//!
//! Everything that asks a printer runs on a thread of its own, because some of them take
//! seconds to answer. Lengths are in millimetres unless it says otherwise.

mod ticket;

use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_CANCELLED, GetLastError, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::Graphics::Printing::*;
use windows::Win32::Storage::Xps::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::decode::{self, Pixels};
use crate::export::{self, Format, Plan};
use crate::ui::Rect;

/// Between photos on the same sheet, so that they can be cut out.
const APART: f32 = 4.0;
/// Finer than this cannot be seen on paper, but takes much longer.
const MOST_DPI: f32 = 300.0;
const INCH: f32 = 25.4;

/// How large a photo is to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Page,
    /// The shorter and the longer side, in centimetres.
    Cm(u8, u8),
}

impl Size {
    pub const ALL: [Self; 4] = [Self::Page, Self::Cm(13, 18), Self::Cm(10, 15), Self::Cm(9, 13)];
}

/// From the edge of the paper.
pub const MARGINS: [u8; 4] = [0, 5, 10, 20];
pub const MOST_COPIES: u16 = 99;

/// Where the photos are on the sheets.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheets {
    pub page: (f32, f32),
    /// All that fit on a sheet, from the top left.
    pub cells: Vec<Rect>,
    pub count: usize,
}

impl Sheets {
    /// How many photos are on this one, if there are so many in all.
    pub fn on(&self, sheet: usize, copies: usize) -> usize {
        copies.saturating_sub(sheet * self.cells.len()).min(self.cells.len())
    }
}

/// `wide` tells whether the photo is wider than it is high.
pub fn sheets(page: (f32, f32), margin: f32, size: Size, wide: bool, copies: usize) -> Sheets {
    let area = Rect::new(margin, margin, page.0 - 2.0 * margin, page.1 - 2.0 * margin);
    let one = |cell| Sheets { page, cells: vec![cell], count: copies.max(1) };
    let Size::Cm(short, long) = size else { return one(area) };
    let (short, long) = (f32::from(short) * 10.0, f32::from(long) * 10.0);
    let (w, h) = if wide { (long, short) } else { (short, long) };
    // Papers are a little smaller than their names say.
    let fit = |room: f32, side: f32| ((room + APART + 1.0) / (side + APART)).floor() as usize;
    let (columns, rows) = (fit(area.w, w), fit(area.h, h));
    if columns * rows <= 1 {
        let k = (area.w / w).min(area.h / h).min(1.0);
        let (w, h) = (w * k, h * k);
        let (x, y) = area.center();
        return one(Rect::new(x - w / 2.0, y - h / 2.0, w, h));
    }
    let all = |n: usize, side: f32| n as f32 * (side + APART) - APART;
    let (x, y) = area.center();
    let (x, y) = (x - all(columns, w) / 2.0, y - all(rows, h) / 2.0);
    let cell = |n: usize| {
        let (row, column) = ((n / columns) as f32, (n % columns) as f32);
        Rect::new(x + column * (w + APART), y + row * (h + APART), w, h)
    };
    let cells: Vec<Rect> = (0..columns * rows).map(cell).collect();
    let count = copies.max(1).div_ceil(cells.len());
    Sheets { page, cells, count }
}

/// Whether the paper is better laid on its side.
pub fn suits_wide(paper: (f32, f32), margin: f32, size: Size, wide: bool) -> bool {
    let (short, long) = (paper.0.min(paper.1), paper.0.max(paper.1));
    let on = |page| {
        let all = sheets(page, margin, size, wide, 1).cells;
        all.len() as f32 * all[0].w * all[0].h
    };
    let (upright, lying) = (on((short, long)), on((long, short)));
    match size {
        Size::Page => wide,
        _ if (upright - lying).abs() < 1.0 => wide,
        _ => lying > upright,
    }
}

/// Where all of a photo is: within its cell, or beyond it so that nothing stays white.
pub fn placed((w, h): (u32, u32), cell: Rect, fill: bool) -> Rect {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let (kx, ky) = (cell.w / w, cell.h / h);
    let k = if fill { kx.max(ky) } else { kx.min(ky) };
    let (x, y) = cell.center();
    Rect::new(x - w * k / 2.0, y - h * k / 2.0, w * k, h * k)
}

/// Everything a printer is told, as its driver keeps it. Nobody else knows all of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode(Vec<u64>);

impl Mode {
    fn with_room(bytes: usize) -> Self {
        // Aligned, and never too short to be looked at.
        Self(vec![0; bytes.max(size_of::<DEVMODEW>()).div_ceil(8)])
    }

    /// # Safety
    /// There have to be so many bytes.
    unsafe fn copied(from: *const u8, bytes: usize) -> Self {
        let mut mode = Self::with_room(bytes);
        // SAFETY: there is room for them, in memory of its own.
        unsafe { std::ptr::copy_nonoverlapping(from, mode.0.as_mut_ptr().cast(), bytes) };
        mode
    }

    /// How long it is, with what only the driver knows, and where.
    fn bytes(&self) -> (u32, *const DEVMODEW) {
        let long = |m: &DEVMODEW| usize::from(m.dmSize) + usize::from(m.dmDriverExtra);
        let long = self.get().map_or(0, long).min(self.0.len() * 8);
        (long as u32, self.0.as_ptr().cast())
    }

    fn get(&self) -> Option<&DEVMODEW> {
        // SAFETY: there is room for one at least, and any bits are valid in it.
        (!self.0.is_empty()).then(|| unsafe { &*self.0.as_ptr().cast() })
    }

    fn get_mut(&mut self) -> Option<&mut DEVMODEW> {
        // SAFETY: as above.
        (!self.0.is_empty()).then(|| unsafe { &mut *self.0.as_mut_ptr().cast() })
    }

    fn ptr(&self) -> Option<*const DEVMODEW> {
        (!self.0.is_empty()).then(|| self.0.as_ptr().cast())
    }

    fn set(&mut self, field: DEVMODE_FIELD_FLAGS, write: impl FnOnce(&mut DEVMODEW)) {
        if let Some(m) = self.get_mut() {
            m.dmFields |= field;
            write(m);
        }
    }

    pub fn paper(&self) -> i16 {
        // SAFETY: all of this union is made of numbers.
        self.get().map_or(0, |m| unsafe { m.Anonymous1.Anonymous1.dmPaperSize })
    }

    pub fn set_paper(&mut self, paper: i16) {
        self.set(DM_PAPERSIZE, |m| {
            // A size of its own would count more, and so would a name.
            m.dmFields.0 &= !(DM_PAPERLENGTH.0 | DM_PAPERWIDTH.0 | DM_FORMNAME.0);
            m.Anonymous1.Anonymous1.dmPaperSize = paper;
        });
    }

    pub fn media(&self) -> u32 {
        self.get().map_or(0, |m| m.dmMediaType)
    }

    pub fn set_media(&mut self, media: u32) {
        self.set(DM_MEDIATYPE, |m| m.dmMediaType = media);
    }

    pub fn in_color(&self) -> bool {
        self.get().is_none_or(|m| m.dmColor != DMCOLOR_MONOCHROME)
    }

    pub fn set_color(&mut self, on: bool) {
        self.set(DM_COLOR, |m| m.dmColor = if on { DMCOLOR_COLOR } else { DMCOLOR_MONOCHROME });
    }

    fn set_quality(&mut self, quality: Quality) {
        let v = match quality {
            Quality::Usual => return,
            Quality::Draft => DMRES_DRAFT,
            Quality::Medium => DMRES_MEDIUM,
            Quality::High => DMRES_HIGH,
        };
        self.set(DM_PRINTQUALITY, |m| m.Anonymous1.Anonymous1.dmPrintQuality = v as i16);
    }

    fn lay(&mut self, wide: bool) {
        let v = if wide { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT };
        self.set(DM_ORIENTATION, |m| m.Anonymous1.Anonymous1.dmOrientation = v as i16);
        // Counted here, so that a sheet can hold several.
        self.set(DM_COPIES, |m| m.Anonymous1.Anonymous1.dmCopies = 1);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Whatever the driver is set to.
    #[default]
    Usual,
    Draft,
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Self; 3] = [Self::Draft, Self::Medium, Self::High];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    pub id: i16,
    pub name: String,
    pub size: (f32, f32),
}

/// What a printer can do, and how it is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Abilities {
    pub papers: Vec<Paper>,
    /// Kinds of paper, if it knows the difference.
    pub media: Vec<(u32, String)>,
    pub color: bool,
    pub mode: Mode,
    /// What cannot be printed on at the left, top, right and bottom of upright paper.
    pub edges: [f32; 4],
    /// How it is set now.
    pub quality: Quality,
    /// Whether it can print up to the edge, and whether it is set to do that.
    pub borderless: bool,
    pub is_borderless: bool,
}

/// What is to be printed, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub printer: String,
    pub mode: Mode,
    pub quality: Quality,
    /// Up to the edge or not, if it can do both.
    pub borderless: Option<bool>,
    /// With what was done to the photo; where it says how large, that does not matter.
    pub plan: Plan,
    pub from: (u32, u32),
    pub wide: bool,
    pub sheets: Sheets,
    pub copies: usize,
    pub fill: bool,
    /// Into a file instead, if the printer does that.
    pub output: Option<PathBuf>,
}

pub enum Task {
    Printers,
    /// Of this printer, as it is or as it was set.
    Abilities(String, Option<Mode>),
    /// What the photo looks like, not larger than this.
    Proof(Plan),
    Print(Box<Order>),
}

pub enum News {
    /// By name, and which of them is the usual one.
    Printers(Vec<String>, usize),
    Abilities(String, Option<Abilities>),
    Proof(Plan, Option<(Pixels, Option<Vec<u8>>)>),
    Printed(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    /// By whoever was asked for the name of a file.
    Cancelled,
    Failed,
}

/// COM must be ready on this thread.
pub fn run(task: Task) -> News {
    match task {
        Task::Printers => {
            let (all, usual) = printers();
            News::Printers(all, usual)
        }
        Task::Abilities(name, mode) => {
            let found = abilities(&name, mode);
            News::Abilities(name, found)
        }
        Task::Proof(plan) => {
            let made = decode::factory().and_then(|f| export::proof(&f, &plan));
            News::Proof(plan, made.ok())
        }
        Task::Print(order) => {
            let printed = decode::factory().map_or(Outcome::Failed, |f| print(&f, &order));
            News::Printed(printed)
        }
    }
}

fn printers() -> (Vec<String>, usize) {
    let kinds = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut size, mut count) = (0, 0);
    // SAFETY: the first call only tells how much room the second one needs, which is
    // aligned for the structures at its beginning. Their strings are in it as well.
    let mut all: Vec<String> = unsafe {
        let _ = EnumPrintersW(kinds, PCWSTR::null(), 4, None, &mut size, &mut count);
        let mut room = vec![0u64; (size as usize).div_ceil(8)];
        let bytes = std::slice::from_raw_parts_mut(room.as_mut_ptr().cast(), room.len() * 8);
        if EnumPrintersW(kinds, PCWSTR::null(), 4, Some(bytes), &mut size, &mut count).is_err() {
            return (Vec::new(), 0);
        }
        let first = room.as_ptr().cast::<PRINTER_INFO_4W>();
        (0..count as usize).filter_map(|n| (*first.add(n)).pPrinterName.to_string().ok()).collect()
    };
    all.sort_by_key(|n| n.to_lowercase());
    let mut name = [0u16; 512];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is as long as the call is told.
    let known = unsafe { GetDefaultPrinterW(Some(PWSTR(name.as_mut_ptr())), &mut length) };
    let name = String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1).min(511)]);
    let usual = all.iter().position(|n| known.as_bool() && *n == name);
    (all, usual.unwrap_or(0))
}

struct Printer(PRINTER_HANDLE, HSTRING);

impl Printer {
    fn open(name: &str) -> Option<Self> {
        let (name, mut handle) = (HSTRING::from(name), PRINTER_HANDLE::default());
        // SAFETY: the name outlives the call.
        unsafe { OpenPrinterW(&name, &mut handle, None) }.ok()?;
        Some(Self(handle, name))
    }

    /// How it is set, with these wishes as far as they can be met. With a window, the
    /// driver asks for more on top of it; nothing if one has changed one's mind then.
    fn mode(&self, wishes: Option<&Mode>, window: Option<HWND>) -> Option<Mode> {
        // SAFETY: the driver tells how much room it needs; both buffers outlive the call.
        unsafe {
            let size = DocumentPropertiesW(None, self.0, &self.1, None, None, 0);
            let mut mode = Mode::with_room(usize::try_from(size).ok().filter(|s| *s > 0)?);
            let wishes = wishes.and_then(Mode::ptr);
            let mut how = DM_OUT_BUFFER.0;
            if wishes.is_some() {
                how |= DM_IN_BUFFER.0;
            }
            if window.is_some() {
                how |= DM_IN_PROMPT.0;
            }
            let out = Some(mode.0.as_mut_ptr().cast());
            let done = DocumentPropertiesW(window, self.0, &self.1, out, wishes, how);
            // IDOK, whether anybody was asked or not.
            (done == 1).then_some(mode)
        }
    }

    /// A list of things of the same size, or none.
    fn list<T: Copy + Default>(
        &self,
        what: PRINTER_DEVICE_CAPABILITIES,
        each: usize,
        mode: &Mode,
    ) -> Vec<T> {
        // SAFETY: the driver is asked how many there are first. Some of them write more
        // than they have said, so there is room to spare.
        unsafe {
            let n = DeviceCapabilitiesW(&self.1, PCWSTR::null(), what, None, mode.ptr());
            let Some(n) = usize::try_from(n).ok().filter(|n| *n > 0) else { return Vec::new() };
            let mut all = vec![T::default(); (n + 8) * each];
            let out = Some(PWSTR(all.as_mut_ptr().cast()));
            let n = DeviceCapabilitiesW(&self.1, PCWSTR::null(), what, out, mode.ptr());
            all.truncate(usize::try_from(n).unwrap_or(0) * each);
            all
        }
    }

    fn names(&self, what: PRINTER_DEVICE_CAPABILITIES, mode: &Mode) -> Vec<String> {
        let all = self.list::<u16>(what, 64, mode);
        let name = |n: &[u16]| {
            let end = n.iter().position(|c| *c == 0).unwrap_or(n.len());
            String::from_utf16_lossy(&n[..end]).trim().to_owned()
        };
        all.chunks(64).map(name).collect()
    }
}

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: it was opened by us and is not used any more.
        let _ = unsafe { ClosePrinter(self.0) };
    }
}

fn abilities(name: &str, wishes: Option<Mode>) -> Option<Abilities> {
    let p = Printer::open(name)?;
    let mode = p.mode(wishes.as_ref(), None).or_else(|| p.mode(None, None))?;
    let ids = p.list::<u16>(DC_PAPERS, 1, &mode);
    let sizes = p.list::<[i32; 2]>(DC_PAPERSIZE, 1, &mode);
    let names = p.names(DC_PAPERNAMES, &mode);
    let papers = ids.iter().zip(sizes).zip(names).filter_map(|((id, [w, h]), name)| {
        let size = (w as f32 / 10.0, h as f32 / 10.0);
        // Some lists have a place for a size one may choose, which is of no use here.
        let good = size.0 > 20.0 && size.1 > 20.0 && !name.is_empty();
        good.then_some(Paper { id: *id as i16, name, size })
    });
    let papers = papers.collect();
    let kinds = p.list::<u32>(DC_MEDIATYPES, 1, &mode);
    let media = kinds.into_iter().zip(p.names(DC_MEDIATYPENAMES, &mode));
    let media = media.filter(|(_, n)| !n.is_empty()).collect();
    // SAFETY: nothing is written by this question.
    let color =
        unsafe { DeviceCapabilitiesW(&p.1, PCWSTR::null(), DC_COLORDEVICE, None, mode.ptr()) == 1 };
    let mut upright = mode.clone();
    upright.lay(false);
    let edges = Device::open(&p.1, &upright).map_or([0.0; 4], |d| d.edges());
    // Not every driver answers this.
    let offer = ticket::offer(name, &mode).unwrap_or_default();
    Some(Abilities {
        papers,
        media,
        color,
        mode,
        edges,
        quality: offer.quality,
        borderless: offer.borderless,
        is_borderless: offer.is_borderless,
    })
}

/// With wishes that only the driver understands, or else as close to them as possible.
fn wished(name: &str, mode: &Mode, quality: Quality, borderless: Option<bool>) -> Mode {
    if quality == Quality::Usual && borderless.is_none() {
        return mode.clone();
    }
    ticket::with(name, mode, quality, borderless).unwrap_or_else(|_| {
        let mut mode = mode.clone();
        mode.set_quality(quality);
        mode
    })
}

/// Lets the driver ask for everything else it wants to know. Blocks until it is answered.
pub fn ask_driver(
    window: HWND,
    name: &str,
    mode: &Mode,
    quality: Quality,
    borderless: Option<bool>,
) -> Option<Mode> {
    let mode = wished(name, mode, quality, borderless);
    Printer::open(name)?.mode(Some(&mode), Some(window))
}

/// Something to draw on, in pixels of the printer.
struct Device(HDC);

impl Device {
    fn open(name: &HSTRING, mode: &Mode) -> Option<Self> {
        // SAFETY: name and mode outlive the call.
        let dc = unsafe { CreateDCW(PCWSTR::null(), name, PCWSTR::null(), mode.ptr()) };
        (!dc.is_invalid()).then_some(Self(dc))
    }

    fn get(&self, what: GET_DEVICE_CAPS_INDEX) -> f32 {
        // SAFETY: plain call with a live device.
        unsafe { GetDeviceCaps(Some(self.0), what) as f32 }
    }

    fn dpi(&self) -> (f32, f32) {
        (self.get(LOGPIXELSX).max(1.0), self.get(LOGPIXELSY).max(1.0))
    }

    fn edges(&self) -> [f32; 4] {
        let (x, y) = self.dpi();
        let (left, top) = (self.get(PHYSICALOFFSETX), self.get(PHYSICALOFFSETY));
        let right = self.get(PHYSICALWIDTH) - left - self.get(HORZRES);
        let bottom = self.get(PHYSICALHEIGHT) - top - self.get(VERTRES);
        [left / x, top / y, right / x, bottom / y].map(|v| (v * INCH).max(0.0))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: it was made by us and is not used any more.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

fn print(f: &IWICImagingFactory, order: &Order) -> Outcome {
    printed(f, order).unwrap_or(Outcome::Failed)
}

fn printed(f: &IWICImagingFactory, order: &Order) -> Option<Outcome> {
    let p = Printer::open(&order.printer)?;
    let mut mode = wished(&order.printer, &order.mode, order.quality, order.borderless);
    mode.lay(order.wide);
    let mode = p.mode(Some(&mode), None)?;
    let device = Device::open(&p.1, &mode)?;

    // As many pixels as the paper needs, so that nobody else has to scale them.
    let cell = *order.sheets.cells.first()?;
    let place = placed(order.from, cell, order.fill);
    let (x, _) = device.dpi();
    let side = (place.w / INCH * x.min(MOST_DPI)).round().max(1.0) as u32;
    let size = export::sized(order.from, 0, side);
    let plan = Plan { format: Format::Bmp, size, exif: false, ..order.plan.clone() };
    // On white, and in the colours everybody means if they do not say so.
    let file = export::encode(f, &plan, None, 16).ok()?.data;
    let start = u32::from_le_bytes(file.get(10..14)?.try_into().ok()?);
    let bits = file.get(start as usize..)?;
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size.0 as i32,
        biHeight: size.1 as i32,
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let row = (size.0 as usize * 3).next_multiple_of(4);
    if bits.len() < row * size.1 as usize {
        return None;
    }
    let info = BITMAPINFO { bmiHeader: head, ..Default::default() };

    let name = order.plan.path.file_name().unwrap_or_default().to_string_lossy();
    let (name, output) = (HSTRING::from(&*name), order.output.as_ref().map(|p| p.as_os_str()));
    let output = output.map(HSTRING::from);
    let doc = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(name.as_ptr()),
        lpszOutput: output.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
        ..Default::default()
    };
    // SAFETY: the device lives until the end, and everything pointed to outlives the
    // calls; there are as many bits as the header says.
    unsafe {
        if StartDocW(device.0, &doc) <= 0 {
            let cancelled = GetLastError() == ERROR_CANCELLED;
            return Some(if cancelled { Outcome::Cancelled } else { Outcome::Failed });
        }
        for sheet in 0..order.sheets.count {
            let on = order.sheets.on(sheet, order.copies);
            let drawn = StartPage(device.0) > 0
                && order.sheets.cells[..on]
                    .iter()
                    .all(|c| device.photo(order, *c, &info, bits, (size.0 as f32, size.1 as f32)))
                && EndPage(device.0) > 0;
            if !drawn {
                AbortDoc(device.0);
                return Some(Outcome::Failed);
            }
        }
        Some(if EndDoc(device.0) > 0 { Outcome::Sent } else { Outcome::Failed })
    }
}

impl Device {
    /// Draws the part of the photo that is in this cell.
    ///
    /// # Safety
    /// There have to be as many bits as `info` says.
    unsafe fn photo(
        &self,
        order: &Order,
        cell: Rect,
        info: &BITMAPINFO,
        bits: &[u8],
        size: (f32, f32),
    ) -> bool {
        let all = placed(order.from, cell, order.fill);
        let seen = all.meet(cell);
        let ((x, y), left, top) =
            (self.dpi(), self.get(PHYSICALOFFSETX), self.get(PHYSICALOFFSETY));
        let px = |v: f32, dpi: f32, from: f32| (v / INCH * dpi - from).round() as i32;
        let (l, t) = (px(seen.x, x, left), px(seen.y, y, top));
        let (r, b) = (px(seen.right(), x, left), px(seen.bottom(), y, top));
        // From the bottom, as the rows are.
        let (sx, sy) = ((seen.x - all.x) / all.w, (all.bottom() - seen.bottom()) / all.h);
        let part = |v: f32, side: f32| (v * side).round() as i32;
        let (sw, sh) = (part(seen.w / all.w, size.0), part(seen.h / all.h, size.1));
        // SAFETY: see above.
        unsafe {
            SetStretchBltMode(self.0, HALFTONE);
            let _ = SetBrushOrgEx(self.0, 0, 0, None);
            let lines = StretchDIBits(
                self.0,
                l,
                t,
                r - l,
                b - t,
                part(sx, size.0),
                part(sy, size.1),
                sw,
                sh,
                Some(bits.as_ptr().cast()),
                info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            lines > 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: (f32, f32) = (210.0, 297.0);

    #[test]
    fn photos_are_laid_on_sheets() {
        let s = sheets(A4, 10.0, Size::Page, true, 3);
        assert_eq!((s.cells.len(), s.count), (1, 3));
        assert_eq!(s.cells[0], Rect::new(10.0, 10.0, 190.0, 277.0));
        // Two of these are on a sheet, whichever way it lies.
        let wide = suits_wide(A4, 5.0, Size::Cm(10, 15), true);
        let page = if wide { (A4.1, A4.0) } else { A4 };
        let s = sheets(page, 5.0, Size::Cm(10, 15), true, 5);
        assert!(s.cells.len() >= 2, "{s:?}");
        assert_eq!(s.count, 5usize.div_ceil(s.cells.len()));
        let on: usize = (0..s.count).map(|n| s.on(n, 5)).sum();
        assert_eq!(on, 5);
        for (i, a) in s.cells.iter().enumerate() {
            assert_eq!(a.meet(Rect::new(0.0, 0.0, page.0, page.1)), *a);
            assert!(s.cells[i + 1..].iter().all(|b| {
                let both = a.meet(*b);
                both.w <= 0.0 || both.h <= 0.0
            }));
        }
        // Too large for the paper, so it gets smaller.
        let s = sheets((100.0, 150.0), 0.0, Size::Cm(13, 18), false, 2);
        assert!(s.cells[0].w <= 100.0 && s.cells[0].h <= 150.0 && s.count == 2);
        // Fits exactly on a paper of the same name.
        let s = sheets((101.6, 152.4), 0.0, Size::Cm(10, 15), false, 1);
        assert_eq!((s.cells[0].w, s.cells[0].h), (100.0, 150.0));
    }

    #[test]
    fn photos_fit_or_fill() {
        let cell = Rect::new(10.0, 20.0, 100.0, 100.0);
        let r = placed((400, 200), cell, false);
        assert_eq!((r.x, r.y, r.w, r.h), (10.0, 45.0, 100.0, 50.0));
        let r = placed((400, 200), cell, true);
        assert_eq!((r.x, r.y, r.w, r.h), (-40.0, 20.0, 200.0, 100.0));
    }

    /// Asks every printer there is; none of them prints anything.
    #[test]
    #[ignore]
    fn printers_answer() {
        let (all, usual) = printers();
        for name in &all {
            let a = abilities(name, None);
            let Some(a) = a else { continue };
            println!("{name}: {} papers, colour {}, {:?}", a.papers.len(), a.color, a.edges);
            println!("  {:?}, borderless {} {}", a.quality, a.borderless, a.is_borderless);
            for (q, edge) in [(Quality::Draft, false), (Quality::High, true)] {
                let mode = wished(name, &a.mode, q, a.borderless.then_some(edge));
                let set = Printer::open(name).unwrap().mode(Some(&mode), None).unwrap();
                let now = ticket::offer(name, &set).unwrap();
                println!("  {q:?} {edge}: {now:?}, paper {} {}", set.paper(), set.in_color());
            }
        }
        println!("{:?}", all.get(usual));
    }

    /// Only ever into a file.
    #[test]
    #[ignore]
    fn a_photo_becomes_a_document() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let printer = "Microsoft Print to PDF";
        let Some(a) = abilities(printer, None) else { return };
        let paper = a.papers.iter().find(|p| (p.size.0 - 210.0).abs() < 1.0).unwrap();
        let mut mode = a.mode.clone();
        mode.set_paper(paper.id);
        let path = PathBuf::from(std::env::var_os("MITE_PRINT").expect("a picture"));
        let f = decode::factory().unwrap();
        let d = decode::open(&f, &path).unwrap();
        // SAFETY: plain COM call on a live object.
        let from = decode::size_of(&unsafe { d.GetFrame(0) }.unwrap()).unwrap();
        for (n, size, fill) in [(0, Size::Page, false), (1, Size::Cm(10, 15), true)] {
            let output = path.with_extension(format!("{n}.pdf"));
            let wide = suits_wide(paper.size, 10.0, size, from.0 > from.1);
            let page = if wide { (paper.size.1, paper.size.0) } else { paper.size };
            let order = Order {
                printer: printer.to_owned(),
                mode: mode.clone(),
                quality: Quality::High,
                borderless: None,
                plan: Plan {
                    path: path.clone(),
                    turns: 0,
                    format: Format::Bmp,
                    quality: 0,
                    size: from,
                    exif: false,
                    layer: None,
                },
                from,
                wide,
                sheets: sheets(page, 10.0, size, from.0 > from.1, 3),
                copies: 3,
                fill,
                output: Some(output.clone()),
            };
            assert_eq!(print(&f, &order), Outcome::Sent);
        }
    }
}
