//! Puts Mite among the programs of the current user, and takes it away again.
//! Nothing of this needs the rights of an administrator.
//!
//! The file people download to install Mite is Mite itself with the packed program
//! at its end, see `examples/pack.rs`. A portable copy can install itself, too.

use std::ffi::OsStr;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use windows::Win32::Storage::Compression::{
    COMPRESS_ALGORITHM_LZMS, CloseDecompressor, CreateDecompressor, DECOMPRESSOR_HANDLE, Decompress,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegDeleteKeyValueW, RegDeleteTreeW,
    RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
    SHChangeNotify, ShellLink,
};
use windows::core::{HSTRING, Interface};

use crate::settings::Settings;
use crate::{APP_NAME, data, folder, icons, shell};

const EXE: &str = "mite.exe";
const LINK: &str = "Mite.lnk";
/// Begins the names of older versions that were still running.
const OLD: &str = "mite-old-";
/// What comes before the packed program.
const MAGIC: &[u8] = b"MITEPACK";

const CLASSES: &str = "Software\\Classes";
/// Kinds of files, for Windows.
const PICTURE: &str = "Mite.Picture";
const VIDEO: &str = "Mite.Video";
const OWN: &str = "Software\\Mite";
const ABILITIES: &str = "Software\\Mite\\Capabilities";
const APPLICATIONS: &str = "Software\\RegisteredApplications";
const LISTED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Mite";
const PATHS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\mite.exe";

/// Where Windows lets one choose what opens which files.
pub const DEFAULT_APPS: &str = "ms-settings:defaultapps?registeredAppUser=Mite";

/// Where programs of a single user belong.
fn home() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join(APP_NAME))
}

/// Whether this is the copy that has been installed.
pub fn is_installed() -> bool {
    let own = std::env::current_exe().ok();
    own.is_some_and(|own| own.parent() == home().as_deref())
}

/// Whether some copy has been.
pub fn is_there() -> bool {
    home().is_some_and(|dir| dir.join(EXE).is_file())
}

// ---- What the downloaded file carries ----

/// The program and its icons.
struct Load {
    program: Vec<u8>,
    icons: Vec<u8>,
}

/// Where the last section of a program ends; what follows is not part of it.
fn end_of_program(head: &[u8]) -> Option<u64> {
    let two = |at: usize| Some(u16::from_le_bytes(*head.get(at..)?.first_chunk()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(*head.get(at..)?.first_chunk()?));
    let pe = four(0x3c)? as usize;
    if head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = pe + 24 + two(pe + 20)?;
    let end = |n: usize| {
        let at = sections + n * 40;
        Some(u64::from(four(at + 16)?) + u64::from(four(at + 20)?))
    };
    (0..two(pe + 6)?).map(end).try_fold(0, |last, one| Some(last.max(one?)))
}

/// The packed part of a program, with its size once it is unpacked.
fn packed(program: &Path) -> Option<(Vec<u8>, usize)> {
    let mut file = std::fs::File::open(program).ok()?;
    let mut head = [0; 4096];
    file.read_exact(&mut head).ok()?;
    file.seek(SeekFrom::Start(end_of_program(&head)?)).ok()?;
    let mut sign = [0; 16];
    file.read_exact(&mut sign).ok()?;
    if !sign.starts_with(MAGIC) {
        return None;
    }
    let size = |at: usize| u32::from_le_bytes(*sign[at..].first_chunk().unwrap_or(&[0; 4]));
    let mut all = vec![0; size(8) as usize];
    file.read_exact(&mut all).ok()?;
    Some((all, size(12) as usize))
}

/// Whether this is the file that installs Mite.
pub fn is_setup() -> bool {
    std::env::current_exe().is_ok_and(|own| packed(&own).is_some())
}

fn unpack(packed: &[u8], size: usize) -> Result<Load> {
    let mut all = vec![0u8; size];
    let mut handle = DECOMPRESSOR_HANDLE::default();
    let mut done = 0;
    // SAFETY: both buffers are as long as is said; the handle is closed afterwards.
    unsafe {
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut handle)?;
        let from = Some(packed.as_ptr().cast());
        let to = Some(all.as_mut_ptr().cast());
        let result = Decompress(handle, from, packed.len(), to, size, Some(&mut done));
        let _ = CloseDecompressor(handle);
        result?;
    }
    let broken = || Error::from(ErrorKind::InvalidData);
    let (length, rest) = all.split_first_chunk().filter(|_| done == size).ok_or_else(broken)?;
    let (program, icons) =
        rest.split_at_checked(u32::from_le_bytes(*length) as usize).ok_or_else(broken)?;
    Ok(Load { program: program.to_vec(), icons: icons.to_vec() })
}

