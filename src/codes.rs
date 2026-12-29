//! QR codes in pictures, and where they lead.

use crate::decode::Pixels;

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub text: String,
    /// Its corners; both axes of the picture run from 0 to 1.
    pub corners: [(f32, f32); 4],
}

impl Code {
    /// The address, if it is one of a web page. Everything else could start
    /// programs, and is only text.
    pub fn link(&self) -> Option<&str> {
        let text = self.text.trim();
        // A quote could end the address where a browser is started with it.
        let clean = !text.contains(|c: char| c.is_control() || c.is_whitespace() || c == '"');
        (clean && host(text).is_some()).then_some(text)
    }

    /// The site it really leads to.
    pub fn host(&self) -> Option<&str> {
        self.link().and_then(host)
    }
}

fn host(address: &str) -> Option<&str> {
    let rest = ["https://", "http://"].iter().find_map(|s| {
        let start = address.get(..s.len())?;
        start.eq_ignore_ascii_case(s).then(|| &address[s.len()..])
    })?;
    let rest = rest.split(['/', '\\', '?', '#']).next()?;
    // "https://bank.com@bad.site" only looks as if it led to a bank.
    let host = rest.rsplit('@').next()?;
    (!host.is_empty()).then_some(host)
}

/// Where the icon of a site is. Only for those in the internet: a picture must
/// not make anybody's own network answer.
pub fn icon_address(host: &str) -> Option<String> {
    let known = host.contains('.')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && host
            .rsplit('.')
            .next()
            .is_some_and(|end| end.contains(|c: char| c.is_ascii_alphabetic()))
        && ![".local", ".lan", ".home", ".internal", ".localhost", ".arpa"]
            .iter()
            .any(|end| host.to_ascii_lowercase().ends_with(end));
    known.then(|| format!("https://{host}/favicon.ico"))
}

/// Longer side of a small picture that is worth enlarging: with less than three
/// pixels for each of its points, a code is hard to make out.
const SMALL: u32 = 700;

/// Finds all codes that can be read.
pub fn find(p: &Pixels) -> Vec<Code> {
    // Small ones need all pixels there are, but noise is less of a problem with
    // fewer of them.
    let longest = p.w.max(p.h);
    let mut sides = vec![longest];
    if longest <= SMALL {
        sides.extend([2 * longest, 3 * longest]);
    }
    sides.extend([1000, 600].into_iter().filter(|s| *s < longest));
    let grey = Grey::new(p);
    let sizes: Vec<Grey> = sides.into_iter().filter_map(|side| grey.resized(side)).collect();
    let read = |change: &dyn Fn(&Grey) -> Grey| {
        sizes.iter().map(|g| find_in(&change(g))).find(|found| !found.is_empty())
    };
    // The usual way first, then light codes on something dark.
    read(&Grey::clone)
        .or_else(|| read(&Grey::reversed))
        .or_else(|| read(&Grey::only_black))
        .unwrap_or_default()
}

/// How bright each pixel is.
#[derive(Clone)]
struct Grey {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Grey {
    fn new(p: &Pixels) -> Self {
        let one = |c: &[u8; 4]| {
            let v = (u32::from(c[0]) + 2 * u32::from(c[1]) + u32::from(c[2])) / 4;
            // What is transparent is seen as white.
            (v + 255 - u32::from(c[3])).min(255) as u8
        };
        let data = p.data.as_chunks::<4>().0.iter().map(one).collect();
        Self { w: p.w as usize, h: p.h as usize, data }
    }

    /// None if no code would fit in there.
    fn resized(&self, side: u32) -> Option<Self> {
        let step = self.w.max(self.h) as f64 / f64::from(side);
        let (w, h) = ((self.w as f64 / step) as usize, (self.h as f64 / step) as usize);
        let one = |i: usize| self.at(i % w, i / w, step);
        (w >= 21 && h >= 21).then(|| Self { w, h, data: (0..w * h).map(one).collect() })
    }

    fn reversed(&self) -> Self {
        Self { data: self.data.iter().map(|v| 255 - v).collect(), ..*self }
    }

    /// Everything that is not black becomes white. A code without its white frame on
    /// something dark, as on the screen of a phone, melts into it otherwise.
    fn only_black(&self) -> Self {
        const BLACK: u8 = 28;
        let one = |i: usize| {
            let v = self.data[i];
            // Where black meets white, the edge is in the middle between them.
            let edge = || {
                let (x, y) = (i % self.w, i / self.w);
                let (mut least, mut most) = (v, v);
                for y in y.saturating_sub(1)..(y + 2).min(self.h) {
                    for v in &self.data[y * self.w..][x.saturating_sub(1)..(x + 2).min(self.w)] {
                        (least, most) = (least.min(*v), most.max(*v));
                    }
                }
                least < BLACK && most > 170
            };
            if v < BLACK || v < 128 && edge() { 0 } else { 255 }
        };
        Self { data: (0..self.data.len()).map(one).collect(), ..*self }
    }

