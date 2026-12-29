//! Embeds the icon, the manifest and the version information, and turns the
//! symbols of the interface into plain masks, so that nothing has to be decoded
//! when the application starts.

use std::path::Path;

/// In the order of `gfx::Symbol`.
const SYMBOLS: [&str; 101] = [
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
];

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/app.ico", "1");
    // Of the files that Mite opens, see `shell::set_file_icon`.
    r.set_icon_with_id("assets/file.ico", "2");
    r.set_manifest_file("assets/app.manifest");
    r.set("ProductName", "Mite");
    r.set("FileDescription", "Mite");
    r.compile().expect("the resource compiler of the Windows SDK is needed to build");

    let out = std::env::var("OUT_DIR").unwrap();
    let mut code = format!("static MASKS: [Option<Mask>; {}] = [\n", SYMBOLS.len());
    for name in SYMBOLS {
        // Can be left out, see `assets/icons/README.md`.
        let picture = Path::new("assets/icons").join(format!("{name}.png"));
        if !picture.exists() {
            code += "    None,\n";
            continue;
        }
        let (w, h, alpha) = mask(&picture);
        let file = Path::new(&out).join(format!("{name}.mask"));
        std::fs::write(&file, alpha).unwrap();
        code +=
            &format!("    Some(({w}, {h}, include_bytes!({:?}))),\n", file.display().to_string());
    }
    std::fs::write(Path::new(&out).join("masks.rs"), code + "];\n").unwrap();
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
