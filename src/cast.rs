//! Showing pictures and videos on a TV in the local network.
//!
//! Two kinds of devices are looked for: those with Google Cast (Chromecast,
//! Android TV, Google TV), and DLNA renderers, which most other TVs are. Both
//! are told an address and fetch the file from there themselves, so a small web
//! server runs on this computer as long as something is shown.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::Sockets::{SocketProtectionLevel, StreamSocket};
use windows::Networking::{HostName, HostNameType};
use windows::Security::Cryptography::Certificates::ChainValidationResult;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::Networking::WinSock::{IP_MULTICAST_IF, IPPROTO_IP, SOCKET, setsockopt};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

use crate::web::{self, Body, Item, Server};
use crate::{decode, export, folder};

/// Devices answer within a moment, but not all of them the first time.
const LOOK_TIME: Duration = Duration::from_secs(4);
/// Largest side of a picture for a TV.
const SCREEN: (u32, u32) = (3840, 2160);

const MDNS: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
const SSDP: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
const CAST_SERVICE: &str = "_googlecast._tcp.local";
const AV_TRANSPORT: &str = "urn:schemas-upnp-org:service:AVTransport:1";

#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// Google Cast.
    Cast,
    /// DLNA, with the path its commands go to.
    Renderer(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    at: SocketAddr,
    pub way: Way,
}

#[cfg(test)]
impl Device {
    /// One that nobody will find there.
    pub fn nowhere(name: &str) -> Self {
        Self { name: name.to_owned(), at: ([127, 0, 0, 1], 9).into(), way: Way::Cast }
    }
}

/// What a caster tells about itself.
pub enum News {
    /// The file is on its way to the screen.
    Shown,
    /// The device cannot show this one.
    Refused,
    /// Could not be reached, or has gone.
    Ended,
}

// ---- Finding devices ----

