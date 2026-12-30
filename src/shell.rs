//! Everything that involves other parts of Windows: dialogs, clipboard,
//! Recycle Bin, sharing, other programs, the theme.
//!
//! Functions that show UI run a message loop of their own, so they must not
//! be called while the application state is borrowed.

use std::ffi::c_void;
use std::fs::{File, FileTimes};
use std::io::Write;
use std::os::windows::fs::FileTimesExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::{
    FILETIME, HANDLE, HGLOBAL, HMODULE, HWND, PROPERTYKEY, SIZE, SYSTEMTIME,
};
use windows::Win32::Globalization::{
    DATE_LONGDATE, GetDateFormatEx, GetTimeFormatEx, GetUserDefaultLocaleName, TIME_NOSECONDS,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx, IDataObject,
};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_DIB, CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_LINK, IDropSource, OleInitialize,
    OleUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::Common::{COMDLG_FILTERSPEC, ITEMIDLIST};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{
    GUID, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Ref, Result, factory, implement, w,
};
use windows_collections::IIterable;

use crate::decode::{self, Pixels};
use crate::export::{self, Format};
use crate::{folder, originals};

fn hs(p: &Path) -> HSTRING {
    HSTRING::from(p.as_os_str())
}

/// Takes ownership of a string the shell allocated.
fn take(s: PWSTR) -> String {
    // SAFETY: the caller got `s` from an API that returns CoTaskMem strings.
    unsafe {
        let text = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as _));
        text
    }
}

fn path_of(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: plain COM call on a live object.
    unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok().map(|p| take(p).into()) }
}

fn item(path: &Path) -> Result<IShellItem> {
    // SAFETY: the string outlives the call.
    unsafe { SHCreateItemFromParsingName(&hs(path), None::<&IBindCtx>) }
}

/// The picture File Explorer shows, usually straight from its thumbnail cache.
pub fn thumbnail(path: &Path, side: i32) -> Option<Pixels> {
    // SAFETY: GDI handles are released on every path; the buffer matches the header.
    unsafe {
        let source: IShellItemImageFactory =
            SHCreateItemFromParsingName(&hs(path), None::<&IBindCtx>).ok()?;
        let bmp = source
            .GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT)
            .ok()?;
        let mut info = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        GetObjectW(bmp.into(), size, Some(&mut info as *mut _ as *mut c_void));
        let (w, h) = (info.bmWidth.max(0), info.bmHeight.max(0));
        let mut data = vec![0u8; w as usize * h as usize * 4];
        let mut header = BITMAPINFO { bmiHeader: dib_header(w, -h), ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(
            dc,
            bmp,
            0,
            h as u32,
            Some(data.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bmp.into());
        if rows != h || data.is_empty() {
            return None;
        }
        // Some providers leave the alpha channel empty.
        if data.iter().skip(3).step_by(4).all(|a| *a == 0) {
            data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        Some(Pixels { w: w as u32, h: h as u32, data })
    }
}

/// Has Windows load what its thumbnails need: the first one takes far longer
/// than the others. Any file will do.
pub fn prepare_thumbnails() {
    if let Ok(own) = std::env::current_exe() {
        thumbnail(&own, 16);
    }
}

/// Length of a video in seconds.
pub fn duration(path: &Path) -> Option<f64> {
    const MEDIA_DURATION: PROPERTYKEY =
        PROPERTYKEY { fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03), pid: 3 };
    // SAFETY: plain COM calls on live objects.
    let ticks = unsafe { item(path).ok()?.cast::<IShellItem2>().ok()?.GetUInt64(&MEDIA_DURATION) };
    ticks.ok().map(|t| t as f64 / 1e7)
}

fn dib_header(w: i32, h: i32) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    }
}

pub fn open_dialog(owner: HWND, label: &str) -> Option<PathBuf> {
    let (label, pattern) = (HSTRING::from(label), HSTRING::from(folder::dialog_pattern()));
    // SAFETY: the strings outlive the dialog.
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: PCWSTR(label.as_ptr()),
            pszSpec: PCWSTR(pattern.as_ptr()),
        }])
        .ok()?;
        d.Show(Some(owner)).ok()?;
        Some(PathBuf::from(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?)))
    }
}

