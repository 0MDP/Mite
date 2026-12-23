//! Text recognition with the engine built into Windows. Works offline.

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

use crate::decode::Pixels;
use crate::ui::Rect;

pub struct Line {
    pub text: String,
    /// Position within the picture; both axes run from 0 to 1.
    pub at: Rect,
}

pub fn max_side() -> u32 {
    OcrEngine::MaxImageDimension().unwrap_or(2600)
}

pub fn read(p: &Pixels) -> Result<Vec<Line>, String> {
    read_inner(p).map_err(|e| e.message())
}

fn read_inner(p: &Pixels) -> windows::core::Result<Vec<Line>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let buffer = CryptographicBuffer::CreateFromByteArray(&p.data)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        p.w as i32,
        p.h as i32,
    )?;
    let (w, h) = (p.w as f32, p.h as f32);
    let mut lines = Vec::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0f32, 0f32);
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            x0 = x0.min(r.X);
            y0 = y0.min(r.Y);
            x1 = x1.max(r.X + r.Width);
            y1 = y1.max(r.Y + r.Height);
        }
        if x1 > x0 && y1 > y0 {
            lines.push(Line {
                text: line.Text()?.to_string_lossy(),
                at: Rect::new(x0 / w, y0 / h, (x1 - x0) / w, (y1 - y0) / h),
            });
        }
    }
    Ok(lines)
}
