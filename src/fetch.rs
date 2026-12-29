//! Downloads the files of the neural networks, once somebody wants them.
//!
//! Not every server can be reached from everywhere, so there are several with
//! the same file: Hugging Face, others that pass on its files, and ModelScope,
//! which keeps copies of its own. All are tried at once, and the quickest one is used; should it
//! fail on the way, the next one goes on from there. What comes is checked, so
//! it does not matter who it is from.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_CRC, WININET_E_INVALID_SERVER_RESPONSE};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result, w};

use crate::{meaning, ocr, people};

/// Neural networks that belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Brain {
    /// Read text in many languages and at any angle.
    Text,
    /// Find formulas and write them down.
    Formulas,
    /// Fills in what is behind something that was erased.
    Eraser,
    /// Tells the foreground from the background.
    Cutter,
    /// Finds pictures by what they show.
    Search,
    /// Tells the faces of people apart.
    People,
    /// Not a network at all, but the icons, for whoever wants them back.
    Icons,
}

/// Their files are only on one server, and on those that pass on what it has.
const OWN: [&str; 2] = ["breezedeus/", "metrika-labs/"];

const ZOO: &str = "https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models";

/// Read text before there was something better.
const OLD: [&str; 3] = ["text-eslav.onnx", "text-latin.onnx", "text-asian.onnx"];

/// A file that several servers have.
#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    pub mirrors: Vec<String>,
}

impl Brain {
    /// All networks.
    pub const ALL: [Self; 6] =
        [Self::Text, Self::Formulas, Self::Eraser, Self::Cutter, Self::Search, Self::People];

    /// The files it consists of.
    pub fn sources(self) -> Vec<Source> {
        let one = |name: &str, path: &str, bytes: u64, sha256: &str| {
            let servers =
                ["https://huggingface.co", "https://hf-mirror.com", "https://aifasthub.com"];
            let mut mirrors = servers.map(|s| format!("{s}/{path}")).to_vec();
            // It does not have those that people have made on their own.
            let copy = match path.split_once("/resolve/main/") {
                Some(("Carve/LaMa-ONNX", file)) => Some(("libstack/lama-fp32-onnx", file)),
                Some(_) if name == people::FILE => None,
                Some((from, _)) if OWN.iter().any(|own| from.starts_with(own)) => None,
                other => other,
            };
            if let Some((from, file)) = copy {
                mirrors.push(format!(
                    "https://www.modelscope.cn/api/v1/models/{from}/repo?Revision=master&FilePath={file}"
                ));
            }
            // Those who have made it keep it in a second place.
            if name == people::FILE {
                mirrors.push(format!("{ZOO}/face_recognition_sface/{}", people::ORIGINAL));
            }
            Source { name: name.to_owned(), bytes, sha256: sha256.to_owned(), mirrors }
        };
        match self {
            Self::Text => vec![
                one(
                    ocr::FINDER,
                    "PaddlePaddle/PP-OCRv5_mobile_det_onnx/resolve/main/inference.onnx",
                    4_826_518,
                    "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d",
                ),
                one(
                    ocr::WRITINGS[0],
                    "metrika-labs/PP-OCRv6_small_rec_cyrillic_onnx/resolve/main/inference.onnx",
                    12_520_635,
                    "2a65cb1e61be839195045783d6d85413374232cbaa7c9713a0c163c0ebf76e53",
                ),
                one(
                    ocr::SKIMMERS[0],
                    "metrika-labs/PP-OCRv6_tiny_rec_cyrillic_onnx/resolve/main/inference.onnx",
                    2_497_089,
                    "d771f6c56dcab919552b7e2e86aa502a8aec465d186cb72a47022afd8a829559",
                ),
                one(
                    ocr::WRITINGS[1],
                    "PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/main/inference.onnx",
                    21_159_378,
                    "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
                ),
                one(
                    ocr::SKIMMERS[1],
                    "PaddlePaddle/PP-OCRv6_tiny_rec_onnx/resolve/main/inference.onnx",
                    4_462_639,
                    "9ef676d6ed3c88256a2d92c640c44f25b0c40947e111b14b8be8f594091563e6",
                ),
            ],
            Self::Formulas => vec![
                one(
                    ocr::FORMULAS[0],
                    "breezedeus/pix2text-mfd/resolve/main/mfd-v20240618.onnx",
                    44_573_224,
                    "51a8854743b17ae654729af8db82a630c1ccfa06debf4856c8b28055f87d02c1",
                ),
                one(
                    ocr::FORMULAS[1],
                    "breezedeus/pix2text-mfr/resolve/main/encoder_model.onnx",
                    87_496_990,
                    "bd8d5c322792e9ec45793af5569e9748f82a3d728a9e00213dbfc56c1486f37d",
                ),
                one(
                    ocr::FORMULAS[2],
                    "breezedeus/pix2text-mfr/resolve/main/decoder_model.onnx",
                    30_114_937,
                    "fd0f92d7a012f3dae41e1ac79421aea0ea888b5a66cb3f9a004e424f82f3daed",
                ),
            ],
            Self::Eraser => vec![one(
                "lama.onnx",
                "Carve/LaMa-ONNX/resolve/main/lama_fp32.onnx",
                208_044_816,
                "1faef5301d78db7dda502fe59966957ec4b79dd64e16f03ed96913c7a4eb68d6",
            )],
            Self::Cutter => vec![one(
                "birefnet-lite.onnx",
                "onnx-community/BiRefNet_lite-ONNX/resolve/main/onnx/model_fp16.onnx",
                114_538_221,
                "d39b897ceb16ae654c1731f3dba0cf9b368d9cae74b5a57459b455cc8bfec402",
            )],
            Self::People => vec![one(
                people::FILE,
                &format!("opencv/face_recognition_sface/resolve/main/{}", people::ORIGINAL),
                38_696_353,
                "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79",
            )],
            Self::Icons => vec![crate::icons::source()],
            Self::Search => vec![
                one(
                    meaning::FILES[0],
                    "onnx-community/siglip2-base-patch32-256-ONNX/resolve/main/onnx/vision_model_uint8.onnx",
                    95_915_855,
                    "82b3e1153198db893a275b0bf08c787e88b60e3213379b2cef2efc31f9e91b9a",
                ),
                one(
                    meaning::FILES[1],
                    "onnx-community/siglip2-base-patch32-256-ONNX/resolve/main/onnx/text_model_uint8.onnx",
                    283_438_275,
                    "46614a439103fffabe33f3ab308f7f3e72361d6f105fe39a5078756ccbf62bc1",
                ),
                one(
                    meaning::FILES[2],
                    "onnx-community/siglip2-base-patch32-256-ONNX/resolve/main/tokenizer.model",
                    4_241_003,
                    "61a7b147390c64585d6c3543dd6fc636906c9af3865a5548f27f31aee1d4c8e2",
                ),
            ],
        }
    }

