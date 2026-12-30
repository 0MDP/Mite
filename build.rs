//! Embeds the icon, the manifest and the version information, and packs the
//! symbols of the interface as plain masks into a file of their own beside the
//! application, so that nothing has to be decoded when it starts, and whoever does
//! not agree to their licence can do without them.

use std::path::Path;
use std::time::SystemTime;

/// In the order of `gfx::Symbol`.
const SYMBOLS: [&str; 102] = [
    "edit",
    "rotate",
    "delete",
    "share",
    "previous",
    "next",
    "home",
    "more",
    "more-vertical",
    "zoom-in",
    "zoom-out",
    "sound",
    "sound-less",
    "sound-least",
    "muted",
    "open-with",
    "close",
    "fullscreen",
    "leave-fullscreen",
    "play",
    "scan-text",
    "info",
    "slideshow",
    "filmstrip",
    "print",
    "up",
    "subfolders-off",
    "subfolders-one",
    "subfolders-all",
    "filter",
    "search",
    "grid",
    "group",
    "sort",
    "open",
    "reveal",
    "copy",
    "link",
    "desktop",
    "folder",
    "folder-pictures",
    "folder-videos",
    "folder-downloads",
    "folder-documents",
    "folder-music",
    "folder-user",
    "folder-cloud",
    "drive",
    "usb",
    "done",
    "plus",
    "pause",
    "settings",
    "save-as",
    "resize",
    "wallpaper",
    "visual-search",
    "double-up",
    "cast",
    "bug",
    "taken",
    "modified",
    "camera",
    "dimensions",
    "google",
    "fit",
    "broken",
    "save",
    "draw",
    "brush",
    "marker",
    "eraser",
    "laser",
    "thickness",
    "palette",
    "repeat-all",
    "repeat-one",
    "crop",
    "light",
    "color",
    "looks",
    "behind",
    "hide",
    "undo",
    "redo",
    "flip",
    "aspect",
    "reset",
    "auto",
    "compare",
    "history",
    "face",
    "blocks",
    "blur",
    "black",
    "sparkles",
    "photos",
    "similar",
    "lowercase",
    "checked",
    "people",
    "map",
];

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/app.ico", "1");
    // Of the files that Mite opens, see `shell::set_file_icon`.
    r.set_icon_with_id("assets/file.ico", "2");
    r.set_manifest_file("assets/app.manifest");
    r.set("ProductName", "Mite");
    // This is the name in the Task Manager.
    r.set("FileDescription", "Mite");
    r.set("CompanyName", "0MDP");
    r.set("LegalCopyright", "© 2026 0MDP, AGPL-3.0");
    r.set("OriginalFilename", "mite.exe");
    r.set("InternalName", "mite");
    r.compile().expect("the resource compiler of the Windows SDK is needed to build");

    let out = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    // See `icons::Pack` for what is in this file.
    let (mut sizes, mut masks) = (Vec::new(), Vec::new());
    let mut newest = SystemTime::UNIX_EPOCH;
    for name in SYMBOLS {
        // Can be left out, see `assets/icons/README.md`.
        let picture = Path::new("assets/icons").join(format!("{name}.png"));
        let (w, h, alpha) = if picture.exists() { mask(&picture) } else { (0, 0, Vec::new()) };
        if let Ok(changed) = picture.metadata().and_then(|m| m.modified()) {
            newest = newest.max(changed);
        }
        sizes.extend([w, h].into_iter().flat_map(|v| (v as u16).to_le_bytes()));
        masks.extend(alpha);
    }
    sizes.extend(masks);
    let mut pack = b"MITE".to_vec();
    pack.extend(&sha256(&sizes)[..8]);
    pack.extend(sizes);
    let sum: String = sha256(&pack).iter().map(|b| format!("{b:02x}")).collect();
    let code = format!(
        "const STAMP: [u8; 8] = {:?};\nconst BYTES: usize = {};\nconst SHA256: &str = {sum:?};\n",
        &pack[4..12],
        pack.len()
    );
    std::fs::write(out.join("pack.rs"), code).unwrap();
    // For the tests, and where the application is going to be.
    // How deep below `build` the folder is depends on the version of Cargo.
    let build = out.ancestors().skip(1).find(|dir| dir.ends_with("build"));
    let place = build.and_then(Path::parent).expect("the folder of the application");
    let beside = place.join("mite.icons");
    for file in [out.join("mite.icons"), beside.clone()] {
        std::fs::write(&file, &pack).unwrap();
        // As old as its contents: something new would have this run again every time.
        let file = std::fs::File::options().write(true).open(&file).unwrap();
        file.set_modified(newest).unwrap();
    }
    println!("cargo:rerun-if-changed={}", beside.display());
    println!("cargo:rerun-if-changed=build.rs");
    // Windows looks for the libraries Mite needs only in its own folder, not in the one
    // with the program: next to a downloaded file there may be anything.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}

/// As in FIPS 180-4.
fn sha256(data: &[u8]) -> [u8; 32] {
    // The first bits of the fractional parts of roots of prime numbers.
    let primes = (2u32..).filter(|n| (2..*n).all(|d| n % d != 0)).take(64);
    let bits = |root: f64| (root.fract() * 4_294_967_296.0) as u32;
    let k: Vec<u32> = primes.clone().map(|p| bits(f64::from(p).cbrt())).collect();
    let mut h: Vec<u32> = primes.take(8).map(|p| bits(f64::from(p).sqrt())).collect();
    let mut all = data.to_vec();
    all.push(0x80);
    all.resize(all.len().next_multiple_of(64), 0);
    if data.len() % 64 > 55 {
        all.resize(all.len() + 64, 0);
    }
    let end = all.len() - 8;
    all[end..].copy_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in all.chunks(64) {
        let mut w: Vec<u32> =
            block.chunks(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])).collect();
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let a = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let b = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            w.push(w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b));
        }
        let mut v = h.clone();
        for i in 0..64 {
            let (a, e) = (v[0], v[4]);
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & v[5]) ^ (!e & v[6]);
            let one = v[7].wrapping_add(s1).wrapping_add(choice).wrapping_add(k[i]);
            let one = one.wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let two = s0.wrapping_add((a & v[1]) ^ (a & v[2]) ^ (v[1] & v[2]));
            v.rotate_right(1);
            v[4] = v[4].wrapping_add(one);
            v[0] = one.wrapping_add(two);
        }
        h.iter_mut().zip(v).for_each(|(h, v)| *h = h.wrapping_add(v));
    }
    let mut out = [0; 32];
    out.chunks_mut(4).zip(h).for_each(|(o, h)| o.copy_from_slice(&h.to_be_bytes()));
    out
}

/// How opaque each pixel of a picture is; its colour does not matter.
fn mask(file: &Path) -> (u32, u32, Vec<u8>) {
    let problem = |e: &dyn std::fmt::Display| -> ! { panic!("{}: {e}", file.display()) };
    let input = std::fs::File::open(file).unwrap_or_else(|e| problem(&e));
    let mut decoder = png::Decoder::new(std::io::BufReader::new(input));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap_or_else(|e| problem(&e));
    let mut data = vec![0; reader.output_buffer_size().expect("a picture of sensible size")];
    let info = reader.next_frame(&mut data).unwrap_or_else(|e| problem(&e));
    if !matches!(info.color_type, png::ColorType::Rgba | png::ColorType::GrayscaleAlpha) {
        problem(&"has no transparency");
    }
    let step = info.color_type.samples();
    let alpha = data[..info.buffer_size()].chunks(step).map(|p| p[step - 1]).collect();
    (info.width, info.height, alpha)
}