/// Looks for devices for a few seconds; `found` gets each of them once.
pub fn look(mut found: impl FnMut(Device)) {
    let sockets: Vec<UdpSocket> = addresses().into_iter().filter_map(|ip| open(ip).ok()).collect();
    let question = question(CAST_SERVICE);
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\n\
                  MX: 2\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
    let begun = Instant::now();
    let (mut asked, mut known) = (0, Vec::<Device>::new());
    let mut locations = Vec::new();
    let mut buf = [0u8; 9000];
    while begun.elapsed() < LOOK_TIME && !sockets.is_empty() {
        if begun.elapsed() >= Duration::from_millis(1200) * asked {
            asked += 1;
            for s in &sockets {
                let _ = s.send_to(&question, MDNS);
                let _ = s.send_to(search.as_bytes(), SSDP);
            }
        }
        for s in &sockets {
            while let Ok((n, from)) = s.recv_from(&mut buf) {
                let answer = &buf[..n];
                let device = if answer.starts_with(b"HTTP/") {
                    let text = String::from_utf8_lossy(answer);
                    // Only what is on the device itself.
                    let Some(url) = header(&text, "location").and_then(|l| Url::parse(&l)) else {
                        continue;
                    };
                    if url.at.ip() != from.ip() || locations.contains(&url) {
                        continue;
                    }
                    locations.push(url.clone());
                    renderer(&url)
                } else {
                    cast_device(answer, from.ip())
                };
                if let Some(d) = device
                    && !known.contains(&d)
                {
                    known.push(d.clone());
                    found(d);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Of this computer, in the networks it is in.
fn addresses() -> Vec<Ipv4Addr> {
    let Ok(names) = NetworkInformation::GetHostNames() else { return Vec::new() };
    let own = names.into_iter().filter(|n| n.Type().is_ok_and(|t| t == HostNameType::Ipv4));
    own.filter_map(|n| n.CanonicalName().ok()?.to_string_lossy().parse::<Ipv4Addr>().ok())
        .filter(|ip| !ip.is_loopback() && !ip.is_link_local())
        .collect()
}

fn open(ip: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let s = UdpSocket::bind((ip, 0))?;
    s.set_nonblocking(true)?;
    // Otherwise questions to everybody all leave through the same network.
    // SAFETY: the socket is open.
    unsafe {
        let option = Some(&ip.octets()[..]);
        setsockopt(SOCKET(s.as_raw_socket() as usize), IPPROTO_IP.0, IP_MULTICAST_IF, option);
    }
    Ok(s)
}

/// Asks by DNS who offers a service.
fn question(service: &str) -> Vec<u8> {
    const POINTER: u16 = 12;
    let mut out = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in service.split('.') {
        out.push(part.len() as u8);
        out.extend(part.as_bytes());
    }
    out.push(0);
    out.extend(POINTER.to_be_bytes());
    // In the internet class, with an answer to us alone.
    out.extend(0x8001u16.to_be_bytes());
    out
}

/// Reads the answer to that question.
fn cast_device(p: &[u8], ip: IpAddr) -> Option<Device> {
    const TEXT: u16 = 16;
    const SERVICE: u16 = 33;
    let word = |at: usize| Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]));
    let mut at = 12;
    for _ in 0..word(4)? {
        at = name_at(p, at)?.1 + 4;
    }
    let (mut name, mut port, mut ours) = (None, None, false);
    for _ in 0..word(6)? + word(8)? + word(10)? {
        let (of, after) = name_at(p, at)?;
        let (kind, length) = (word(after)?, usize::from(word(after + 8)?));
        let data = after + 10;
        let of_cast = of.to_ascii_lowercase().ends_with(CAST_SERVICE);
        ours |= of_cast;
        match kind {
            SERVICE if of_cast => port = word(data + 4),
            TEXT if of_cast => {
                let mut rest = p.get(data..data + length)?;
                while let Some((n, more)) = rest.split_first() {
                    let (one, more) = more.split_at_checked(usize::from(*n))?;
                    if let Some(friendly) = one.strip_prefix(b"fn=") {
                        name = Some(String::from_utf8_lossy(friendly).into_owned());
                    }
                    rest = more;
                }
            }
            _ => {}
        }
        at = data + length;
    }
    let at = SocketAddr::new(ip, port.unwrap_or(8009));
    ours.then(|| Device { name: name.unwrap_or_else(|| ip.to_string()), at, way: Way::Cast })
}

/// A name in a DNS message, and where it ends.
fn name_at(p: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut name, mut end) = (String::new(), None);
    // Names can go on elsewhere in the message, but not for ever.
    for _ in 0..64 {
        let n = usize::from(*p.get(at)?);
        match n {
            0 => return Some((name, end.unwrap_or(at + 1))),
            0xc0.. => {
                end = end.or(Some(at + 2));
                at = (n & 0x3f) << 8 | usize::from(*p.get(at + 1)?);
            }
            _ => {
                if !name.is_empty() {
                    name.push('.');
                }
                name += &String::from_utf8_lossy(p.get(at + 1..at + 1 + n)?);
                at += 1 + n;
            }
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
struct Url {
    at: SocketAddr,
    path: String,
}

impl Url {
    fn parse(s: &str) -> Option<Self> {
        let rest = s.trim().strip_prefix("http://")?;
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let at = host.parse().ok().or_else(|| Some((host.parse::<IpAddr>().ok()?, 80).into()))?;
        Some(Self { at, path: if path.is_empty() { "/".into() } else { path.into() } })
    }

    /// Where something is that this page mentions, if it is on the same device.
    fn join(&self, s: &str) -> Option<Self> {
        if s.starts_with("http://") {
            return Self::parse(s).filter(|u| u.at.ip() == self.at.ip());
        }
        let folder = &self.path[..=self.path.rfind('/')?];
        let path = if s.starts_with('/') { s.to_owned() } else { format!("{folder}{s}") };
        Some(Self { path, ..*self })
    }
}

fn header(answer: &str, name: &str) -> Option<String> {
    let mut lines = answer.lines().filter_map(|l| l.split_once(':'));
    lines.find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned())
}

/// Reads what a DLNA device tells about itself.
fn renderer(url: &Url) -> Option<Device> {
    let request =
        format!("GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", url.path, url.at);
    let page = web::ask(url.at, &request).ok()?;
    let base = between(&page, "URLBase").and_then(|b| Url::parse(&b)).unwrap_or(url.clone());
    let service = page.split("<service>").find(|s| s.contains("service:AVTransport:"))?;
    let control = base.join(&between(service, "controlURL")?)?;
    let name = between(&page, "friendlyName").unwrap_or_else(|| url.at.ip().to_string());
    Some(Device { name, at: control.at, way: Way::Renderer(control.path) })
}

/// The text of the first element with this name.
fn between(xml: &str, tag: &str) -> Option<String> {
    let from = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let text = &xml[from..from + xml[from..].find("</")?];
    let plain = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")];
    Some(plain.iter().fold(text.trim().to_owned(), |t, (from, to)| t.replace(from, to)))
}

fn escaped(s: &str) -> String {
    let special = [("&", "&amp;"), ("<", "&lt;"), (">", "&gt;"), ("\"", "&quot;")];
    special.iter().fold(s.to_owned(), |t, (from, to)| t.replace(from, to))
}

// ---- Showing files ----

enum Order {
    /// With extra quarter turns.
    Show(PathBuf, u8),
    Play(bool),
    /// To this second.
    Seek(f64),
    Stop,
    /// A message of a Cast device: what it is about, and its text.
    Heard(String, String),
    /// The connection is gone.
    Lost,
}

/// The connection to a device; ends when it is dropped.
pub struct Caster {
    orders: Sender<Order>,
    /// Closed once everything is over.
    over: Receiver<()>,
}

impl Caster {
    /// `tell` is called on another thread.
    pub fn new(device: Device, tell: impl Fn(News) + Send + 'static) -> Self {
        let (orders, todo) = channel();
        let back = orders.clone();
        let (alive, over) = channel();
        std::thread::spawn(move || {
            let _alive: Sender<()> = alive;
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let _ = run(&device, &todo, back, &tell);
            tell(News::Ended);
        });
        Self { orders, over }
    }

    pub fn show(&self, path: PathBuf, turns: u8) {
        let _ = self.orders.send(Order::Show(path, turns));
    }

    pub fn play(&self, on: bool) {
        let _ = self.orders.send(Order::Play(on));
    }

    pub fn seek(&self, to: f64) {
        let _ = self.orders.send(Order::Seek(to));
    }

    /// Ends the connection, and gives it a moment to do so.
    pub fn finish(self) {
        let _ = self.orders.send(Order::Stop);
        let _ = self.over.recv_timeout(Duration::from_millis(700));
    }
}

impl Drop for Caster {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
    }
}

/// Something a device can be told to show.
struct Media {
    url: String,
    kind: &'static str,
    name: String,
}

type Outcome<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(
    device: &Device,
    todo: &Receiver<Order>,
    back: Sender<Order>,
    tell: &impl Fn(News),
) -> Outcome<()> {
    // The address of this computer that the device can reach.
    let own = UdpSocket::bind("0.0.0.0:0")?;
    own.connect(device.at)?;
    let server = Server::new(own.local_addr()?.ip())?;
    let wic = decode::factory()?;
    let mut screen = match &device.way {
        Way::Cast => Screen::Cast(Cast::connect(device.at, back)?),
        Way::Renderer(path) => Screen::Renderer(device.at, path.clone()),
    };
    // Whoever leafs quickly only sees the last picture.
    let mut next = None;
    loop {
        let order = match (&next, screen.is_ready()) {
            (Some(_), true) => todo.recv_timeout(Duration::ZERO),
            _ => todo.recv_timeout(Duration::from_secs(4)),
        };
        match order {
            Ok(Order::Show(path, turns)) => next = Some((path, turns)),
            Ok(Order::Play(on)) => screen.play(on)?,
            Ok(Order::Seek(to)) => screen.seek(to)?,
            Ok(Order::Heard(about, text)) => match screen.hear(&about, &text)? {
                Some(news @ News::Ended) => {
                    tell(news);
                    return Ok(());
                }
                Some(news) => tell(news),
                None => {}
            },
            Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => {
                screen.stop();
                return Ok(());
            }
            Ok(Order::Lost) => return Err(Error::from(ErrorKind::ConnectionAborted).into()),
            Err(RecvTimeoutError::Timeout) => match next.take_if(|_| screen.is_ready()) {
                Some((path, turns)) => match offer(&wic, &server, &path, turns) {
                    Ok(media) => {
                        if screen.show(&media)? {
                            tell(News::Shown);
                        } else {
                            tell(News::Refused);
                        }
                    }
                    Err(_) => tell(News::Refused),
                },
                None => screen.keep_alive()?,
            },
        }
    }
}

/// Puts a file where the device can fetch it. Every device knows JPEG, so all
/// pictures become one.
fn offer(wic: &IWICImagingFactory, server: &Server, path: &Path, turns: u8) -> Outcome<Media> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (kind, body) = if folder::is_video(path) {
        (video_kind(path), Body::File(path.to_owned()))
    } else {
        let mut d = decode::decode(wic, path, Some(SCREEN))?;
        let p = if d.frames.is_empty() { d.pixels } else { d.frames.swap_remove(0).pixels };
        let p = p.oriented(d.orientation.rotated(turns));
        ("image/jpeg", Body::Memory(Arc::new(export::jpeg(wic, p, d.profile, 92)?)))
    };
    Ok(Media { url: server.offer(Item { kind, body })?, kind, name })
}

fn video_kind(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" | "qt" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "wmv" | "asf" => "video/x-ms-wmv",
        "mpg" | "mpeg" | "m2v" => "video/mpeg",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "3gp" | "3g2" => "video/3gpp",
        _ => "video/mp4",
    }
}