    pub fn bytes(self) -> u64 {
        self.sources().iter().map(|s| s.bytes).sum()
    }

    /// The only file, or the first one.
    pub fn file(self, dir: &Path) -> PathBuf {
        dir.join(&self.sources()[0].name)
    }

    /// Whether an earlier version is there, which somebody has wanted, but not this one.
    pub fn is_outdated(self, dir: &Path) -> bool {
        self == Self::Text && OLD.iter().any(|f| dir.join(f).exists()) && !self.is_here(dir)
    }

    /// Deletes what is left of an earlier version.
    pub fn tidy(self, dir: &Path) {
        if self == Self::Text {
            OLD.iter().for_each(|f| drop(std::fs::remove_file(dir.join(f))));
        }
    }

    /// Whether all of it has been downloaded.
    pub fn is_here(self, dir: &Path) -> bool {
        self.sources().iter().all(|s| s.is_here(dir))
    }

    pub fn delete(self, dir: &Path) {
        for s in self.sources() {
            let _ = std::fs::remove_file(dir.join(format!("{}.part", s.name)));
            let _ = std::fs::remove_file(dir.join(s.name));
        }
        self.tidy(dir);
    }
}

impl Source {
    fn is_here(&self, dir: &Path) -> bool {
        std::fs::metadata(dir.join(&self.name)).is_ok_and(|m| m.len() == self.bytes)
    }
}