    /// In a picture with `step` of these pixels for each of its own: their average,
    /// or what is between them if there are not enough.
    fn at(&self, x: usize, y: usize, step: f64) -> u8 {
        if step < 1.0 {
            let part = |v: usize, most: usize| {
                let at = ((v as f64 + 0.5) * step - 0.5).clamp(0.0, (most - 1) as f64);
                let first = at as usize;
                (first, (first + 1).min(most - 1), at - first as f64)
            };
            let ((x0, x1, fx), (y0, y1, fy)) = (part(x, self.w), part(y, self.h));
            let one = |x: usize, y: usize| f64::from(self.data[y * self.w + x]);
            let row = |y: usize| one(x0, y) * (1.0 - fx) + one(x1, y) * fx;
            return (row(y0) * (1.0 - fy) + row(y1) * fy).round() as u8;
        }
        let range = |v: usize, most: usize| {
            let from = ((v as f64 * step) as usize).min(most - 1);
            from..(((v + 1) as f64 * step) as usize).clamp(from + 1, most)
        };
        let (mut sum, mut count) = (0u32, 0u32);
        for y in range(y, self.h) {
            for v in &self.data[y * self.w..][range(x, self.w)] {
                sum += u32::from(*v);
                count += 1;
            }
        }
        (sum / count) as u8
    }
}

fn find_in(p: &Grey) -> Vec<Code> {
    let (w, h) = (p.w, p.h);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| p.data[y * w + x]);
    let mut found: Vec<Code> = Vec::new();
    for grid in image.detect_grids() {
        let Ok((_, text)) = grid.decode() else { continue };
        let place = |p: rqrr::Point| (p.x as f32 / w as f32, p.y as f32 / h as f32);
        let code = Code { text, corners: grid.bounds.map(place) };
        if !code.text.is_empty() && !found.contains(&code) {
            found.push(code);
        }
    }
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Leads to https://github.com/0MDP.
    const CODE: &str = "\
#######.#..##.#...#######
#.....#..##..#..#.#.....#
#.###.#...#.###...#.###.#
#.###.#.....#####.#.###.#
#.###.#..#.#.##.#.#.###.#
#.....#...#.###...#.....#
#######.#.#.#.#.#.#######
........#.##.#.#.........
##.##.#..###...##.#.....#
#.###..###..#..#...#####.
##..###...##..##.#.#.#..#
######..#####..#..##.####
.#.#..##.#.###..#.##....#
#.......##....##.#..#..#.
##.#..##.##########.#####
#.###...##.#...##.##.##.#
##...###.##....######.##.
........##.##...#...#.##.
#######..#.#.#..#.#.#...#
#.....#...#.#####...#..#.
#.###.#.#.#.#########..##
#.###.#.##.....####....##
#.###.#...#.#.#..#..#####
#.....#.##.....#.#.##.###
#######.##..###.###..#..#";

    /// The code with this many pixels for each of its points, turned a little, in
    /// the middle of something grey.
    pub fn picture(size: f32, angle: f32) -> Pixels {
        let (w, h) = (900u32, 600u32);
        let rows: Vec<&[u8]> = CODE.lines().map(str::as_bytes).collect();
        let (sin, cos) = angle.sin_cos();
        let one = |i: u32| {
            let (x, y) = ((i % w) as f32 - 450.0, (i / w) as f32 - 300.0);
            let (u, v) = ((x * cos + y * sin) / size + 12.5, (y * cos - x * sin) / size + 12.5);
            let white = (-4.0..29.0).contains(&u) && (-4.0..29.0).contains(&v);
            let inside = (0.0..25.0).contains(&u) && (0.0..25.0).contains(&v);
            let v = match (white, inside) {
                (_, true) if rows[v as usize][u as usize] == b'#' => 25,
                (true, _) => 240,
                _ => 120 + (i % 7) as u8,
            };
            [v, v, v, 255]
        };
        Pixels { w, h, data: (0..w * h).flat_map(one).collect() }
    }

