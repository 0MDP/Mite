//! A small web server for one or two clients at a time: the user's own browser,
//! which takes a picture to a search engine, or a TV that shows a file.
//!
//! It runs only while it is needed, and gives out nothing but what was put
//! there, under an address that cannot be guessed.

use std::io::{BufRead, BufReader, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::GUID;

/// A client that says nothing for this long is gone.
const PATIENCE: Duration = Duration::from_secs(30);
/// Longest request line or header.
const LONGEST: u64 = 16 << 10;

#[derive(Clone)]
pub enum Body {
    Memory(Arc<Vec<u8>>),
    File(PathBuf),
}

#[derive(Clone)]
pub struct Item {
    pub kind: &'static str,
    pub body: Body,
}

type Items = Arc<Mutex<Vec<(String, Item)>>>;

/// Stops when it is dropped.
pub struct Server {
    at: SocketAddr,
    items: Items,
    stop: Arc<AtomicBool>,
}

/// "/3f2a…", which nobody else knows.
fn secret() -> Result<String> {
    let id = GUID::new()?;
    Ok(format!("/{:032x}", id.to_u128()))
}

impl Server {
    /// `ip` is the address of this computer that clients will use.
    pub fn new(ip: IpAddr) -> Result<Self> {
        let listener = TcpListener::bind((ip, 0))?;
        let server = Self {
            at: listener.local_addr()?,
            items: Items::default(),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let (items, stop) = (server.items.clone(), server.stop.clone());
        std::thread::spawn(move || {
            for client in listener.incoming() {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let (Ok(client), items) = (client, items.clone()) else { continue };
                std::thread::spawn(move || answer(client, &items));
            }
        });
        Ok(server)
    }

    /// Gives this out from now on, and no longer what was there before the last
    /// time: a client may still be reading that. Returns its address.
    pub fn offer(&self, item: Item) -> Result<String> {
        let name = secret()?;
        let mut items = self.items.lock().unwrap();
        items.push((name.clone(), item));
        let old = items.len().saturating_sub(2);
        items.drain(..old);
        Ok(format!("http://{}{name}", self.at))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wakes the thread that waits for clients.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(500));
    }
}

/// Shows a page to the browser of this computer, once. Returns its address,
/// which is good for a minute.
pub fn show_once(page: String) -> Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let name = secret()?;
    let url = format!("http://{}{name}", listener.local_addr()?);
    let item =
        Item { kind: "text/html; charset=utf-8", body: Body::Memory(page.into_bytes().into()) };
    let items: Items = Arc::new(Mutex::new(vec![(name, item)]));
    std::thread::spawn(move || {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(60) {
            match listener.accept() {
                Ok((client, _)) => {
                    let _ = client.set_nonblocking(false);
                    if answer(client, &items).is_ok_and(|given| given) {
                        return;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(_) => return,
            }
        }
    });
    Ok(url)
}

/// Answers one request; returns whether there was something to give.
fn answer(client: TcpStream, items: &Items) -> Result<bool> {
    client.set_read_timeout(Some(PATIENCE))?;
    client.set_write_timeout(Some(PATIENCE))?;
    let mut input = BufReader::new(client.try_clone()?);
    let mut line = || -> Result<String> {
        let mut line = String::new();
        (&mut input).take(LONGEST).read_line(&mut line)?;
        Ok(line.trim_end().to_owned())
    };
    let first = line()?;
    let mut wanted = None;
    for _ in 0..100 {
        let header = line()?;
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            wanted = Some(value.trim().to_owned());
        }
    }
    let mut words = first.split(' ');
    let (method, name) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let mut out = client;
    let found = items.lock().unwrap().iter().find(|(n, _)| n == name).map(|(_, i)| i.clone());
    let Some(item) = found.filter(|_| matches!(method, "GET" | "HEAD")) else {
        out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(false);
    };

    let (mut data, length): (Box<dyn Source>, u64) = match &item.body {
        Body::Memory(data) => {
            (Box::new(std::io::Cursor::new(data.as_ref().clone())), data.len() as u64)
        }
        Body::File(path) => {
            let file = std::fs::File::open(path)?;
            let length = file.metadata()?.len();
            (Box::new(file), length)
        }
    };
    let part = wanted.as_deref().and_then(|w| range(w, length));
    let (from, to) = part.unwrap_or((0, length));
    let mut head = String::from(if part.is_some() {
        "HTTP/1.1 206 Partial Content\r\n"
    } else {
        "HTTP/1.1 200 OK\r\n"
    });
    head += &format!("Content-Type: {}\r\nContent-Length: {}\r\n", item.kind, to - from);
    if part.is_some() {
        head += &format!("Content-Range: bytes {from}-{}/{length}\r\n", to - 1);
    }
    // The last two are what some TVs insist on.
    head += "Accept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n\
             transferMode.dlna.org: Streaming\r\ncontentFeatures.dlna.org: DLNA.ORG_OP=01\r\n\r\n";
    out.write_all(head.as_bytes())?;
    if method == "GET" {
        data.seek(SeekFrom::Start(from))?;
        std::io::copy(&mut data.take(to - from), &mut out)?;
    }
    Ok(true)
}

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

/// "bytes=100-199" as the first byte and the one after the last.
fn range(s: &str, length: u64) -> Option<(u64, u64)> {
    let (from, to) = s.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(from), Ok(to)) => (from, to.saturating_add(1).min(length)),
        (Ok(from), Err(_)) if to.is_empty() => (from, length),
        // The last so many bytes.
        (Err(_), Ok(n)) if from.is_empty() => (length.saturating_sub(n), length),
        _ => return None,
    };
    (from < to).then_some((from, to))
}