/// Lets the user choose a folder.
pub fn folder_dialog(owner: HWND) -> Option<PathBuf> {
    // SAFETY: plain COM calls on a live object.
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(owner)).ok()?;
        Some(PathBuf::from(take(d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?)))
    }
}

/// A file that is in the Recycle Bin now.
#[derive(Clone, Debug, PartialEq)]
pub struct Recycled {
    /// Where it was.
    pub from: PathBuf,
    /// Its place in the bin.
    pub now: PathBuf,
}

/// Writes down where deleted files go.
#[implement(IFileOperationProgressSink)]
struct Bin(Arc<Mutex<Vec<Recycled>>>);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Bin_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        old: Ref<IShellItem>,
        _: HRESULT,
        new: Ref<IShellItem>,
    ) -> Result<()> {
        // Without the second one the file is gone for good.
        if let (Some(old), Some(new)) = (old.as_ref(), new.as_ref())
            && let (Some(from), Some(now)) = (path_of(old), path_of(new))
        {
            self.0.lock().unwrap().push(Recycled { from, now });
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Moves files to the Recycle Bin. Windows itself warns when a file is on a
/// drive without one. Some may still be there afterwards. Returns those that can
/// be brought back.
pub fn recycle(owner: HWND, paths: &[PathBuf]) -> Vec<Recycled> {
    let gone = Arc::new(Mutex::new(Vec::new()));
    let run = || -> Result<()> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOwnerWindow(owner)?;
            op.SetOperationFlags(
                FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE,
            )?;
            let bin: IFileOperationProgressSink = Bin(gone.clone()).into();
            let cookie = op.Advise(&bin)?;
            for file in paths.iter().flat_map(|p| item(p)) {
                op.DeleteItem(&file, None::<&IFileOperationProgressSink>)?;
            }
            let done = op.PerformOperations();
            op.Unadvise(cookie)?;
            done
        }
    };
    let _ = run();
    std::mem::take(&mut *gone.lock().unwrap())
}

/// Deletes files for good. Some may still be there afterwards.
pub fn destroy(owner: HWND, paths: &[PathBuf]) {
    let run = || -> Result<()> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOwnerWindow(owner)?;
            // Mite has asked already.
            op.SetOperationFlags(FOF_NOCONFIRMATION)?;
            for file in paths.iter().flat_map(|p| item(p)) {
                op.DeleteItem(&file, None::<&IFileOperationProgressSink>)?;
            }
            op.PerformOperations()
        }
    };
    let _ = run();
}

/// Puts files back to where they were deleted. Returns where they are now; those
/// that have left the bin in the meantime are missing.
pub fn restore(files: &[Recycled]) -> Vec<PathBuf> {
    let back = |r: &Recycled| {
        let dir = r.from.parent()?;
        std::fs::create_dir_all(dir).ok()?;
        // Never over something that has taken its name.
        let (stem, ext) = (r.from.file_stem()?.to_string_lossy(), r.from.extension());
        let ext = ext.map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let mut others = (2u32..).map(|n| dir.join(format!("{stem} ({n}){ext}")));
        let to = if r.from.exists() { others.find(|p| !p.exists())? } else { r.from.clone() };
        std::fs::rename(&r.now, &to).ok()?;
        // Beside "$Rname" there is an "$Iname" that says where it came from.
        let name = r.now.file_name()?.to_str()?;
        if let Some(rest) = name.strip_prefix("$R") {
            let _ = std::fs::remove_file(r.now.with_file_name(format!("$I{rest}")));
        }
        Some(to)
    };
    files.iter().filter_map(back).collect()
}

/// A finished file that only has to be written.
pub struct Save {
    pub data: Arc<Vec<u8>>,
    /// The picture it was made from.
    pub path: PathBuf,
    pub format: Format,
    /// Takes the place of that picture, which goes to the Recycle Bin.
    pub replace: bool,
}

