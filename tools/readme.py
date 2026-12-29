"""Makes the pictures of the README from what `src/scenes/showcase.rs` has filmed.

    python tools/readme.py <film folder> [names]

Needs Pillow. Stills get a background and a shadow, clips only round corners.
`compared` is drawn here, with what `tools/benchmark.ps1` has measured.
"""

import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

DOCS = Path(__file__).parent.parent / "docs"
# Of these, only the last frame.
STILLS = ["viewer", "gallery"]
CLIPS = ["text", "search", "erase", "browse"]
CHART = "compared"
# What was measured, and how much of it Mite and Windows Photos need.
MEASURED = [
    ("Start to photo", "until it is on the screen", 0.20, 0.80, "{:.2f} s"),
    ("Memory", "with one photo open", 44, 106, "{:.0f} MB"),
    ("Size on the disk", "Mite without the optional AI models", 5, 881, "{:.0f} MB"),
]
RATE = 25
RADIUS = 10


def frame(file):
    """The window with its transparency; the colours are multiplied with it."""
    data = file.read_bytes()
    w = int.from_bytes(data[18:22], "little")
    h = -int.from_bytes(data[22:26], "little", signed=True)
    b, g, r, a = Image.frombytes("RGBA", (w, h), data[54:]).split()
    return Image.merge("RGB", (r, g, b)), a


