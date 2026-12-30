<p align="center"><img src="assets/app.svg" width="104" alt=""></p>
<h1 align="center">Mite</h1>
<p align="center">A photo and video viewer for Windows 11 with a gallery and an editor,<br>written in Rust. 5 MB, no web view, no account.</p>

<p align="center">
<a href="https://github.com/0MDP/Mite/releases/latest"><img src="https://img.shields.io/github/v/release/0MDP/Mite?label=version" alt="Latest version"></a>
<a href="https://github.com/0MDP/Mite/releases"><img src="https://img.shields.io/github/downloads/0MDP/Mite/total" alt="Downloads"></a>
<a href="https://github.com/0MDP/Mite/stargazers"><img src="https://img.shields.io/github/stars/0MDP/Mite?style=flat" alt="Stars"></a>
<a href="https://rustyard.store/apps/mite/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard"></a>
</p>

![A photo in Mite with the filmstrip and the context menu](docs/viewer.webp)

Mite opens the pictures and videos on your computer, keeps them in a gallery and edits
them. It is drawn with Direct2D and DirectComposition, uses the Mica background of
Windows 11, and shows a photo about a fifth of a second after it is started. Text
recognition, search, people and the editor work on your computer: no picture is sent
anywhere unless you ask for it.

Mite is young. Expect rough edges, and please
[report them](https://github.com/0MDP/Mite/issues/new/choose).

## Download

| | Installer | Portable |
| --- | --- | --- |
| Windows 11, Intel and AMD (x64) | [Mite-setup-x64.exe](https://github.com/0MDP/Mite/releases/latest/download/Mite-setup-x64.exe) | [Mite-portable-x64.zip](https://github.com/0MDP/Mite/releases/latest/download/Mite-portable-x64.zip) |
| Windows 11 on ARM (arm64) | [Mite-setup-arm64.exe](https://github.com/0MDP/Mite/releases/latest/download/Mite-setup-arm64.exe) | [Mite-portable-arm64.zip](https://github.com/0MDP/Mite/releases/latest/download/Mite-portable-arm64.zip) |

All files are on the [page of the latest release](https://github.com/0MDP/Mite/releases/latest),
together with their SHA-256 checksums.

The installer needs no administrator rights. It copies Mite to
`%LOCALAPPDATA%\Programs\Mite`, adds it to the Start menu and to the programs that
Windows offers for pictures and videos, and it can be removed in the Windows settings
like any other program. The portable copy keeps its settings in its own folder; it can
be registered for pictures as well, from its settings.

Mite looks for a newer version about once a day and offers to replace itself. In the
settings, under *About*, you can have it do that on its own, or never.

The files are not signed yet, so Windows may say that it protected your PC. *More info*
and *Run anyway* start the installer. See the [code signing policy](#code-signing-policy).
The ARM64 version is built and checked by the
compiler, but nobody has tried it on a real device so far.

## Compared with Windows Photos

![From start to photo: Mite 0.20 s, Windows Photos 0.80 s. Memory with one photo open: 44 MB and 106 MB. Size on the disk: 5 MB without the optional AI models, and 881 MB.](docs/compared.webp)

The size of Mite is that without the AI models, which are optional and
[downloaded one by one](#models-and-privacy). Memory is the private working set.

This is Mite 0.1.0 and Windows Photos 2026.11090, measured on a Ryzen 7 5700X with a GeForce RTX 3060: a 12-megapixel JPEG, neither
program running before, the median of seven runs after one that does not count. Both are
measured in the same way, by watching the screen until the photo appears.
[tools/benchmark.ps1](tools/benchmark.ps1) repeats it on your computer.

## What it does

### Viewing

Mite shows JPEG, PNG, WebP, GIF, BMP, TIFF and ICO files, and everything else Windows has
a decoder for, such as HEIC, AVIF and RAW. Videos and GIFs play in the same window. A
filmstrip leads through the folder, and the information panel lists what the camera has
recorded, with a histogram that also follows a playing video. Different videos are
played about equally loud. Photos can be printed with a preview of the sheet, drawn on,
saved in another format or size, and shown on a TV with Google Cast or DLNA.

Text on a picture, or on a paused video, can be selected like text on a page, in Latin
and Cyrillic scripts, Chinese and Japanese, and at any angle. Formulas become LaTeX, and
QR codes show where they lead before you open them.

![Selecting the text on a street sign](docs/text.webp)

### Gallery

The gallery shows a folder, or all pictures there are, in rows that keep the shape of
every photo or in squares. It sorts, groups and filters them, and a timeline at the side
leads to any month. Photos with a location are also on a map, similar shots are collected
so that the spare ones can be deleted, and photos of the same person come together once
you have allowed Mite to look for faces.

![The gallery with the timeline at the left](docs/gallery.webp)

![Zooming and scrolling the gallery, then opening a photo](docs/browse.webp)

The search finds pictures by what they show, by the text on them and by the people you
have named. You write what you are looking for in your own words, in many languages.

![Searching for a lighthouse, a cat and a city at night](docs/search.webp)

### Editing

The editor crops and straightens, adjusts light and colour, applies looks or takes
the colours of another photo, and draws. It hides faces and texts, blurs, replaces or removes the
background, and erases objects. Every step can be taken back, the edits of one photo can
be applied to many, and the original can be restored after saving.

![Erasing a lighthouse from a photo](docs/erase.webp)

*The time the eraser needs, some seconds depending on the processor, is cut out here.*

### Settings

At the first start a few pages with a live example ask for the language, the font and its
size, the theme, the background and the arrangement of the buttons. One click takes the
usual values instead. The interface is in English and Russian, can be used with the
keyboard alone, and works with screen readers such as Narrator.

## Models and privacy

The larger abilities use neural networks that are not part of Mite. It offers each of
them when you first need it, downloads it only if you agree, and deletes it again in the
settings. All of them run on your computer.

| Ability | Download |
| --- | ---: |
| Better text recognition (without it, that of Windows is used) | 45 MB |
| Formulas | 162 MB |
| Search by what pictures show | 384 MB |
| Telling people apart | 39 MB |
| Erasing objects | 208 MB |
| Cutting out the background | 115 MB |

About once a day Mite asks GitHub which version is the latest one. GitHub sees your
address and the version you have, as with any download, and nothing else; the settings
turn this off. Otherwise, Mite goes online only for the map and for the icons of sites
that QR codes lead to, and for visual search with Google, Yandex or Bing, which opens in
your browser. There is no telemetry. After a crash Mite offers to open a report on GitHub:
you see what is in it, and post it yourself or not.

## Code signing policy

Mite does not have a certificate yet. It is to come from the SignPath Foundation, and from
the first signed release on this applies: free code signing provided by
[SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

- Authors, reviewers and approvers: [0MDP](https://github.com/0MDP)
- Signed files are built from this repository by
  [GitHub Actions](.github/workflows/release.yml), and every release is approved by hand.
- Privacy: see [Models and privacy](#models-and-privacy).

## Building

You need Windows 11, [Rust](https://rustup.rs) 1.88 or newer and the Visual Studio Build
Tools with a Windows SDK.

```powershell
cargo build --release
.\target\release\mite.exe "C:\path\to\picture.jpg"
```

The build puts a second file next to the program, `mite.icons`, which belongs to it.
Without a path Mite opens the gallery, and with `--welcome` the pages of the first start.
[tools/package.ps1](tools/package.ps1) makes the installer and the portable archive. For
ARM, add `--target aarch64-pc-windows-msvc` and the ARM64 tools of Visual Studio.

Mite is made of the interfaces of Windows from the window to the decoders, so there is no
version for Linux or macOS, and none is planned (for now).

Help is welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).

HEIC, AVIF, RAW and some videos may need a free or paid extension from the Microsoft
Store, as in every program that uses the decoders of Windows.

## Keys

<details>
<summary>All keyboard shortcuts and gestures</summary>

| Key | |
| --- | --- |
| `←` `→` | previous, next |
| Wheel, `Ctrl`+wheel | zoom, leaf through (can be swapped in the settings) |
| `0`, `1` | fit, actual size |
| `R`, `Shift+R` | rotate |
| `F`, `F5` | full screen, slideshow |
| `G`, `Ctrl+F` | gallery, search |
| `Tab`, `Shift+Tab` | from one button to the next; `Enter` or `Space` presses it, `←` `→` move a slider |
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

</details>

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

The photos in the pictures above are from [Wikimedia Commons](https://commons.wikimedia.org)
and were released into the public domain (CC0) by their authors.