enum Screen {
    Cast(Cast),
    Renderer(SocketAddr, String),
}

impl Screen {
    fn is_ready(&self) -> bool {
        match self {
            Self::Cast(c) => c.transport.is_some(),
            Self::Renderer(..) => true,
        }
    }

    /// Returns false if the device refuses at once.
    fn show(&mut self, m: &Media) -> Outcome<bool> {
        match self {
            Self::Cast(c) => c.show(m).map(|()| true),
            Self::Renderer(at, path) => {
                let class = if m.kind.starts_with("image") {
                    "object.item.imageItem.photo"
                } else {
                    "object.item.videoItem"
                };
                let about = format!(
                    "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
                     xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
                     xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
                     <item id=\"1\" parentID=\"0\" restricted=\"1\"><dc:title>{}</dc:title>\
                     <upnp:class>{class}</upnp:class>\
                     <res protocolInfo=\"http-get:*:{}:*\">{}</res></item></DIDL-Lite>",
                    escaped(&m.name),
                    m.kind,
                    m.url
                );
                let what = format!(
                    "<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
                    m.url,
                    escaped(&about)
                );
                // Some only take something new once they have stopped.
                let _ = command(*at, path, "Stop", "");
                Ok(command(*at, path, "SetAVTransportURI", &what).is_ok()
                    && command(*at, path, "Play", "<Speed>1</Speed>").is_ok())
            }
        }
    }