def glow(size, lights, base):
    """Soft lights on a dark ground."""
    small = Image.new("RGB", (size[0] // 8, size[1] // 8), base)
    draw = ImageDraw.Draw(small)
    w, h = small.size
    for x, y, r, colour in lights:
        x, y, r = x * w, y * h, r * w
        draw.ellipse((x - r, y - r, x + r, y + r), fill=colour)
    small = small.filter(ImageFilter.GaussianBlur(w / 9))
    return small.resize(size, Image.BICUBIC)


def backdrop(size):
    lights = [
        (0.10, 0.15, 0.20, (38, 92, 120)),
        (0.90, 0.10, 0.18, (92, 62, 120)),
        (0.80, 0.95, 0.24, (150, 82, 52)),
        (0.20, 0.95, 0.16, (30, 70, 96)),
    ]
    return glow(size, lights, (17, 20, 30))


def mica(size):
    """About what Windows shows behind a dark window with Mica."""
    lights = [(0.1, 0.1, 0.3, (26, 35, 41)), (0.9, 0.9, 0.3, (42, 34, 31))]
    return glow(size, lights, (32, 32, 34))


def corners(size):
    big = Image.new("L", (size[0] * 4, size[1] * 4), 0)
    box = (0, 0, big.width - 1, big.height - 1)
    ImageDraw.Draw(big).rounded_rectangle(box, RADIUS * 4, fill=255)
    return big.resize(size, Image.LANCZOS)


def window(file, ground):
    colours, alpha = frame(file)
    rest = Image.composite(Image.new("RGB", colours.size), ground, alpha)
    whole = ImageChops.add(colours, rest)
    # The line Windows draws around a window.
    line = Image.new("L", whole.size, 0)
    box = (0, 0, whole.width - 1, whole.height - 1)
    ImageDraw.Draw(line).rounded_rectangle(box, RADIUS, outline=46)
    whole.paste((255, 255, 255), mask=line)
    return whole


def pointer(scale):
    """The usual arrow, four times as large as needed, then made smaller."""
    points = [(0, 0), (0, 17), (4, 13.2), (6.7, 19.4), (9.3, 18.3), (6.6, 12.3), (12.2, 12.3)]
    k = 4 * scale
    image = Image.new("RGBA", (int(16 * k), int(23 * k)), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    shape = [((x + 1) * k, (y + 1) * k) for x, y in points]
    draw.polygon(shape, fill=(255, 255, 255, 255))
    draw.line(shape + shape[:2], fill=(20, 20, 20, 255), width=int(1.2 * k), joint="curve")
    return image.resize((image.width // 4, image.height // 4), Image.LANCZOS)


def still(film, name):
    file = max((film / name).glob("*.bmp"))
    w, h = frame(file)[1].size
    shot = window(file, mica((w, h)))
    size = (w + 200, h + 170)
    whole = backdrop(size)
    at = (100, 74)
    shadow = Image.new("L", size, 0)
    box = (at[0], at[1] + 22, at[0] + w, at[1] + h + 22)
    ImageDraw.Draw(shadow).rounded_rectangle(box, RADIUS, fill=170)
    whole.paste((0, 0, 0), mask=shadow.filter(ImageFilter.GaussianBlur(30)))
    whole.paste(shot, at, corners((w, h)))
    whole.save(DOCS / f"{name}.webp", quality=88, method=6)


def clip(film, name, width=960):
    lines = (film / name / "frames.txt").read_text().splitlines()
    ground = round_ = None
    arrow = pointer(1.25)
    images, times = [], []
    for n, line in enumerate(lines):
        x, y, _ = map(float, line.split())
        file = film / name / f"{n:04}.bmp"
        if ground is None:
            size = frame(file)[1].size
            ground, round_ = mica(size), corners(size)
        whole = window(file, ground)
        whole.paste(arrow, (int(x), int(y)), arrow)
        whole.putalpha(round_)
        k = width / whole.width
        whole = whole.resize((width, round(whole.height * k)), Image.LANCZOS)
        if images and ImageChops.difference(images[-1].convert("RGB"), whole.convert("RGB")).getbbox() is None:
            times[-1] += 1000 // RATE
        else:
            images.append(whole)
            times.append(1000 // RATE)
    images[0].save(
        DOCS / f"{name}.webp", save_all=True, append_images=images[1:], duration=times, loop=0,
        quality=72, method=4, minimize_size=False, kmax=60,
    )


def compared():
    """Two bars for each measurement, which has a scale of its own."""
    k = 4  # Drawn larger, then made smaller.
    w, h = 1760, 660
    whole = backdrop((w * k // 2, h * k // 2)).resize((w * k, h * k), Image.BICUBIC)
    shade = Image.new("L", whole.size, 0)
    card = [v * k for v in (40, 40, w - 40, h - 40)]
    ImageDraw.Draw(shade).rounded_rectangle(card, 28 * k, fill=196)
    whole.paste((24, 25, 30), mask=shade)
    draw = ImageDraw.Draw(whole)

    def text(x, y, what, size, colour, bold=False, anchor="ls"):
        font = ImageFont.truetype("seguisb.ttf" if bold else "segoeui.ttf", size * k)
        draw.text((x * k, y * k), what, colour, font, anchor)
        return draw.textlength(what, font) / k

    white, dim = (244, 244, 247), (178, 180, 190)
    ours, theirs = (255, 112, 146), (112, 116, 130)
    left, bars, room = 92, 640, 860
    x = bars
    for name, colour in [("Mite", ours), ("Windows Photos", theirs)]:
        draw.rounded_rectangle([v * k for v in (x, 84, x + 22, 106)], 6 * k, fill=colour)
        x += 34 + text(x + 34, 104, name, 27, white) + 44
    for n, (what, note, a, b, form) in enumerate(MEASURED):
        y = 158 + n * 150
        text(left, y + 42, what, 35, white, bold=True)
        text(left, y + 80, note, 25, dim)
        for i, (value, colour) in enumerate([(a, ours), (b, theirs)]):
            top = y + 6 + i * 46
            long = max(room * value / max(a, b), 6)
            # Round only at the end that tells how much it is.
            box = [v * k for v in (bars, top, bars + long, top + 36)]
            draw.rounded_rectangle(box, 6 * k if long > 12 else 2 * k, fill=colour, corners=(False, True, True, False))
            text(bars + long + 16, top + 29, form.format(value), 29, white, bold=i == 0)
    draw.line([v * k for v in (bars - 1, 158, bars - 1, 158 + 300 + 94)], (92, 95, 108), 2 * k)
    whole.resize((w, h), Image.LANCZOS).save(DOCS / f"{CHART}.webp", quality=92, method=6)


def main():
    film = Path(sys.argv[1])
    for name in sys.argv[2:] or [*STILLS, *CLIPS, CHART]:
        if name == CHART:
            compared()
        elif name in STILLS:
            still(film, name)
        else:
            clip(film, name)
        print(f"{name}: {(DOCS / f'{name}.webp').stat().st_size / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
