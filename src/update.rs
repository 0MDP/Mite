//! Newer versions of Mite: whether there is one, and putting it in the place of this
//! one. GitHub is asked for the latest release, about once a day and only if the user
//! has not switched that off. Nothing is sent but the version of this program.
//!
//! What is downloaded is the file that installs Mite. GitHub itself says which
//! checksum it must have, so it does not matter which server the file came from.

use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Data::Json::JsonObject;
use windows::core::HSTRING;

use crate::fetch::{self, Progress, Source};
use crate::{data, icons, setup};

const LATEST: &str = "https://api.github.com/repos/0MDP/Mite/releases/latest";
/// The answer tells about every file of the release, and what is new in it.
const MOST: usize = 2 << 20;
/// How often it is asked.
const EVERY: u64 = 20 * 60 * 60;
/// When it is seen whether that long has gone by, for windows that stay open.
pub const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
/// Not while there is better to do.
pub const FIRST_LOOK: Duration = Duration::from_secs(5);

/// A newer version, and the file with it.
#[derive(Clone, Debug)]
pub struct Found {
    pub version: String,
    pub file: Source,
}

/// What comes of it in the background.
pub enum News {
    /// None if there is nothing newer.
    Asked(std::result::Result<Option<Found>, ()>),
    Loading(Progress),
    /// Whether the next start will be that of the newer version.
    Replaced(bool),
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether it is time to ask again. A clock may have been wrong once.
pub fn is_due(last: u64, now: u64) -> bool {
    last > now || now - last >= EVERY
}

pub fn ask() -> std::result::Result<Option<Found>, ()> {
    let answer = fetch::small(LATEST, MOST).ok_or(())?;
    let text = String::from_utf8(answer).map_err(drop)?;
    newer(&text, env!("CARGO_PKG_VERSION")).ok_or(())
}

/// "1.2.3", also with a "v".
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

/// The outer None is an answer that makes no sense.
fn newer(answer: &str, own: &str) -> Option<Option<Found>> {
    let answer = JsonObject::Parse(&HSTRING::from(answer)).ok()?;
    let tag = answer.GetNamedString(&HSTRING::from("tag_name")).ok()?.to_string_lossy();
    if numbers(&tag)? <= numbers(own)? {
        return Some(None);
    }
    let version = tag.trim_start_matches('v').to_owned();
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    let name = format!("Mite-{version}-{arch}-setup.exe");
    for file in &answer.GetNamedArray(&HSTRING::from("assets")).ok()? {
        let file = file.GetObject().ok()?;
        let text =
            |key: &str| Some(file.GetNamedString(&HSTRING::from(key)).ok()?.to_string_lossy());
        if text("name")? != name {
            continue;
        }
        let bytes = file.GetNamedNumber(&HSTRING::from("size")).ok()? as u64;
        let sha256 = text("digest")?.strip_prefix("sha256:")?.to_owned();
        let mirrors = icons::mirrors(&tag, &name);
        return Some(Some(Found { version, file: Source { name, bytes, sha256, mirrors } }));
    }
    // The files are still on their way there.
    Some(None)
}

fn folder() -> Option<PathBuf> {
    data::folder().map(|dir| dir.join("update"))
}

/// Downloads it and puts it in the place of this program.
pub fn replace(found: &Found, icons: bool, stop: &AtomicBool, tell: &dyn Fn(News)) {
    let Some(dir) = folder() else { return tell(News::Replaced(false)) };
    let all = std::slice::from_ref(&found.file);
    let how = fetch::fetch(all, &dir, stop, &|p| tell(News::Loading(p)));
    if how != Progress::Finished {
        return;
    }
    let file = dir.join(&found.file.name);
    // It may have been there from an earlier attempt.
    let right = fetch::sum(&file).is_ok_and(|s| s.eq_ignore_ascii_case(&found.file.sha256));
    let done = if right { put_in(&file, icons) } else { Err(Error::other("another file")) };
    let _ = std::fs::remove_dir_all(&dir);
    tell(News::Replaced(done.is_ok()));
}

fn put_in(file: &Path, icons: bool) -> Result<()> {
    if !setup::is_installed() {
        return setup::renew(file, &std::env::current_exe()?, icons);
    }
    // Only the newer version knows what else it has to tell Windows.
    let done = std::process::Command::new(file).args(["--install", "--quiet"]).status()?;
    if done.success() { Ok(()) } else { Err(Error::other("not installed")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &str, file: &str) -> String {
        format!(
            r#"{{"tag_name": "{tag}", "body": "What is \"name\": new", "assets": [
                {{"name": "mite.icons", "size": 5, "digest": "sha256:aa", "uploader": {{"id": 1}}}},
                {{"name": "{file}", "size": 5600000, "digest": "sha256:0Fab"}}]}}"#
        )
    }

    #[test]
    fn only_newer_versions_are_found() {
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let file = format!("Mite-0.10.0-{arch}-setup.exe");
        let there = answer("v0.10.0", &file);
        let found = newer(&there, "0.9.1").unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.file.bytes), ("0.10.0", 5_600_000));
        assert_eq!((found.file.name.as_str(), found.file.sha256.as_str()), (&*file, "0Fab"));
        let own = format!("https://github.com/0MDP/Mite/releases/download/v0.10.0/{file}");
        assert_eq!(found.file.mirrors[0], own);
        assert!(found.file.mirrors.len() > 1);
        assert!(newer(&there, "0.10.0").unwrap().is_none());
        assert!(newer(&there, "1.0.0").unwrap().is_none());
        // Not for this computer, or not yet.
        assert!(newer(&answer("v0.10.0", "Mite.exe"), "0.9.1").unwrap().is_none());
        assert!(newer(r#"{"message": "Not Found"}"#, "0.9.1").is_none());
        assert!(newer("<html>", "0.9.1").is_none());
        assert!(newer(&answer("nightly", &file), "0.9.1").is_none());
    }

    /// Needs the internet: another program has releases, too, but no files for this one.
    #[test]
    #[ignore]
    fn github_is_understood() {
        let url = LATEST.replace("0MDP/Mite", "BurntSushi/ripgrep");
        let answer = String::from_utf8(fetch::small(&url, MOST).unwrap()).unwrap();
        assert!(newer(&answer, "0.1.0").unwrap().is_none());
        assert!(answer.contains("\"digest\":\"sha256:"));
    }

    #[test]
    fn it_is_asked_about_once_a_day() {
        assert!(is_due(0, now()));
        assert!(!is_due(1000, 1000 + EVERY - 1) && is_due(1000, 1000 + EVERY));
        assert!(is_due(5000, 1000), "the clock was wrong");
    }
}