    fn play(&mut self, on: bool) -> Outcome<()> {
        match self {
            Self::Cast(c) => c.media(if on { "PLAY" } else { "PAUSE" }, ""),
            // Not every device can do that, and there is no harm in it.
            Self::Renderer(at, path) => {
                let _ = match on {
                    true => command(*at, path, "Play", "<Speed>1</Speed>"),
                    false => command(*at, path, "Pause", ""),
                };
                Ok(())
            }
        }
    }

    fn seek(&mut self, to: f64) -> Outcome<()> {
        match self {
            Self::Cast(c) => c.media("SEEK", &format!(",\"currentTime\":{to:.2}")),
            Self::Renderer(at, path) => {
                let s = to.max(0.0) as u64;
                let time = format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
                let what = format!("<Unit>REL_TIME</Unit><Target>{time}</Target>");
                let _ = command(*at, path, "Seek", &what);
                Ok(())
            }
        }
    }

    fn stop(&mut self) {
        match self {
            Self::Cast(c) => c.stop(),
            Self::Renderer(at, path) => _ = command(*at, path, "Stop", ""),
        }
    }

    fn hear(&mut self, about: &str, text: &str) -> Outcome<Option<News>> {
        match self {
            Self::Cast(c) => c.hear(about, text),
            Self::Renderer(..) => Ok(None),
        }
    }