/// Returns where the file is now; `None` if the user would not let the old one go.
pub fn save(owner: HWND, s: &Save) -> std::io::Result<Option<PathBuf>> {
    let write = |to: &Path| {
        // Never over something that is there.
        let mut file = File::options().write(true).create_new(true).open(to)?;
        let written = file.write_all(&s.data).and_then(|()| file.sync_all());
        drop(file);
        if written.is_err() {
            let _ = std::fs::remove_file(to);
        }
        written
    };
    if !s.replace {
        let to = export::free_name(&s.path, s.format);
        return write(&to).map(|()| Some(to));
    }
    let mut name = s.path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let new = s.path.with_file_name(name);
    let created = std::fs::metadata(&s.path)?.created();
    write(&new)?;
    let original = originals::keep(&s.path);
    recycle(owner, std::slice::from_ref(&s.path));
    if s.path.exists() {
        std::fs::remove_file(&new)?;
        return Ok(None);
    }
    let mut to = s.path.clone();
    if std::fs::rename(&new, &to).is_err() {
        // Something else has taken the name; what was made must not get lost.
        to = export::free_name(&s.path, s.format);
        std::fs::rename(&new, &to)?;
    }
    if let (Ok(created), Ok(file)) = (created, File::options().write(true).open(&to)) {
        let _ = file.set_times(FileTimes::new().set_created(created));
    }
    if let Some(original) = original.filter(|_| to == s.path) {
        originals::saved(&to, &original);
    }
    Ok(Some(to))
}

/// Puts the original back in the place of a picture that was changed, which goes
/// to the Recycle Bin.
pub fn revert(owner: HWND, path: &Path) -> bool {
    let Some(original) = originals::find(path) else { return false };
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let new = path.with_file_name(name);
    if std::fs::copy(&original, &new).is_err() {
        return false;
    }
    recycle(owner, &[path.to_owned()]);
    if path.exists() || std::fs::rename(&new, path).is_err() {
        let _ = std::fs::remove_file(&new);
        return false;
    }
    originals::forget(path);
    true
}

/// What File Explorer hands over when these files are dragged.
fn data_object(paths: &[PathBuf]) -> Result<IDataObject> {
    // SAFETY: plain COM calls; the item lists are freed after use.
    unsafe {
        let mut lists: Vec<*const ITEMIDLIST> = Vec::new();
        for p in paths {
            let mut list = std::ptr::null_mut();
            if SHParseDisplayName(&hs(p), None::<&IBindCtx>, &mut list, 0, None).is_ok() {
                lists.push(list);
            }
        }
        let made = SHCreateShellItemArrayFromIDLists(&lists)
            .and_then(|all| all.BindToHandler(None::<&IBindCtx>, &BHID_DataObject));
        lists.into_iter().for_each(|list| ILFree(Some(list)));
        made
    }
}

/// Lets the user drop files on another program. Returns when that is done.
pub fn drag(owner: HWND, paths: &[PathBuf]) -> Result<()> {
    // SAFETY: called on the thread of the window, with a button held down.
    unsafe {
        // Only needed for this; costs nothing the second time.
        OleInitialize(None)?;
        let data = data_object(paths);
        // Never moved: whoever looks at pictures does not mean to lose them.
        let allowed = DROPEFFECT_COPY | DROPEFFECT_LINK;
        let done = data.and_then(|d| SHDoDragDrop(Some(owner), &d, None::<&IDropSource>, allowed));
        OleUninitialize();
        done.map(|_| ())
    }
}

fn execute(owner: HWND, verb: PCWSTR, file: &HSTRING, args: &HSTRING) -> bool {
    // SAFETY: the strings outlive the call.
    let r = unsafe { ShellExecuteW(Some(owner), verb, file, args, PCWSTR::null(), SW_SHOWNORMAL) };
    // Documented contract: values above 32 mean success.
    r.0 as usize > 32
}

pub fn edit(owner: HWND, path: &Path) -> bool {
    let paint = HSTRING::from("mspaint.exe");
    let quoted = HSTRING::from(format!("\"{}\"", path.display()));
    if folder::is_video(path) {
        // Paint is no help here; its usual program may be.
        return execute(owner, w!("edit"), &hs(path), &HSTRING::new())
            || execute(owner, w!("open"), &hs(path), &HSTRING::new());
    }
    execute(owner, w!("edit"), &hs(path), &HSTRING::new())
        || execute(owner, w!("open"), &paint, &quoted)
}