/// What is to be installed: what this file carries, or a copy of this program.
fn load() -> Result<Load> {
    let own = std::env::current_exe()?;
    if let Some((packed, size)) = packed(&own) {
        return unpack(&packed, size);
    }
    // Whoever did not want the icons does not get them here either.
    let icons = std::fs::read(own.with_file_name(icons::FILE)).unwrap_or_default();
    Ok(Load { program: std::fs::read(own)?, icons })
}

// ---- Installing ----

/// A program that is running cannot be deleted or overwritten, but moved.
fn put_aside(file: &Path) -> Result<()> {
    if !file.exists() || std::fs::remove_file(file).is_ok() {
        return Ok(());
    }
    let name = format!("{OLD}{}.exe", std::process::id());
    // A portable copy may be on another drive, where it can only stay.
    std::fs::rename(file, std::env::temp_dir().join(&name))
        .or_else(|_| std::fs::rename(file, file.with_file_name(&name)))
}

/// Deletes what was put aside and is not running any more.
pub fn tidy() {
    let own = std::env::current_exe().ok();
    let beside = own.as_deref().and_then(Path::parent).map(Path::to_owned);
    for dir in beside.into_iter().chain([std::env::temp_dir()]) {
        for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if file.file_name().to_str().is_some_and(|n| n.starts_with(OLD)) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
}

/// Puts the program and the icons where they belong. The icons go if there are none
/// to replace them: those of another version are of no use.
fn place(load: &Load, exe: &Path) -> Result<()> {
    // Complete before the older one goes.
    let new = exe.with_extension("new");
    std::fs::write(&new, &load.program)?;
    put_aside(exe).and_then(|()| std::fs::rename(&new, exe)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })?;
    let icons = exe.with_file_name(icons::FILE);
    if load.icons.is_empty() {
        let _ = std::fs::remove_file(icons);
        return Ok(());
    }
    std::fs::write(icons, &load.icons)
}

/// Replaces a copy that is not installed with what a downloaded file carries.
pub fn renew(from: &Path, exe: &Path, icons: bool) -> Result<()> {
    let (packed, size) = packed(from).ok_or_else(|| Error::from(ErrorKind::InvalidData))?;
    let mut load = unpack(&packed, size)?;
    if !icons {
        load.icons.clear();
    }
    place(&load, exe)
}

/// Returns where the program is now. An older version is replaced.
pub fn install(on_desktop: bool) -> Result<PathBuf> {
    let missing = || Error::from(ErrorKind::NotFound);
    let dir = home().ok_or_else(missing)?;
    let mut load = load()?;
    if Settings::load().icons == Some(false) {
        // They were declined, which counts for every version.
        load.icons.clear();
    }
    std::fs::create_dir_all(&dir)?;
    let exe = dir.join(EXE);
    place(&load, &exe)?;

    register(&exe)?;
    let command = format!("\"{}\" --uninstall", exe.display());
    set(PATHS, "", &exe.display().to_string())?;
    for (name, value) in [
        ("DisplayName", APP_NAME),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", "0MDP"),
        ("DisplayIcon", &exe.display().to_string()),
        ("InstallLocation", &dir.display().to_string()),
        ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY")),
        ("UninstallString", &command),
        ("QuietUninstallString", &format!("{command} --quiet")),
    ] {
        set(LISTED, name, value)?;
    }
    let size = (load.program.len() + load.icons.len()) / 1024;
    for (name, value) in [("EstimatedSize", size as u32), ("NoModify", 1), ("NoRepair", 1)] {
        write(LISTED, name, REG_DWORD, &value.to_le_bytes())?;
    }

    let programs = shell::known_folder(FOLDERID_Programs).ok_or_else(missing)?;
    link(&programs.join(LINK), &exe)?;
    if on_desktop && let Some(desktop) = shell::known_folder(FOLDERID_Desktop) {
        link(&desktop.join(LINK), &exe)?;
    }
    Ok(exe)
}