    fn keep_alive(&mut self) -> Outcome<()> {
        match self {
            Self::Cast(c) => c.keep_alive(),
            Self::Renderer(..) => Ok(()),
        }
    }
}

/// Tells a DLNA device to do something.
fn command(at: SocketAddr, path: &str, name: &str, what: &str) -> std::io::Result<String> {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{name} xmlns:u=\"{AV_TRANSPORT}\"><InstanceID>0</InstanceID>{what}</u:{name}>\
         </s:Body></s:Envelope>"
    );
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {at}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\n\
         SOAPAction: \"{AV_TRANSPORT}#{name}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    web::ask(at, &request)
}

// ---- Google Cast ----

/// The application every device has for showing files.
const PLAYER: &str = "CC1AD845";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const DEVICE: &str = "receiver-0";
/// A device that has been silent for this long is gone.
const SILENCE: Duration = Duration::from_secs(20);
const LARGEST: u32 = 1 << 20;

struct Cast {
    socket: StreamSocket,
    out: DataWriter,
    /// Where the player listens, once it runs, and what it is known by.
    transport: Option<String>,
    session: Option<String>,
    /// What it plays now.
    playing: Option<u32>,
    heard: Instant,
    number: u32,
}

impl Cast {
    fn connect(at: SocketAddr, back: Sender<Order>) -> Outcome<Self> {
        let socket = StreamSocket::new()?;
        // Devices sign their certificates themselves.
        let ignored = socket.Control()?.IgnorableServerCertificateErrors()?;
        for error in [
            ChainValidationResult::Untrusted,
            ChainValidationResult::Expired,
            ChainValidationResult::IncompleteChain,
            ChainValidationResult::WrongUsage,
            ChainValidationResult::InvalidName,
            ChainValidationResult::RevocationInformationMissing,
            ChainValidationResult::RevocationFailure,
        ] {
            ignored.Append(error)?;
        }
        let host = HostName::CreateHostName(&HSTRING::from(at.ip().to_string()))?;
        let port = HSTRING::from(at.port().to_string());
        socket
            .ConnectWithProtectionLevelAsync(&host, &port, SocketProtectionLevel::Tls12)?
            .join()?;
        let input = DataReader::CreateDataReader(&socket.InputStream()?)?;
        std::thread::spawn(move || {
            // SAFETY: the thread keeps COM for its whole life.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            while let Ok((about, text)) = receive(&input) {
                if back.send(Order::Heard(about, text)).is_err() {
                    return;
                }
            }
            let _ = back.send(Order::Lost);
        });
        let out = DataWriter::CreateDataWriter(&socket.OutputStream()?)?;
        let mut cast = Self {
            socket,
            out,
            transport: None,
            session: None,
            playing: None,
            heard: Instant::now(),
            number: 0,
        };
        cast.send(DEVICE, CONNECTION, "{\"type\":\"CONNECT\"}")?;
        let launch = format!("{{\"type\":\"LAUNCH\",\"appId\":\"{PLAYER}\",\"requestId\":1}}");
        cast.send(DEVICE, RECEIVER, &launch)?;
        Ok(cast)
    }

    fn send(&mut self, to: &str, about: &str, text: &str) -> Outcome<()> {
        self.out.WriteBytes(&packed(to, about, text))?;
        self.out.StoreAsync()?.join()?;
        Ok(())
    }

    fn next_number(&mut self) -> u32 {
        self.number += 1;
        self.number + 1
    }

    fn show(&mut self, m: &Media) -> Outcome<()> {
        let Some(to) = self.transport.clone() else { return Ok(()) };
        self.playing = None;
        let stream = if m.kind.starts_with("image") { "NONE" } else { "BUFFERED" };
        let text = format!(
            "{{\"type\":\"LOAD\",\"requestId\":{},\"autoplay\":true,\"currentTime\":0,\
             \"media\":{{\"contentId\":\"{}\",\"contentType\":\"{}\",\"streamType\":\"{stream}\",\
             \"metadata\":{{\"metadataType\":0,\"title\":\"{}\"}}}}}}",
            self.next_number(),
            m.url,
            m.kind,
            quoted(&m.name)
        );
        self.send(&to, MEDIA, &text)
    }

    /// A command for what is being played.
    fn media(&mut self, kind: &str, more: &str) -> Outcome<()> {
        let (Some(to), Some(playing)) = (self.transport.clone(), self.playing) else {
            return Ok(());
        };
        let n = self.next_number();
        let text =
            format!("{{\"type\":\"{kind}\",\"requestId\":{n},\"mediaSessionId\":{playing}{more}}}");
        self.send(&to, MEDIA, &text)
    }

    fn stop(&mut self) {
        if let Some(session) = self.session.take() {
            let n = self.next_number();
            let text =
                format!("{{\"type\":\"STOP\",\"requestId\":{n},\"sessionId\":\"{session}\"}}");
            let _ = self.send(DEVICE, RECEIVER, &text);
        }
        let _ = self.send(DEVICE, CONNECTION, "{\"type\":\"CLOSE\"}");
    }

    fn keep_alive(&mut self) -> Outcome<()> {
        if self.heard.elapsed() > SILENCE {
            return Err(Error::from(ErrorKind::TimedOut).into());
        }
        self.send(DEVICE, HEARTBEAT, "{\"type\":\"PING\"}")
    }

    fn hear(&mut self, about: &str, text: &str) -> Outcome<Option<News>> {
        self.heard = Instant::now();
        let kind = field(text, "type").unwrap_or("");
        match (about, kind) {
            (HEARTBEAT, "PING") => self.send(DEVICE, HEARTBEAT, "{\"type\":\"PONG\"}")?,
            (RECEIVER, "LAUNCH_ERROR") => return Ok(Some(News::Ended)),
            (RECEIVER, "RECEIVER_STATUS") => {
                let ours = field(text, "appId") == Some(PLAYER);
                if self.transport.is_some() && !ours {
                    // Somebody has started something else.
                    self.session = None;
                    return Ok(Some(News::Ended));
                }
                if self.transport.is_none()
                    && ours
                    && let Some(to) = field(text, "transportId").map(str::to_owned)
                {
                    self.session = field(text, "sessionId").map(str::to_owned);
                    self.send(&to, CONNECTION, "{\"type\":\"CONNECT\"}")?;
                    self.transport = Some(to);
                }
            }
            (MEDIA, "MEDIA_STATUS") => self.playing = number(text, "mediaSessionId"),
            (MEDIA, "LOAD_FAILED" | "INVALID_REQUEST") => return Ok(Some(News::Refused)),
            _ => {}
        }
        Ok(None)
    }
}