/// Sends a request to a device in the local network and returns the answer
/// without its headers, if it says that all is well.
pub fn ask(to: SocketAddr, request: &str) -> Result<String> {
    const TIME: Duration = Duration::from_secs(5);
    let mut s = TcpStream::connect_timeout(&to, TIME)?;
    s.set_read_timeout(Some(TIME))?;
    s.set_write_timeout(Some(TIME))?;
    s.write_all(request.as_bytes())?;
    // Some keep the connection open in spite of what they were asked.
    let mut input = BufReader::new(s.take(1 << 20));
    let mut text = |line: &mut String| -> Result<()> {
        line.clear();
        input.read_line(line).map(|_| ())
    };
    let (mut line, mut length, mut chunked) = (String::new(), None, false);
    text(&mut line)?;
    let well = line.split(' ').nth(1).is_some_and(|code| code.starts_with('2'));
    loop {
        text(&mut line)?;
        let header = line.trim_end().to_ascii_lowercase();
        let Some((name, value)) = header.split_once(':') else { break };
        match name {
            "content-length" => length = value.trim().parse::<usize>().ok(),
            "transfer-encoding" => chunked = value.contains("chunked"),
            _ => {}
        }
    }
    let mut body = Vec::new();
    let read = |input: &mut BufReader<_>, n: usize, body: &mut Vec<u8>| {
        input.take(n as u64).read_to_end(body).map(|_| ())
    };
    if chunked {
        loop {
            line.clear();
            input.read_line(&mut line)?;
            let size = line.trim().split(';').next().unwrap_or("");
            match usize::from_str_radix(size, 16) {
                Ok(n) if n > 0 => read(&mut input, n, &mut body)?,
                _ => break,
            }
            line.clear();
            input.read_line(&mut line)?;
        }
    } else {
        read(&mut input, length.unwrap_or(1 << 20), &mut body)?;
    }
    if well {
        Ok(String::from_utf8_lossy(&body).into_owned())
    } else {
        Err(ErrorKind::Other.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(url: &str) -> (SocketAddr, &str) {
        let rest = url.strip_prefix("http://").unwrap();
        let at = rest.find('/').unwrap();
        (rest[..at].parse().unwrap(), &rest[at..])
    }

    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-99", 1000), Some((0, 100)));
        assert_eq!(range("bytes=990-", 1000), Some((990, 1000)));
        assert_eq!(range("bytes=-10", 1000), Some((990, 1000)));
        assert_eq!(range("bytes=0-5000", 1000), Some((0, 1000)));
        assert_eq!(range("bytes=1000-", 1000), None);
        assert_eq!(range("lines=1-2", 1000), None);
    }

    #[test]
    fn gives_out_only_what_was_offered() {
        let server = Server::new([127, 0, 0, 1].into()).unwrap();
        let item =
            |s: &str| Item { kind: "text/plain", body: Body::Memory(s.as_bytes().to_vec().into()) };
        let first = server.offer(item("first")).unwrap();
        let get = |url: &str, more: &str| {
            let (to, name) = address(url);
            ask(to, &format!("GET {name} HTTP/1.1\r\n{more}\r\n"))
        };
        assert_eq!(get(&first, "").unwrap(), "first");
        assert_eq!(get(&first, "Range: bytes=1-3\r\n").unwrap(), "irs");
        server.offer(item("second")).unwrap();
        let third = server.offer(item("third")).unwrap();
        assert!(get(&first, "").is_err(), "it is no longer offered");
        assert_eq!(get(&third, "").unwrap(), "third");
        let (to, _) = address(&third);
        assert!(ask(to, "GET / HTTP/1.1\r\n\r\n").is_err());
        drop(server);
        assert!(get(&third, "").is_err());
    }

    #[test]
    fn a_page_is_shown_once() {
        let url = show_once("<p>ä".to_owned()).unwrap();
        let (to, name) = address(&url);
        assert!(ask(to, "GET /favicon.ico HTTP/1.1\r\n\r\n").is_err());
        assert_eq!(ask(to, &format!("GET {name} HTTP/1.1\r\n\r\n")).unwrap(), "<p>ä");
        std::thread::sleep(Duration::from_millis(100));
        assert!(ask(to, &format!("GET {name} HTTP/1.1\r\n\r\n")).is_err());
    }
}
