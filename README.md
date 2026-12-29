<p align="center"><img src="assets/app.svg" width="112" alt=""></p>
<h1 align="center">Mite</h1>
<p align="center">A small, fast viewer for pictures, GIFs and videos on Windows 11, written in Rust.</p>

![A picture with the filmstrip](docs/viewer.png)

- **Native.** Direct2D, DirectComposition and Mica. No web view, no framework.
- **Viewer.** Zoom, filmstrip, slideshow, information about the picture.
- **Text and codes.** Select text right on the picture, in many languages and at
  any angle; formulas become LaTeX, and QR codes show where they lead.
- **Gallery.** All pictures by date or a single folder, in rows that keep the
  shape of every picture or in squares; sorting, grouping and filters. Search by what
  pictures show, by the text on them and by the people who are on them, and find
  similar ones, all offline.
- **Map.** Pictures where they were taken, on a map that is drawn in the colours of
  the theme.
- **Editor.** Crop, light, colour, looks and drawing; hide faces and texts, erase
  objects and change the background, all on your computer. Every step can be taken
  back, and so can a saved picture.
- **GIFs and videos** play in place, all about equally loud.
- **On a TV.** Google Cast and DLNA, straight from your computer.
- **Visual search** with Google, Yandex or Bing, in your browser.
- **Yours or as usual.** A welcome window with a live example for language, font,
  background and buttons, or one click for the defaults.
- English and Russian, and everything or only the texts as large as you like.

Mite is young. Expect rough edges.

## Building

You need Windows, [Rust](https://rustup.rs) 1.88 or newer and the Visual Studio
Build Tools with a Windows SDK.

```powershell
cargo build --release
.\target\release\mite.exe "C:\path\to\picture.jpg"
```

Without a path Mite opens the gallery, and with `--welcome` the welcome window.
The build puts a second file next to the program, `mite.icons`, which belongs to it.
Pictures are decoded by Windows, so HEIC,
AVIF, RAW and some videos may need an extension from the Microsoft Store.

## Keys

| Key | |
| --- | --- |
| `←` `→` | previous, next |
| Wheel, `Ctrl`+wheel | zoom, leaf through (can be swapped in the settings) |
| `0`, `1` | fit, actual size |
| `R`, `Shift+R` | rotate |
| `F`, `F5` | full screen, slideshow |
| `G`, `Ctrl+F` | gallery, search |
| Side buttons of the mouse | back to the gallery, forward to the picture |
| `Ctrl`+click, `Shift`+drag | pick several files in the gallery, everything in between |
| `Ctrl`+wheel on the filmstrip | larger or smaller thumbnails (or drag its handle) |
| `Ctrl+S` | save in another format or size |
| `Delete`, `Ctrl+Z` | move to the Recycle Bin (or delete permanently, see the settings), bring back |
| `Ctrl+L` | type or paste the path of a folder |
| `B` | draw on the picture; `Ctrl`+drag moves it meanwhile, `Esc` discards the drawing after asking |
| `Ctrl+Z`, `Ctrl+Y` | while drawing: take back a line, bring it back |
| `Ctrl+E` | edit; `←` `→` turn the scale, `Space` shows the original while held |
| `T`, `I`, `O` | filmstrip, information, text in the picture or video frame |
| `Ctrl+A`, `Ctrl+C` | with the text shown: select all of it, copy what is selected |
| `L` | repeat a video, all videos of the folder, or nothing |
| `H` | hide or show the floating bar |
| `Ctrl+,` | settings |

## Licence

[AGPL-3.0](LICENSE): you may use, change and share Mite, as long as whatever you
make of it comes with its source code under the same licence.

Icons by [Icons8](https://icons8.com). The pictures in [assets/icons](assets/icons)
are not covered by the AGPL: they belong to Icons8, are used under the
[Icons8 licence](https://icons8.com/license) and are here only as part of the
interface of Mite. To use them elsewhere, get them from Icons8 under its terms.
Mite asks everybody to accept that, and deletes the icons if somebody does not.

The map comes from [OpenFreeMap](https://openfreemap.org), © [OpenMapTiles](https://openmaptiles.org),
data from [OpenStreetMap](https://www.openstreetmap.org/copyright). It is downloaded
only when you agree to it.

Erasing and backgrounds use [LaMa](https://huggingface.co/Carve/LaMa-ONNX)
(Apache 2.0) and [BiRefNet lite](https://huggingface.co/onnx-community/BiRefNet_lite-ONNX)
(MIT). They are not part of Mite: it downloads them when you agree to it.
Faces are found by [YuNet](https://huggingface.co/opencv/face_detection_yunet)
(MIT), which is [part of Mite](assets/models).

The better text recognition is [PP-OCR](https://github.com/PaddlePaddle/PaddleOCR)
(Apache 2.0): version 5 finds the lines, version 6 reads them. For Cyrillic it is
[PP-OCRv6 by Metrika Labs](https://github.com/metrika-labs/PP-OCRv6_rec_cyrillic)
(Apache 2.0). Formulas are found by [Pix2Text MFD](https://huggingface.co/breezedeus/pix2text-mfd)
(built with Ultralytics YOLO, AGPL-3.0) and written down by
[Pix2Text MFR](https://huggingface.co/breezedeus/pix2text-mfr) (MIT). These are
downloaded when you agree to it, too; only their lists of letters are part of Mite.
Pictures are found by what they show with [SigLIP 2](https://huggingface.co/onnx-community/siglip2-base-patch32-256-ONNX)
(Apache 2.0), again only after you agree to download it, and people are told apart
with [SFace](https://huggingface.co/opencv/face_recognition_sface) (Apache 2.0), too.
QR codes are read by [rqrr](https://github.com/WanzenBug/rqrr) (MIT or Apache 2.0, and ISC).

Mite is an independent project, not affiliated with or endorsed
by Microsoft. Windows is a trademark of the Microsoft group of companies.
