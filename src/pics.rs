//! Icons from Windows (an app's, a tray icon's) as pixels Direct2D can draw.

use windows::core::Result;
use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// A square picture: premultiplied BGRA, for gfx::bitmap.
pub(crate) struct Pic {
    pub(crate) size: u32,
    pub(crate) px: Vec<u8>,
}

/// Turns icons into pictures. Needs COM on its thread.
pub(crate) struct Pics(IWICImagingFactory);

impl Pics {
    pub(crate) unsafe fn new() -> Result<Pics> {
        Ok(Pics(CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?))
    }

    pub(crate) unsafe fn icon(&self, icon: HICON) -> Option<Pic> {
        let bitmap = self.0.CreateBitmapFromHICON(icon).ok()?;
        self.square(&bitmap)
    }

    pub(crate) unsafe fn bitmap(&self, bitmap: HBITMAP) -> Option<Pic> {
        let bitmap = self.0.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
        self.square(&bitmap)
    }

    /// A picture saved as a PNG.
    pub(crate) unsafe fn png(&self, png: &[u8]) -> Option<Pic> {
        let stream = self.0.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let frame = self.0.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        self.square(&frame)
    }

    unsafe fn square(&self, from: &IWICBitmapSource) -> Option<Pic> {
        let to = self.0.CreateFormatConverter().ok()?;
        to.Initialize(from, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0, 0);
        to.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w.max(h) > 256 {
            return None;
        }
        let mut px = vec![0u8; (w * h * 4) as usize];
        to.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        let (size, px) = squared(px, w as usize, h as usize);
        Some(Pic { size: size as u32, px })
    }
}

/// Centred in a square, with nothing around it: not every app's icon is one.
fn squared(px: Vec<u8>, w: usize, h: usize) -> (usize, Vec<u8>) {
    if w == h {
        return (w, px);
    }
    let size = w.max(h);
    let mut out = vec![0u8; size * size * 4];
    let (left, top) = ((size - w) / 2, (size - h) / 2);
    for (y, row) in px.chunks_exact(w * 4).enumerate() {
        let at = ((top + y) * size + left) * 4;
        out[at..at + w * 4].copy_from_slice(row);
    }
    (size, out)
}

#[cfg(test)]
#[path = "tests/pics.rs"]
mod tests;