/// Only for addresses made here, never for something read from a file.
/// Only from the folder of Windows: a file of that name next to the program or in the
/// current folder could be anything.
pub fn system_library(name: PCWSTR) -> Result<HMODULE> {
    // SAFETY: the name is a string that ends with a zero.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
}

pub fn open_link(owner: HWND, url: &str) -> bool {
    execute(owner, w!("open"), &HSTRING::from(url), &HSTRING::new())
}

pub fn properties(owner: HWND, path: &Path) -> bool {
    // SAFETY: the string outlives the call.
    unsafe { SHObjectProperties(Some(owner), SHOP_FILEPATH, &hs(path), PCWSTR::null()) }.as_bool()
}

pub fn reveal(path: &Path) -> bool {
    // SAFETY: the item list is freed after use.
    unsafe {
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(&hs(path), None::<&IBindCtx>, &mut pidl, 0, None).is_err() {
            return false;
        }
        let ok = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        ILFree(Some(pidl));
        ok
    }
}

pub fn set_wallpaper(path: &Path) -> bool {
    // SAFETY: plain COM calls; the strings outlive them.
    unsafe {
        CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
            .and_then(|d| d.SetWallpaper(PCWSTR::null(), &hs(path)))
            .is_ok()
    }
}

/// Where people keep pictures and videos.
pub fn picture_roots() -> Vec<PathBuf> {
    usual_folders().into_iter().flatten().collect()
}

/// Pictures, videos, downloads and the desktop, wherever the user keeps them.
pub fn usual_folders() -> [Option<PathBuf>; 4] {
    [FOLDERID_Pictures, FOLDERID_Videos, FOLDERID_Downloads, FOLDERID_Desktop].map(known_folder)
}

/// Documents, music, the user's own folder and OneDrive.
pub fn other_folders() -> [Option<PathBuf>; 4] {
    [FOLDERID_Documents, FOLDERID_Music, FOLDERID_Profile, FOLDERID_SkyDrive].map(known_folder)
}

pub fn known_folder(id: GUID) -> Option<PathBuf> {
    // SAFETY: the returned string is freed by `take`.
    let path = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok().map(take) };
    path.map(PathBuf::from)
}

/// The roots of all drives.
pub fn drives() -> Vec<PathBuf> {
    // SAFETY: no arguments, no preconditions.
    let there = unsafe { GetLogicalDrives() };
    let letters = ('A'..='Z').enumerate().filter(|(n, _)| there >> n & 1 == 1);
    letters.map(|(_, c)| PathBuf::from(format!("{c}:\\"))).collect()
}

/// Something with a letter of its own.
pub struct Drive {
    pub root: PathBuf,
    /// What its owner calls it; may be empty.
    pub name: String,
    pub removable: bool,
}

fn drive_type(root: &Path) -> u32 {
    // SAFETY: the string outlives the call.
    unsafe { GetDriveTypeW(&hs(root)) }
}

/// Whether this is a USB stick or a memory card.
pub fn is_removable(root: &Path) -> bool {
    const REMOVABLE: u32 = 2;
    drive_type(root) == REMOVABLE
}

/// Drives with something in them. May have to wait for one to wake up.
pub fn ready_drives() -> Vec<Drive> {
    const REMOTE: u32 = 4;
    // SAFETY: only keeps Windows from asking for a disk, on this thread.
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, None) };
    let ready = |root: PathBuf| {
        let mut name = [0u16; 261];
        // A server that is gone would keep us waiting for its name.
        let name = if drive_type(&root) == REMOTE {
            String::new()
        } else {
            // SAFETY: string and buffer outlive the call.
            unsafe {
                GetVolumeInformationW(&hs(&root), Some(&mut name), None, None, None, None).ok()?;
            }
            let end = name.iter().position(|c| *c == 0).unwrap_or(0);
            String::from_utf16_lossy(&name[..end])
        };
        Some(Drive { removable: is_removable(&root), name, root })
    };
    drives().into_iter().filter_map(ready).collect()
}

/// Whether this is the folder of the user, with everything else in it.
pub fn is_own_folder(dir: &Path) -> bool {
    known_folder(FOLDERID_Profile).is_some_and(|own| own == dir)
}

/// What a user would look for in there.
pub fn usual_in_own() -> Vec<PathBuf> {
    let others = [FOLDERID_Documents, FOLDERID_Music].map(known_folder);
    usual_folders().into_iter().chain(others).flatten().filter(|dir| dir.is_dir()).collect()
}