/// Makes a shortcut.
fn link(file: &Path, exe: &Path) -> Result<()> {
    let hs = |p: &Path| HSTRING::from(p.as_os_str());
    // SAFETY: COM runs on this thread; the strings outlive the calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&hs(exe))?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&hs(dir))?;
        }
        link.cast::<IPersistFile>()?.Save(&hs(file), true)?;
    }
    Ok(())
}

// ---- What Windows knows ----

fn write(key: &str, name: &str, kind: REG_VALUE_TYPE, value: &[u8]) -> Result<()> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let data = Some(value.as_ptr().cast());
    // SAFETY: the value is as long as is said, and all outlives the call.
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, kind.0, data, value.len() as u32)
    };
    Ok(r.ok()?)
}

fn set(key: &str, name: &str, value: &str) -> Result<()> {
    let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    write(key, name, REG_SZ, &wide)
}

/// Every kind of file with its extension. Raw pictures are among them.
fn kinds() -> impl Iterator<Item = (&'static str, &'static str)> {
    let one = |videos, kind| folder::extensions(videos).into_iter().map(move |ext| (ext, kind));
    one(false, PICTURE).chain([(folder::ICON, PICTURE)]).chain(one(true, VIDEO))
}

/// Tells Windows what this program can open. Which program does open something is
/// for the user to choose, in the settings of Windows; no program may do that.
fn register(exe: &Path) -> Result<()> {
    let open = format!("\"{}\" \"%1\"", exe.display());
    // The number is that of the icon in `build.rs`.
    let icon = format!("\"{}\",-2", exe.display());
    let program = format!("{CLASSES}\\Applications\\{EXE}");
    let s = crate::i18n::strings(crate::settings::Language::Auto);
    for (class, name) in [(PICTURE, s.picture_file), (VIDEO, s.video_file), (EXE, "")] {
        let key = if class == EXE { program.clone() } else { format!("{CLASSES}\\{class}") };
        if !name.is_empty() {
            set(&key, "", name)?;
        }
        set(&format!("{key}\\DefaultIcon"), "", &icon)?;
        set(&format!("{key}\\shell\\open\\command"), "", &open)?;
    }
    set(&program, "FriendlyAppName", APP_NAME)?;
    set(ABILITIES, "ApplicationName", APP_NAME)?;
    set(ABILITIES, "ApplicationDescription", s.about_program)?;
    set(ABILITIES, "ApplicationIcon", &format!("{},0", exe.display()))?;
    for (ext, kind) in kinds() {
        set(&format!("{program}\\SupportedTypes"), &format!(".{ext}"), "")?;
        set(&format!("{ABILITIES}\\FileAssociations"), &format!(".{ext}"), kind)?;
        set(&format!("{CLASSES}\\.{ext}\\OpenWithProgids"), kind, "")?;
    }
    set(APPLICATIONS, APP_NAME, ABILITIES)?;
    tell_windows();
    Ok(())
}

/// Before the user is asked to choose this program, Windows has to know it.
pub fn introduce() -> Result<()> {
    register(&std::env::current_exe()?)
}