/// Where these files are kept.
pub fn folder() -> Option<PathBuf> {
    if cfg!(test) {
        // What is on the computer must not make a difference.
        return std::env::var_os("MITE_MODELS").map(PathBuf::from);
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join(crate::APP_ID).join("models"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Trying the servers.
    Looking,
    /// Bytes that are here, and how many there are per second.
    Loading {
        done: u64,
        speed: f64,
    },
    /// Everything has arrived and is being looked at.
    Checking,
    Finished,
    Cancelled,
    Failed,
}

/// Longest wait for a server that does not answer.
const PATIENCE: i32 = 12_000;
/// What is read from each of them to see how quick it is.
const SAMPLE: u64 = 384 << 10;

/// Gets the files into `dir`, except those that are there. Returns the last
/// progress it has reported.
pub fn fetch(all: &[Source], dir: &Path, stop: &AtomicBool, report: &dyn Fn(Progress)) -> Progress {
    let mut before = 0;
    let mut how = Progress::Finished;
    for s in all {
        if !s.is_here(dir) {
            // Of several files, only the bytes are of interest.
            let tell = |p| match p {
                Progress::Loading { done, speed } => {
                    report(Progress::Loading { done: before + done, speed });
                }
                _ if before > 0 => {}
                p => report(p),
            };
            how = match try_all(s, dir, stop, &tell) {
                Ok(true) => Progress::Finished,
                Ok(false) => Progress::Cancelled,
                Err(_) => Progress::Failed,
            };
            if how != Progress::Finished {
                break;
            }
        }
        before += s.bytes;
    }
    report(how);
    how
}

/// Something small from the internet, of at most this many bytes.
pub fn small(url: &str, most: usize) -> Option<Vec<u8>> {
    let mut r = Response::get(url, 0, None).ok()?;
    let mut out = Vec::new();
    let mut buffer = vec![0u8; 16 << 10];
    loop {
        match r.read(&mut buffer).ok()? {
            0 => return (!out.is_empty()).then_some(out),
            n => out.extend(&buffer[..n]),
        }
        if out.len() > most {
            return None;
        }
    }
}

fn try_all(s: &Source, dir: &Path, stop: &AtomicBool, report: &dyn Fn(Progress)) -> Result<bool> {
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{}.part", s.name));
    report(Progress::Looking);
    let mut last = Error::from(WININET_E_INVALID_SERVER_RESPONSE);
    let order = quickest(s, stop);
    // Twice, in case a connection was only lost for a moment.
    for url in order.iter().chain(&order) {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        match load(s, url, &part, stop, report) {
            Ok(false) => return Ok(false),
            Ok(true) => {
                report(Progress::Checking);
                if sum(&part)?.eq_ignore_ascii_case(&s.sha256) {
                    std::fs::rename(&part, dir.join(&s.name))?;
                    return Ok(true);
                }
                // Something else than it should be; from the start with another.
                std::fs::remove_file(&part)?;
                last = ERROR_CRC.into();
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The servers that have the file, the quickest one first.
fn quickest(s: &Source, stop: &AtomicBool) -> Vec<String> {
    let (tell, told) = mpsc::channel();
    for url in &s.mirrors {
        let (tell, url, bytes) = (tell.clone(), url.clone(), s.bytes);
        std::thread::spawn(move || {
            let begun = Instant::now();
            let works = (|| {
                let mut r = Response::get(&url, 0, Some(SAMPLE.min(bytes) - 1))?;
                let mut buffer = vec![0u8; 64 << 10];
                let mut left = SAMPLE.min(bytes);
                while left > 0 {
                    let n = r.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    left = left.saturating_sub(n as u64);
                }
                Ok::<_, Error>(left == 0 && r.total == Some(bytes))
            })();
            let _ = tell.send((url, begun.elapsed(), works.unwrap_or(false)));
        });
    }
    drop(tell);
    let begun = Instant::now();
    let mut found: Vec<(String, Duration)> = Vec::new();
    loop {
        // Once one works, the others only get a little more time.
        let limit =
            found.first().map_or(Duration::from_secs(20), |f| f.1 * 2 + Duration::from_millis(400));
        match told.recv_timeout(Duration::from_millis(100)) {
            Ok((url, time, true)) => found.push((url, time)),
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if begun.elapsed() > limit || stop.load(Ordering::Relaxed) {
            break;
        }
    }
    found.sort_by_key(|f| f.1);
    let mut all: Vec<String> = found.into_iter().map(|f| f.0).collect();
    // The rest may still turn out to work.
    let rest: Vec<_> = s.mirrors.iter().filter(|m| !all.contains(m)).cloned().collect();
    all.extend(rest);
    all
}

/// Goes on with the file from one server. Returns whether all of it is there now
/// and not, that is, whether it was stopped.
fn load(
    s: &Source,
    url: &str,
    part: &Path,
    stop: &AtomicBool,
    report: &dyn Fn(Progress),
) -> Result<bool> {
    let mut file = File::options().create(true).write(true).truncate(false).open(part)?;
    let mut done = file.metadata()?.len();
    if done > s.bytes {
        file.set_len(0)?;
        done = 0;
    }
    if done == s.bytes {
        return Ok(true);
    }
    let mut r = Response::get(url, done, None)?;
    if r.total != Some(s.bytes) {
        return Err(WININET_E_INVALID_SERVER_RESPONSE.into());
    }
    // Not every server can start in the middle.
    done = r.from;
    file.set_len(done)?;
    file.seek(SeekFrom::Start(done))?;
    let mut buffer = vec![0u8; 128 << 10];
    let (mut speed, mut before, mut since) = (0.0f64, done, Instant::now());
    report(Progress::Loading { done, speed });
    while done < s.bytes {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let n = r.read(&mut buffer)?;
        if n == 0 {
            return Err(WININET_E_INVALID_SERVER_RESPONSE.into());
        }
        file.write_all(&buffer[..n])?;
        done += n as u64;
        let time = since.elapsed().as_secs_f64();
        if time > 0.25 {
            let now = (done - before) as f64 / time;
            // Without jumping up and down.
            speed = if speed == 0.0 { now } else { speed * 0.75 + now * 0.25 };
            (before, since) = (done, Instant::now());
            report(Progress::Loading { done, speed });
        }
    }
    file.sync_all()?;
    Ok(done == s.bytes)
}

pub fn sum(file: &Path) -> Result<String> {
    let mut file = File::open(file)?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut out = [0u8; 32];
    // SAFETY: the handle is used only here, and destroyed at the end.
    unsafe {
        let mut hash = BCRYPT_HASH_HANDLE::default();
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0).ok()?;
        let mut run = || -> Result<()> {
            loop {
                let n = file.read(&mut buffer)?;
                if n == 0 {
                    return BCryptFinishHash(hash, &mut out, 0).ok();
                }
                BCryptHashData(hash, &buffer[..n], 0).ok()?;
            }
        };
        let done = run();
        let _ = BCryptDestroyHash(hash);
        done?;
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

/// A handle of WinHTTP that is closed in the end.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(h: *mut core::ffi::c_void) -> Result<Self> {
        if h.is_null() { Err(Error::from_thread()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: ours, and not used any more.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// The parts of an address: host, port, whether it is secure, and the rest.
fn parts(url: &str) -> Result<([u16; 256], u16, bool, [u16; 2048])> {
    let url: Vec<u16> = url.encode_utf16().collect();
    let (mut host, mut path) = ([0u16; 256], [0u16; 2048]);
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: PWSTR(host.as_mut_ptr()),
        dwHostNameLength: host.len() as u32,
        lpszUrlPath: PWSTR(path.as_mut_ptr()),
        dwUrlPathLength: path.len() as u32,
        ..Default::default()
    };
    // SAFETY: the buffers are as long as they are said to be, and outlive the call.
    unsafe { WinHttpCrackUrl(&url, 0, &mut parts)? };
    Ok((host, parts.nPort, parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS, path))
}

/// A server that is asked for many small things: the connection is kept.
pub struct Site {
    // It has to go before the session.
    connection: Handle,
    _session: Handle,
    host: [u16; 256],
    secure: bool,
}

impl Site {
    pub fn open(url: &str) -> Result<Self> {
        let (host, port, secure, _) = parts(url)?;
        let agent = HSTRING::from(concat!("Mite/", env!("CARGO_PKG_VERSION")));
        let how = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        // SAFETY: all strings outlive the calls.
        unsafe {
            let session = Handle::new(WinHttpOpen(&agent, how, None, None, 0))?;
            WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE)?;
            let connection =
                Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0))?;
            Ok(Self { connection, _session: session, host, secure })
        }
    }

    /// Whether this is the server for an address.
    pub fn has(&self, url: &str) -> bool {
        parts(url).is_ok_and(|(host, _, secure, _)| host == self.host && secure == self.secure)
    }

    fn ask(&self, url: &str) -> Result<Handle> {
        let (.., path) = parts(url)?;
        let flags = if self.secure { WINHTTP_FLAG_SECURE } else { Default::default() };
        let (path, none) = (PCWSTR(path.as_ptr()), std::ptr::null());
        // SAFETY: all strings outlive the call.
        unsafe {
            let request =
                WinHttpOpenRequest(self.connection.0, w!("GET"), path, None, None, none, flags);
            Handle::new(request)
        }
    }

    /// Something of at most this many bytes, which may come packed.
    pub fn get(&self, url: &str, most: usize) -> Result<Vec<u8>> {
        let request = self.ask(url)?;
        let unpack = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        let unpack = unpack.to_ne_bytes();
        // SAFETY: the request is alive.
        unsafe {
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DECOMPRESSION, Some(&unpack))?;
            WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        }
        if header(&request, WINHTTP_QUERY_STATUS_CODE).as_deref() != Some("200") {
            return Err(WININET_E_INVALID_SERVER_RESPONSE.into());
        }
        let (mut out, mut buffer) = (Vec::new(), vec![0u8; 64 << 10]);
        loop {
            match read(&request, &mut buffer)? {
                0 => return Ok(out),
                n => out.extend(&buffer[..n]),
            }
            if out.len() > most {
                return Err(WININET_E_INVALID_SERVER_RESPONSE.into());
            }
        }
    }
}

fn header(request: &Handle, what: u32) -> Option<String> {
    let mut value = [0u16; 128];
    let mut size = size_of_val(&value) as u32;
    let to = Some(value.as_mut_ptr().cast());
    // SAFETY: the buffer is as long as the call is told.
    unsafe {
        WinHttpQueryHeaders(request.0, what, None, to, &mut size, std::ptr::null_mut()).ok()?;
    }
    Some(String::from_utf16_lossy(&value[..(size as usize / 2).min(value.len())]))
}

/// Returns 0 at the end.
fn read(request: &Handle, buffer: &mut [u8]) -> Result<usize> {
    let mut read = 0;
    // SAFETY: the buffer is as long as the call is told.
    unsafe {
        let to = buffer.as_mut_ptr().cast();
        WinHttpReadData(request.0, to, buffer.len() as u32, &mut read)?;
    }
    Ok(read as usize)
}

struct Response {
    request: Handle,
    // It has to go after the request.
    _site: Site,
    /// The first byte that will be read, and how many the whole file has.
    from: u64,
    total: Option<u64>,
}

impl Response {
    fn get(url: &str, from: u64, to: Option<u64>) -> Result<Self> {
        let site = Site::open(url)?;
        let request = site.ask(url)?;
        let end = to.map(|v| v.to_string()).unwrap_or_default();
        let range: Vec<u16> = format!("Range: bytes={from}-{end}").encode_utf16().collect();
        // SAFETY: the request is alive.
        unsafe {
            WinHttpSendRequest(request.0, Some(&range), None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        }
        let text = |what: u32| header(&request, what);
        let number = |s: &str| s.trim().parse::<u64>().ok();
        let (from, total) = match text(WINHTTP_QUERY_STATUS_CODE).as_deref() {
            Some("200") => (0, text(WINHTTP_QUERY_CONTENT_LENGTH).and_then(|t| number(&t))),
            Some("206") => {
                // "bytes 0-99/1234"
                let range = text(WINHTTP_QUERY_CONTENT_RANGE).unwrap_or_default();
                let start = range.trim_start_matches("bytes ").split('-').next();
                if start.and_then(number) != Some(from) {
                    return Err(WININET_E_INVALID_SERVER_RESPONSE.into());
                }
                (from, range.rsplit('/').next().and_then(number))
            }
            _ => return Err(WININET_E_INVALID_SERVER_RESPONSE.into()),
        };
        Ok(Self { request, _site: site, from, total })
    }

    /// Returns 0 at the end.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        read(&self.request, buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// Serves these bytes, but breaks off after `most` of them.
    fn server(data: Vec<u8>, most: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (mut from, mut to) = (0, data.len() - 1);
                for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                    let Ok(line) = line else { break };
                    if let Some(range) = line.strip_prefix("Range: bytes=") {
                        let (a, b) = range.split_once('-').unwrap();
                        from = a.parse().unwrap();
                        to = b.parse().unwrap_or(to);
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes \
                     {from}-{to}/{}\r\nConnection: close\r\n\r\n",
                    to + 1 - from,
                    data.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&data[from..=to.min(from + most)]);
            }
        });
        address
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn data() -> Vec<u8> {
        (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
    }

    fn source(dir: &Path, mirrors: Vec<String>) -> Source {
        std::fs::write(dir.join("right"), data()).unwrap();
        let sha256 = sum(&dir.join("right")).unwrap();
        Source { name: "file".to_owned(), bytes: 3_000_000, sha256, mirrors }
    }

    /// Servers that only pass on the files of another are of no use without it.
    #[test]
    fn most_files_are_kept_elsewhere_too() {
        for s in Brain::ALL.into_iter().flat_map(Brain::sources) {
            let own =
                |m: &&String| ["//www.modelscope.cn/", "//media.git"].iter().any(|h| m.contains(h));
            let own = s.mirrors.iter().filter(own).count();
            let alone = OWN.iter().any(|from| s.mirrors[0].contains(from));
            assert_eq!(own, usize::from(!alone), "{}", s.name);
            assert_eq!(s.mirrors.len(), 3 + own);
        }
    }

    #[test]
    fn only_its_own_files_are_deleted() {
        let dir = folder("delete");
        for s in Brain::ALL.into_iter().flat_map(Brain::sources) {
            std::fs::write(dir.join(s.name), "x").unwrap();
        }
        let part = format!("{}.part", ocr::WRITINGS[1]);
        std::fs::write(dir.join(part), "x").unwrap();
        std::fs::write(dir.join(OLD[0]), "x").unwrap();
        assert!(Brain::Text.is_outdated(&dir), "none of them is as large as it should be");
        Brain::Text.delete(&dir);
        let left = |b: Brain| b.sources().iter().filter(|s| dir.join(&s.name).exists()).count();
        assert_eq!(Brain::ALL.map(left), [0, 3, 1, 1, 3, 1]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 9);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn several_files_are_one() {
        let dir = folder("several");
        let s = source(&dir, vec![server(data(), usize::MAX - 3_000_000)]);
        let all =
            [Source { name: "a".to_owned(), ..s.clone() }, Source { name: "b".to_owned(), ..s }];
        std::fs::write(dir.join("a"), data()).unwrap();
        let last = Mutex::new(0);
        let tell = |p| match p {
            Progress::Loading { done, .. } => *last.lock().unwrap() = done,
            Progress::Looking | Progress::Checking => panic!("only for the first one"),
            _ => {}
        };
        assert_eq!(fetch(&all, &dir, &AtomicBool::new(false), &tell), Progress::Finished);
        assert!(all.iter().all(|s| s.is_here(&dir)) && *last.lock().unwrap() >= 3_000_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn another_server_goes_on() {
        let dir = folder("mirrors");
        let mut wrong = data();
        wrong[2_000_000] ^= 1;
        let mirrors = vec![
            "http://127.0.0.1:1/file".to_owned(),
            // Would be the end of it, were it the only one.
            server(data(), 1_000_000),
            server(data(), usize::MAX - 3_000_000),
        ];
        let s = source(&dir, mirrors);
        let seen = Mutex::new(Vec::new());
        let stop = AtomicBool::new(false);
        let how = fetch(std::slice::from_ref(&s), &dir, &stop, &|p| seen.lock().unwrap().push(p));
        assert_eq!(how, Progress::Finished);
        assert!(std::fs::read(dir.join("file")).unwrap() == data());
        assert_eq!(seen.lock().unwrap()[0], Progress::Looking);

        // Of the right size, but not the right file.
        std::fs::remove_file(dir.join("file")).unwrap();
        let s = Source { mirrors: vec![server(wrong, usize::MAX - 3_000_000)], ..s };
        assert_eq!(fetch(std::slice::from_ref(&s), &dir, &stop, &|_| ()), Progress::Failed);
        assert!(!dir.join("file").exists());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(fetch(std::slice::from_ref(&s), &dir, &stop, &|_| ()), Progress::Cancelled);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Asks the real servers for a small part: `cargo test real_mirrors -- --ignored`.
    #[test]
    #[ignore]
    fn real_mirrors() {
        for s in Brain::ALL.into_iter().flat_map(Brain::sources) {
            let asked = s.mirrors.iter().map(|url| {
                let r = Response::get(url, 1000, Some(2000)).map(|r| (r.from, r.total));
                println!("{url}: {r:?}");
                r.is_ok_and(|r| r == (1000, Some(s.bytes)))
            });
            // Not each of them can be reached from everywhere.
            assert!(asked.filter(|works| *works).count() >= 1);
            println!("quickest: {:?}", quickest(&s, &AtomicBool::new(false)));
        }
    }
}