/// A program that can open a file.
pub struct Handler {
    pub name: String,
    pub icon: Option<Pixels>,
    pub open: IAssocHandler,
}

/// Programs registered for this kind of file.
pub fn handlers(path: &Path) -> Vec<Handler> {
    let mut out: Vec<Handler> = Vec::new();
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else { return out };
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let ext = HSTRING::from(format!(".{ext}"));
        let Ok(list) = SHAssocEnumHandlers(&ext, ASSOC_FILTER_RECOMMENDED) else { return out };
        loop {
            let mut next = [None];
            if list.Next(&mut next, None).is_err() {
                break;
            }
            let [Some(h)] = next else { break };
            if let Ok(name) = h.GetUIName().map(take)
                && !out.iter().any(|o| o.name == name)
            {
                out.push(Handler { name, icon: handler_icon(&h), open: h });
            }
        }
    }
    out
}

fn handler_icon(h: &IAssocHandler) -> Option<Pixels> {
    const SIDE: u32 = 48;
    let wic = decode::factory().ok()?;
    let (mut path, mut index) = (PWSTR::null(), 0);
    // SAFETY: the pointers are valid; the icon is destroyed after it was copied.
    unsafe {
        h.GetIconLocation(&mut path, &mut index).ok()?;
        let place = take(path);
        // Store apps name a picture among their resources, others an icon in a file.
        if place.starts_with('@') {
            let mut buf = [0u16; 1024];
            SHLoadIndirectString(&HSTRING::from(place), &mut buf, None).ok()?;
            let file = PCWSTR(buf.as_ptr()).to_string().ok()?;
            let picture = decode::decode(&wic, Path::new(&file), Some((SIDE, SIDE))).ok()?;
            return Some(picture.pixels.trimmed());
        }
        let mut icon = HICON::default();
        SHDefExtractIconW(&HSTRING::from(place), index, 0, Some(&mut icon), None, SIDE)
            .ok()
            .ok()?;
        let pixels = decode::from_icon(&wic, icon).ok();
        let _ = DestroyIcon(icon);
        pixels
    }
}

pub fn open_with(handler: &IAssocHandler, path: &Path) -> bool {
    // SAFETY: plain COM calls on live objects.
    unsafe {
        item(path)
            .and_then(|i| i.BindToHandler::<_, IDataObject>(None::<&IBindCtx>, &BHID_DataObject))
            .and_then(|data| handler.Invoke(&data))
            .is_ok()
    }
}