impl Drop for Cast {
    fn drop(&mut self) {
        let _ = self.socket.Close();
    }
}

fn receive(input: &DataReader) -> windows::core::Result<(String, String)> {
    let get = |n: u32| -> windows::core::Result<Vec<u8>> {
        let mut data = vec![0u8; n as usize];
        if input.LoadAsync(n)?.join()? < n {
            return Err(Error::from(ErrorKind::UnexpectedEof).into());
        }
        input.ReadBytes(&mut data)?;
        Ok(data)
    };
    let head = get(4)?;
    let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if length > LARGEST {
        return Err(Error::from(ErrorKind::InvalidData).into());
    }
    Ok(unpacked(&get(length)?).unwrap_or_default())
}

/// A message in the form of a protocol buffer, after its length.
fn packed(to: &str, about: &str, text: &str) -> Vec<u8> {
    // The version, and further below that this is text, are both 0.
    let mut m = vec![1 << 3, 0];
    for (n, s) in [(2u8, "sender-0"), (3, to), (4, about)] {
        m.push(n << 3 | 2);
        varint(&mut m, s.len());
        m.extend(s.as_bytes());
    }
    m.extend([5 << 3, 0, 6 << 3 | 2]);
    varint(&mut m, text.len());
    m.extend(text.as_bytes());
    let mut out = (m.len() as u32).to_be_bytes().to_vec();
    out.extend(m);
    out
}

