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

/// Finds all codes that can be read.
pub fn find(p: &Pixels) -> Vec<Code> {
    let mut found: Vec<Code> = Vec::new();
    // Small ones need all pixels there are, but noise is less of a problem with
    // fewer of them.
    let longest = p.w.max(p.h);
    for side in [longest, 1000, 600] {
        if side < longest || found.is_empty() && side == longest {
            for light in [false, true] {
                if found.is_empty() {
                    found = find_at(p, side, light);
                }
            }
        }
    }
    found
}

fn find_at(p: &Pixels, side: u32, light: bool) -> Vec<Code> {
    let step = f64::from(p.w.max(p.h)) / f64::from(side);
    let (w, h) = ((f64::from(p.w) / step) as usize, (f64::from(p.h) / step) as usize);
    if w < 21 || h < 21 {
        return Vec::new();
    }
    // Averages of what each point stands for.
    let grey = |x: usize, y: usize| {
        let range = |v: usize, most: u32| {
            let from = ((v as f64 * step) as usize).min(most as usize - 1);
            from..(((v + 1) as f64 * step) as usize).clamp(from + 1, most as usize)
        };
        let (mut sum, mut count) = (0u32, 0u32);
        for y in range(y, p.h) {
            for x in range(x, p.w) {
                let c = &p.data[(y * p.w as usize + x) * 4..][..4];
                let v = (u32::from(c[0]) + 2 * u32::from(c[1]) + u32::from(c[2])) / 4;
                // What is transparent is seen as white.
                sum += v + 255 - u32::from(c[3]);
                count += 1;
            }
        }
        let v = (sum / count).min(255) as u8;
        if light { 255 - v } else { v }
    };
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(w, h, grey);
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