pub fn open_with_dialog(owner: HWND, path: &Path) {
    let file = hs(path);
    let info = OPENASINFO {
        pcszFile: PCWSTR(file.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    // SAFETY: `file` outlives the dialog. Cancelling it is reported as an error.
    let _ = unsafe { SHOpenWithDialog(Some(owner), &info) };
}

/// Opens the Windows share sheet.
pub fn share(owner: HWND, path: &Path) -> Result<()> {
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    // SAFETY: `owner` is our live top-level window.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(owner)? };
    let path = path.to_owned();
    let token = Arc::new(Mutex::new(None::<i64>));
    let own = token.clone();
    let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
        move |sender, args| {
            // One request per click: otherwise the next one would share this file too.
            if let (Some(m), Some(id)) = (sender.as_ref(), own.lock().unwrap().take()) {
                m.RemoveDataRequested(id)?;
            }
            let Some(args) = args.as_ref() else { return Ok(()) };
            let data = args.Request()?.Data()?;
            data.Properties()?.SetTitle(&HSTRING::from(path.file_name().unwrap_or_default()))?;
            let file: IStorageItem =
                StorageFile::GetFileFromPathAsync(&hs(&path))?.join()?.cast()?;
            let items = IIterable::<IStorageItem>::from_marshaled(vec![Some(file)])?;
            data.SetStorageItemsReadOnly(&items)
        },
    );
    *token.lock().unwrap() = Some(manager.DataRequested(&handler)?);
    // SAFETY: as above.
    unsafe { interop.ShowShareUIForWindow(owner) }
}

/// Holds the clipboard open; closes it on every way out.
struct Clipboard;

impl Clipboard {
    fn open(owner: HWND) -> Result<Self> {
        // SAFETY: closed again by Drop.
        unsafe {
            OpenClipboard(Some(owner))?;
            let c = Self;
            EmptyClipboard()?;
            Ok(c)
        }
    }

    fn put(&self, format: u32, parts: &[&[u8]]) -> Result<()> {
        // SAFETY: the block is large enough for all parts and belongs to the
        // clipboard once SetClipboardData succeeds.
        unsafe {
            let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, parts.iter().map(|p| p.len()).sum())?;
            let mut to = GlobalLock(mem) as *mut u8;
            if to.is_null() {
                return Err(windows::core::Error::from_thread());
            }
            for p in parts {
                std::ptr::copy_nonoverlapping(p.as_ptr(), to, p.len());
                to = to.add(p.len());
            }
            let _ = GlobalUnlock(mem);
            SetClipboardData(format, Some(HANDLE(mem.0))).map(|_| ())
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened in `open`.
        let _ = unsafe { CloseClipboard() };
    }
}

fn utf16_bytes(s: impl Iterator<Item = u16>) -> Vec<u8> {
    s.flat_map(u16::to_le_bytes).collect()
}

/// The text on the clipboard.
pub fn paste_text(owner: HWND) -> Option<String> {
    // SAFETY: the clipboard is open while its block is read, which is a
    // null-terminated string no longer than the block.
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let _close = Clipboard;
        let mem = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0.into()).ok()?.0);
        let from = GlobalLock(mem) as *const u16;
        if from.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(from, GlobalSize(mem) / 2);
        let text = all.split(|c| *c == 0).next().map(String::from_utf16_lossy);
        let _ = GlobalUnlock(mem);
        text
    }
}

pub fn copy_text(owner: HWND, text: &str) -> bool {
    let bytes = utf16_bytes(text.encode_utf16().chain([0]));
    Clipboard::open(owner).and_then(|c| c.put(CF_UNICODETEXT.0.into(), &[&bytes])).is_ok()
}

/// Offers files (for folders and chats) and the pixels of a picture (for editors).
pub fn copy_picture(owner: HWND, paths: &[PathBuf], picture: Option<&Pixels>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let run = || -> Result<()> {
        let c = Clipboard::open(owner)?;
        if !paths.is_empty() {
            // DROPFILES: offset of the list, point (2), non-client flag, wide characters.
            let drop: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
            let names = paths.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0]));
            let list = utf16_bytes(names.chain([0]));
            c.put(CF_HDROP.0.into(), &[&drop, &list])?;
        }

        let Some(picture) = picture else { return Ok(()) };
        let header = dib_header(picture.w as i32, picture.h as i32);
        let len = size_of::<BITMAPINFOHEADER>();
        // SAFETY: BITMAPINFOHEADER is plain data without padding.
        let header = unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, len) };
        c.put(CF_DIB.0.into(), &[header, &bottom_up_on_white(picture)])
    };
    run().is_ok()
}

/// Device-independent bitmaps start with the last row and have no transparency.
fn bottom_up_on_white(p: &Pixels) -> Vec<u8> {
    let mut out = Vec::with_capacity(p.data.len());
    for row in p.data.chunks_exact((p.w as usize * 4).max(1)).rev() {
        for c in row.as_chunks::<4>().0 {
            let white = 255 - c[3];
            out.extend([
                c[0].saturating_add(white),
                c[1].saturating_add(white),
                c[2].saturating_add(white),
                0,
            ]);
        }
    }
    out
}

fn reg_read(key: PCWSTR, name: PCWSTR, buf: &mut [u8]) -> Option<usize> {
    let mut len = buf.len() as u32;
    let data = Some(buf.as_mut_ptr() as *mut c_void);
    // SAFETY: `len` holds the size of `buf`.
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_ANY, None, data, Some(&mut len))
    };
    r.is_ok().then_some(len as usize)
}