    #[test]
    fn codes_are_read() {
        for (size, angle) in [(8.0, 0.0), (4.0, 0.3), (10.0, 2.0)] {
            let found = find(&picture(size, angle));
            assert_eq!(found.len(), 1, "{size} {angle}");
            assert_eq!(found[0].host(), Some("github.com"));
            let (x, y) = found[0].corners.iter().fold((0.0, 0.0), |a, c| (a.0 + c.0, a.1 + c.1));
            assert!((x / 4.0 - 0.5).abs() < 0.02 && (y / 4.0 - 0.5).abs() < 0.02);
        }
        let mut light = picture(8.0, 0.1);
        light
            .data
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|c| (0..3).for_each(|n| c[n] = 255 - c[n]));
        assert_eq!(find(&light).len(), 1, "a light code on something dark");
    }

    /// Only the code: two pixels and a half for each of its points, or without a
    /// white frame on something nearly black.
    #[test]
    fn small_and_bare_codes_are_read() {
        let rows: Vec<&[u8]> = CODE.lines().map(str::as_bytes).collect();
        let make = |size: f32, side: u32, around: u8, white: i32| {
            let begin = (side as f32 - 25.0 * size) / 2.0;
            let one = |i: u32| {
                // Blurred, as if it had been made smaller.
                let sum: u32 = (0..16)
                    .map(|n| {
                        let x = (i % side) as f32 + (n % 4) as f32 / 4.0;
                        let y = (i / side) as f32 + (n / 4) as f32 / 4.0;
                        let (u, v) = ((x - begin) / size, (y - begin) / size);
                        let (u, v) = (u.floor() as i32, v.floor() as i32);
                        let inside = (0..25).contains(&u) && (0..25).contains(&v);
                        let frame =
                            (-white..25 + white).contains(&u) && (-white..25 + white).contains(&v);
                        match inside {
                            true if rows[v as usize][u as usize] == b'#' => 0,
                            false if !frame => u32::from(around),
                            _ => 255,
                        }
                    })
                    .sum();
                let v = (sum / 16) as u8;
                [v, v, v, 255]
            };
            let data = (0..side * side).flat_map(one).collect();
            Pixels { w: side, h: side, data }
        };
        for (size, side, around, white) in
            [(2.5, 110, 30, 2), (6.0, 300, 58, 0), (4.0, 1200, 58, 0)]
        {
            let found = find(&make(size, side, around, white));
            assert_eq!(found.len(), 1, "{size} in {side}");
            let c = found[0].corners[0].0 * side as f32;
            assert!((c - (side as f32 - 25.0 * size) / 2.0).abs() < size, "{c}");
        }
    }

    /// All pictures in the folder `MITE_CODES`.
    #[test]
    #[ignore]
    fn real_codes() {
        // SAFETY: first COM call of this thread.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let wic = crate::decode::factory().unwrap();
        for f in std::fs::read_dir(std::env::var_os("MITE_CODES").unwrap()).unwrap() {
            let path = f.unwrap().path();
            let Ok(p) = crate::decode::without_lock(&wic, &path, 2000) else { continue };
            let begun = std::time::Instant::now();
            let found = find(&p);
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            println!("{name}: {} x {}, {} codes, {:?}", p.w, p.h, found.len(), begun.elapsed());
        }
    }

    #[test]
    fn links_say_where_they_lead() {
        let code = |text: &str| Code { text: text.to_owned(), corners: Default::default() };
        assert_eq!(code("HTTPS://a.b/c?d").host(), Some("a.b"));
        assert_eq!(code("https://bank.com@bad.site/x").host(), Some("bad.site"));
        for text in [
            "file:///c:/x.exe",
            "javascript:alert(1)",
            "calc.exe",
            "https://",
            "https://a b",
            "ftp://a.b",
            "https://a.b/\" --x",
        ] {
            assert_eq!(code(text).link(), None, "{text}");
        }
        assert_eq!(icon_address("a-b.org").unwrap(), "https://a-b.org/favicon.ico");
        for host in ["localhost", "192.168.0.1", "tv.local", "a.b:8080", "[::1]", "а.рф"] {
            assert_eq!(icon_address(host), None, "{host}");
        }
    }

    /// Nothing one can show it may stop the program: `cargo test -- --ignored
    /// damaged_codes`.
    #[test]
    #[ignore]
    fn damaged_codes_are_harmless() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut random = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let begun = std::time::Instant::now();
        let mut rounds = 0;
        while begun.elapsed().as_secs() < 50 {
            let mut p = picture(3.0 + random(90) as f32 / 10.0, random(628) as f32 / 100.0);
            for _ in 0..random(60) {
                let (x, y) = (random(900) as usize, random(600) as usize);
                let (w, h) = (1 + random(90) as usize, 1 + random(90) as usize);
                let v = random(256) as u8;
                for y in y..(y + h).min(600) {
                    for x in x..(x + w).min(900) {
                        p.data[(y * 900 + x) * 4..][..3].fill(v);
                    }
                }
            }
            for _ in 0..random(40_000) {
                let i = random(900 * 600) as usize * 4;
                p.data[i..i + 3].fill(random(256) as u8);
            }
            find(&p);
            rounds += 1;
        }
        println!("{rounds} pictures");
    }
}