fn tell_windows() {
    // SAFETY: this event has no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn unregister() {
    let value = |key: &str, name: &str| {
        // SAFETY: the strings outlive the call. It may not be there.
        let _ = unsafe {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
        };
    };
    value(APPLICATIONS, APP_NAME);
    for (ext, kind) in kinds() {
        value(&format!("{CLASSES}\\.{ext}\\OpenWithProgids"), kind);
    }
    let [picture, video] = [PICTURE, VIDEO].map(|kind| format!("{CLASSES}\\{kind}"));
    let program = format!("{CLASSES}\\Applications\\{EXE}");
    for key in [picture.as_str(), &video, &program, OWN, PATHS, LISTED] {
        // SAFETY: as above.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
    }
    tell_windows();
}

// ---- Removing ----

/// Takes away what `install` has made, and with `forget` also everything that Mite
/// remembers. Pictures of the user are never touched.
pub fn remove(forget: bool) -> Result<()> {
    let dir = home().ok_or_else(|| Error::from(ErrorKind::NotFound))?;
    put_aside(&dir.join(EXE))?;
    let _ = std::fs::remove_file(dir.join(icons::FILE));
    // Only if there is nothing else in it.
    let _ = std::fs::remove_dir(&dir);
    for place in [FOLDERID_Programs, FOLDERID_Desktop] {
        if let Some(place) = shell::known_folder(place) {
            let _ = std::fs::remove_file(place.join(LINK));
        }
    }
    unregister();
    if forget && let Some(dir) = data::usual().filter(|dir| dir.is_dir()) {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Starts the installed program.
pub fn launch(exe: &Path) -> Result<()> {
    std::process::Command::new(exe).spawn().map(drop)
}

/// Starts this program again, or what has taken its place by now.
pub fn restart(shown: Option<&Path>) -> Result<()> {
    std::process::Command::new(std::env::current_exe()?).args(shown).spawn().map(drop)
}

/// What the program was started for, if not to show pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Install,
    Remove,
}

/// Does it without showing or asking anything, for those who install programs with
/// other programs.
pub fn quietly(task: Task) -> Result<()> {
    match task {
        Task::Install => install(false).map(drop),
        Task::Remove => remove(false),
    }
}

/// Whether an argument is the given switch, however it is written.
pub fn is_switch(arg: &OsStr, name: &str) -> bool {
    arg.to_str().is_some_and(|a| {
        a.strip_prefix("--").or_else(|| a.strip_prefix('/')).is_some_and(|a| a == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_program_is_found() {
        let own = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let end = end_of_program(&own[..4096]).unwrap();
        assert_eq!(end, own.len() as u64);
        assert_eq!(end_of_program(b"MZ"), None);
        assert!(!is_setup());
    }

    /// Needs the path of a file made by `tools/package.ps1` in `MITE_SETUP`.
    #[test]
    #[ignore]
    fn a_copy_replaces_itself() {
        let setup = PathBuf::from(std::env::var_os("MITE_SETUP").unwrap());
        let dir = std::env::temp_dir().join(format!("mite-renew-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("My Mite.exe");
        // Something that is running, and so cannot be overwritten.
        let ping = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32\\PING.EXE");
        std::fs::copy(ping, &exe).unwrap();
        let running = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).spawn();
        let mut running = running.unwrap();
        renew(&setup, &exe, true).unwrap();
        let _ = running.kill();
        let _ = running.wait();
        let size = |name: &str| std::fs::metadata(dir.join(name)).map(|m| m.len());
        assert!(size("My Mite.exe").unwrap() > 1 << 20 && size(icons::FILE).unwrap() > 1 << 16);
        renew(&setup, &exe, false).unwrap();
        assert!(size(icons::FILE).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_kind_of_file_is_offered_once() {
        let mut all: Vec<_> = kinds().map(|(ext, _)| ext).collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(all.contains(&"heic") && all.contains(&"ico") && all.contains(&"mp4"));
    }

    #[test]
    fn switches_are_told_from_files() {
        assert!(is_switch(OsStr::new("--quiet"), "quiet"));
        assert!(is_switch(OsStr::new("/quiet"), "quiet"));
        assert!(!is_switch(OsStr::new("quiet"), "quiet"));
    }
}