/// Files that open with Mite get an icon of their own in File Explorer: a sheet
/// with a small Mite on it. Windows has made an entry for the program when the
/// user chose it; without one there is nothing to do.
pub fn set_file_icon() {
    const PROGRAM: PCWSTR = w!("Software\\Classes\\Applications\\mite.exe\\shell\\open\\command");
    const ICON: PCWSTR = w!("Software\\Classes\\Applications\\mite.exe\\DefaultIcon");
    let text = |key| {
        let mut buf = [0u8; 1040];
        let n = reg_read(key, PCWSTR::null(), &mut buf)?;
        let wide: Vec<u16> =
            buf[..n].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        Some(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_owned())
    };
    let Ok(own) = std::env::current_exe() else { return };
    let own = own.display().to_string();
    // Another copy of the program may be the one that opens files.
    let ours = |command: String| command.to_lowercase().contains(&own.to_lowercase());
    // The number is that of the icon in `build.rs`.
    let icon = format!("\"{own}\",-2");
    if !text(PROGRAM).is_some_and(ours) || text(ICON).as_ref() == Some(&icon) {
        return;
    }
    let value: Vec<u16> = icon.encode_utf16().chain([0]).collect();
    let bytes = value.len() as u32 * 2;
    // SAFETY: the value is as long as is said, and outlives the call.
    unsafe {
        let data = Some(value.as_ptr() as *const c_void);
        let key = HKEY_CURRENT_USER;
        if RegSetKeyValueW(key, ICON, PCWSTR::null(), REG_SZ.0, data, bytes).is_ok() {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
    }
}

pub fn dark_mode() -> bool {
    let mut v = [0u8; 4];
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    reg_read(key, w!("AppsUseLightTheme"), &mut v).is_some() && v == [0; 4]
}

/// The user's accent colour in the shade Windows uses on this theme.
pub fn accent(dark: bool) -> [f32; 3] {
    // Eight RGBA entries: three lighter shades, the colour, three darker ones, another.
    let mut v = [0u8; 32];
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    if reg_read(key, w!("AccentPalette"), &mut v) != Some(32) {
        return if dark { [0.38, 0.80, 1.0] } else { [0.0, 0.40, 0.75] };
    }
    let at = if dark { 4 } else { 16 };
    legible([v[at], v[at + 1], v[at + 2]].map(|c| f32::from(c) / 255.0), dark)
}

/// Text is written in this colour, too. Some shades, above all the greys, would hardly
/// be seen on a light window, or on a dark one: these become darker or lighter.
fn legible(c: [f32; 3], dark: bool) -> [f32; 3] {
    let linear = c.map(|v| v.powf(2.2));
    let light = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
    let wanted = if dark { light.max(0.28) } else { light.min(0.20) };
    if wanted <= light {
        return linear.map(|v| (v * wanted / light.max(1e-4)).powf(1.0 / 2.2));
    }
    let k = (wanted - light) / (1.0 - light);
    linear.map(|v| (v + (1.0 - v) * k).powf(1.0 / 2.2))
}

/// How dates are written.
#[derive(Default)]
pub struct Locale(HSTRING);

impl Locale {
    /// That of a language like "en-US"; otherwise, and also if the user writes
    /// dates in that language anyway, the user's own.
    pub fn new(name: Option<&str>) -> Self {
        let Some(name) = name else { return Self::default() };
        let mut own = [0u16; 85];
        // SAFETY: the buffer's length is passed along.
        let n = unsafe { GetUserDefaultLocaleName(&mut own) };
        let own = String::from_utf16_lossy(&own[..(n - 1).max(0) as usize]);
        let same = own.get(..2) == name.get(..2);
        Self(if same { HSTRING::new() } else { name.into() })
    }

    /// Null means the user's own.
    fn name(&self) -> PCWSTR {
        if self.0.is_empty() { PCWSTR::null() } else { PCWSTR(self.0.as_ptr()) }
    }
}

/// Date and time in the regional format.
pub fn format_date([y, m, d, h, min]: [u16; 5], locale: &Locale) -> (String, String) {
    let t =
        SYSTEMTIME { wYear: y, wMonth: m, wDay: d, wHour: h, wMinute: min, ..Default::default() };
    let text = |buf: &[u16], n: i32| String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]);
    let (mut a, mut b) = ([0u16; 96], [0u16; 48]);
    let null = PCWSTR::null();
    let name = locale.name();
    // SAFETY: the buffers' lengths are passed along; the name outlives the calls.
    unsafe {
        let n = GetDateFormatEx(name, DATE_LONGDATE, Some(&t), null, Some(&mut a), null);
        let k = GetTimeFormatEx(name, TIME_NOSECONDS, Some(&t), null, Some(&mut b));
        (text(&a, n), text(&b, k))
    }
}