fn varint(out: &mut Vec<u8>, mut v: usize) {
    while v > 0x7f {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// What such a message is about, and its text.
fn unpacked(mut m: &[u8]) -> Option<(String, String)> {
    fn take(m: &mut &[u8]) -> Option<usize> {
        let mut v = 0;
        for i in 0..5 {
            let (first, rest) = m.split_first()?;
            *m = rest;
            v |= usize::from(first & 0x7f) << (7 * i);
            if first & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let (mut about, mut text) = (String::new(), String::new());
    while !m.is_empty() {
        let key = take(&mut m)?;
        let value = take(&mut m)?;
        if key & 7 == 2 {
            let (data, rest) = m.split_at_checked(value)?;
            m = rest;
            match key >> 3 {
                4 => about = String::from_utf8_lossy(data).into_owned(),
                6 => text = String::from_utf8_lossy(data).into_owned(),
                _ => {}
            }
        }
    }
    Some((about, text))
}

/// The first value with this name in a piece of JSON, as it is written.
fn value<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let after = json.split_once(&format!("\"{name}\""))?.1;
    Some(after.trim_start().strip_prefix(':')?.trim_start())
}

/// A text without anything special in it, like a name or a number.
fn field<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    value(json, name)?.strip_prefix('"')?.split('"').next()
}

fn number(json: &str, name: &str) -> Option<u32> {
    let v = value(json, name)?;
    v[..v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len())].parse().ok()
}

/// A text as JSON wants it between quotes.
fn quoted(s: &str) -> String {
    let one = |c: char| match c {
        '"' | '\\' => format!("\\{c}"),
        c if c.is_control() => " ".to_owned(),
        c => c.to_string(),
    };
    s.chars().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[test]
    fn messages_and_back() {
        let long = "x".repeat(300);
        let m = packed("receiver-0", RECEIVER, &long);
        assert_eq!(u32::from_be_bytes([m[0], m[1], m[2], m[3]]) as usize, m.len() - 4);
        assert_eq!(unpacked(&m[4..]), Some((RECEIVER.to_owned(), long)));
        assert_eq!(unpacked(&m[4..20]), None);
    }

    #[test]
    fn json() {
        let s = r#"{"type":"RECEIVER_STATUS", "status":{"applications":[{"appId" : "CC1AD845",
            "transportId":"web-5"}], "mediaSessionId": 12, "a":1}}"#;
        assert_eq!(field(s, "type"), Some("RECEIVER_STATUS"));
        assert_eq!(field(s, "appId"), Some(PLAYER));
        assert_eq!(field(s, "transportId"), Some("web-5"));
        assert_eq!(number(s, "mediaSessionId"), Some(12));
        assert_eq!(field(s, "nothing"), None);
        assert_eq!(quoted("a\"b\\c\n"), "a\\\"b\\\\c ");
    }

    #[test]
    fn a_device_answers_by_dns() {
        // The question itself, and an answer that refers to the name in it.
        let mut p = question(CAST_SERVICE);
        (p[5], p[7], p[11]) = (1, 1, 2);
        let add = |p: &mut Vec<u8>, name: &[u8], kind: u16, data: &[u8]| {
            p.extend(name);
            p.extend(kind.to_be_bytes());
            p.extend([0, 1, 0, 0, 0, 9]);
            p.extend((data.len() as u16).to_be_bytes());
            p.extend(data);
        };
        let whole = b"\x02TV\xc0\x0c";
        add(&mut p, &[0xc0, 12], 12, whole);
        let text = "\u{11}fn=Телевизор".as_bytes().to_vec();
        let mut text = text;
        text[0] = text.len() as u8 - 1;
        text.extend(b"\x04md=x");
        add(&mut p, whole, 16, &text);
        add(&mut p, whole, 33, &[0, 0, 0, 0, 0x1f, 0x49, 0]);
        let ip: IpAddr = [10, 0, 0, 7].into();
        let expected =
            Device { name: "Телевизор".into(), at: (ip, 8009).into(), way: Way::Cast };
        assert_eq!(cast_device(&p, ip), Some(expected));
        // Cut off anywhere, it must not do any harm.
        (0..p.len()).for_each(|n| _ = cast_device(&p[..n], ip));
        // A name that refers to itself.
        assert_eq!(name_at(&[0xc0, 0], 0), None);
    }

    #[test]
    fn addresses_on_a_device() {
        let u = Url::parse("http://10.0.0.7:49152/desc/device.xml").unwrap();
        assert_eq!(u.join("/control").unwrap().path, "/control");
        assert_eq!(u.join("control").unwrap().path, "/desc/control");
        assert!(u.join("http://10.0.0.8/control").is_none(), "another device");
        assert_eq!(Url::parse("http://10.0.0.7").unwrap().at.port(), 80);
        assert!(Url::parse("file:///C:/").is_none());
    }

    /// A TV that writes down what it is told, and fetches what it is to show.
    type Told = Arc<Mutex<Vec<(String, usize)>>>;
    fn television() -> (Url, Told) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let told = Arc::new(Mutex::new(Vec::new()));
        let notes = told.clone();
        std::thread::spawn(move || {
            for client in listener.incoming() {
                let client = client.unwrap();
                let mut input = BufReader::new(client.try_clone().unwrap());
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    input.read_line(&mut line).unwrap();
                    if let Some(n) = line.strip_prefix("Content-Length: ") {
                        length = n.trim().parse().unwrap();
                    }
                    head += &line;
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; length];
                input.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let answer = if head.starts_with("GET /tv.xml") {
                    "<root><friendlyName>TV &amp; more</friendlyName><service><serviceType>x\
                     </serviceType></service><service><serviceType>\
                     urn:schemas-upnp-org:service:AVTransport:1</serviceType>\
                     <controlURL>av</controlURL></service></root>"
                } else {
                    let name = head.split('#').nth(1).unwrap().split('"').next().unwrap();
                    let size = between(&body, "CurrentURI").map_or(0, |url| {
                        let url = Url::parse(&url).unwrap();
                        let get = format!("GET {} HTTP/1.1\r\n\r\n", url.path);
                        let mut s = std::net::TcpStream::connect(url.at).unwrap();
                        s.write_all(get.as_bytes()).unwrap();
                        let mut all = Vec::new();
                        s.read_to_end(&mut all).unwrap();
                        let start = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                        assert!(all[start..].starts_with(&[0xff, 0xd8]), "a JPEG");
                        all.len() - start
                    });
                    notes.lock().unwrap().push((name.to_owned(), size));
                    "<ok/>"
                };
                // In pieces, as some do.
                let (a, b) = answer.split_at(3);
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                     {:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
                    a.len(),
                    b.len()
                );
                (&client).write_all(answer.as_bytes()).unwrap();
            }
        });
        (Url { at, path: "/tv.xml".into() }, told)
    }

    #[test]
    fn a_picture_gets_to_a_television() {
        let (url, told) = television();
        let device = renderer(&url).unwrap();
        assert_eq!(
            (device.name.as_str(), &device.way),
            ("TV & more", &Way::Renderer("/av".into()))
        );

        let (tell, news) = channel();
        let caster = Caster::new(device, move |n| _ = tell.send(n));
        let picture = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons/home.png");
        caster.show(picture, 0);
        let wait = Duration::from_secs(20);
        assert!(matches!(news.recv_timeout(wait), Ok(News::Shown)));
        caster.show("C:\\nothing\\here.jpg".into(), 0);
        assert!(matches!(news.recv_timeout(wait), Ok(News::Refused)));
        caster.play(false);
        drop(caster);
        assert!(matches!(news.recv_timeout(wait), Ok(News::Ended)));
        let told = told.lock().unwrap();
        let names: Vec<_> = told.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(names, ["Stop", "SetAVTransportURI", "Play", "Pause", "Stop"]);
        assert!(told[1].1 > 500);
    }
}