/// "December 2026"
pub fn format_month([y, m]: [u16; 2], locale: &Locale) -> String {
    let t = SYSTEMTIME { wYear: y, wMonth: m.max(1), wDay: 1, ..Default::default() };
    let mut buf = [0u16; 64];
    let null = PCWSTR::null();
    let name = locale.name();
    // SAFETY: the buffer's length is passed along; the name outlives the call.
    let n = unsafe {
        GetDateFormatEx(name, Default::default(), Some(&t), w!("MMMM yyyy"), Some(&mut buf), null)
    };
    let text = String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]);
    let mut c = text.chars();
    c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
}

pub fn local_time(t: SystemTime) -> Option<[u16; 5]> {
    const UNIX_EPOCH_AS_FILETIME: u64 = 116_444_736_000_000_000;
    let since = t.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let ticks = UNIX_EPOCH_AS_FILETIME + (since.as_nanos() / 100) as u64;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: all pointers are valid for the calls.
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some([local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute])
}

/// Whether Windows is to animate what is inside of windows.
pub fn wants_animations() -> bool {
    let mut on = windows::core::BOOL::from(true);
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: the pointer is valid for the size this value has.
    let known = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), none)
    };
    known.is_err() || on.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_can_be_read() {
        let sum = |c: [f32; 3]| c.iter().sum::<f32>();
        let grey = [0.69; 3];
        assert!(sum(legible(grey, false)) < 1.6, "darker on a light window");
        assert!((sum(legible(grey, true)) - sum(grey)).abs() < 0.01, "fine on a dark one");
        assert!(sum(legible([0.1, 0.1, 0.3], true)) > 1.5);
        let blue = [0.0, 0.37, 0.72];
        assert!((sum(legible(blue, false)) - sum(blue)).abs() < 0.01);
    }

    #[test]
    fn programs_have_icons() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for h in handlers(Path::new("x.png")) {
            let size = h.icon.as_ref().map(|p| (p.w, p.h));
            println!("{}: {size:?}", h.name);
            assert!(h.icon.is_none_or(|p| p.data.iter().any(|b| *b != 0)));
        }
    }

    #[test]
    fn clipboard_bitmap_is_flipped_and_opaque() {
        // A transparent pixel above a half-transparent (premultiplied) black one.
        let p = Pixels { w: 1, h: 2, data: vec![0, 0, 0, 0, 0, 0, 0, 128] };
        assert_eq!(bottom_up_on_white(&p), [127, 127, 127, 0, 255, 255, 255, 0]);
    }

    #[test]
    fn files_are_destroyed() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let name = |n| std::env::temp_dir().join(format!("mite-gone-{n}-{}", std::process::id()));
        let files = [name(1), name(2)];
        files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
        destroy(HWND::default(), &files);
        assert!(files.iter().all(|f| !f.exists()));
    }

    /// Leaves nothing in the Recycle Bin.
    #[test]
    fn deleted_files_come_back() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let dir = std::env::temp_dir().join(format!("mite-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["one.txt", "две фотографии.txt"].map(|n| dir.join(n));
        files.iter().for_each(|f| std::fs::write(f, "old").unwrap());
        let gone = recycle(HWND::default(), &files);
        assert_eq!(
            gone.iter().map(|r| &r.from).collect::<Vec<_>>(),
            files.iter().collect::<Vec<_>>()
        );
        assert!(files.iter().all(|f| !f.exists()) && gone.iter().all(|r| r.now.exists()));
        // Something else has taken the first name.
        std::fs::write(&files[0], "new").unwrap();
        let back = restore(&gone);
        assert_eq!(back, [dir.join("one (2).txt"), files[1].clone()]);
        assert!(back.iter().all(|f| std::fs::read(f).unwrap() == b"old"));
        assert_eq!(std::fs::read(&files[0]).unwrap(), b"new");
        assert!(gone.iter().all(|r| !r.now.exists()));
        assert!(restore(&gone).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
