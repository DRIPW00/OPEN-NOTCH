//! Icons from Windows (an app's, a tray icon's) as pixels Direct2D can draw.

use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// A square picture: premultiplied BGRA, for gfx::bitmap.
pub(crate) struct Pic {
    /// Its own number, never used again.
    pub(crate) id: u64,
    pub(crate) size: u32,
    pub(crate) px: Vec<u8>,
}

impl Pic {
    pub(crate) fn new(size: u32, px: Vec<u8>) -> Pic {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Pic { id: NEXT.fetch_add(1, Ordering::Relaxed), size, px }
    }

    /// Its pixels at another size, smooth and sharp: every old pixel counts for the new ones it
    /// falls on. (Direct2D only looks at the four nearest, which makes smaller icons jagged.)
    pub(crate) fn at_size(&self, size: u32) -> Vec<u8> {
        let (from, to) = (self.size as usize, size as usize);
        if from == to || from == 0 {
            return self.px.clone();
        }
        let weights = weights(from, to);
        // Across, then down.
        let mut across = vec![[0.0f32; 4]; to * from];
        for y in 0..from {
            for (x, (first, w)) in weights.iter().enumerate() {
                let out = &mut across[y * to + x];
                for (i, w) in w.iter().enumerate() {
                    let at = (y * from + first + i) * 4;
                    (0..4).for_each(|c| out[c] += self.px[at + c] as f32 * w);
                }
            }
        }
        let mut px = Vec::with_capacity(to * to * 4);
        for (first, w) in &weights {
            for x in 0..to {
                let mut sum = [0.0f32; 4];
                for (i, w) in w.iter().enumerate() {
                    let from = &across[(first + i) * to + x];
                    (0..4).for_each(|c| sum[c] += from[c] * w);
                }
                // The filter sharpens a little past black and white; and no colour is stronger
                // than its pixel is solid.
                let a = sum[3].clamp(0.0, 255.0).round();
                px.extend([sum[0], sum[1], sum[2]].map(|v| v.clamp(0.0, a).round() as u8));
                px.push(a as u8);
            }
        }
        px
    }

    /// Is `big` this very picture, only larger? Not if an app shows its state in the small one.
    pub(crate) fn is_small(&self, big: &Pic) -> bool {
        let (all, most) = self.differs(big);
        self.size < big.size && all < 16.0 && most < 32.0
    }

    /// How much they differ (0 to 255): on the whole, and in the part of it that differs most.
    fn differs(&self, big: &Pic) -> (f32, f32) {
        const PARTS: usize = 4;
        let (n, other) = (self.size as usize, big.at_size(self.size));
        let mut parts = [(0u32, 0u32); PARTS * PARTS];
        for (i, (a, b)) in self.px.as_chunks::<4>().0.iter().zip(other.as_chunks::<4>().0).enumerate() {
            let part = &mut parts[(i / n) * PARTS / n * PARTS + (i % n) * PARTS / n];
            part.0 += (0..4).map(|c| a[c].abs_diff(b[c]) as u32).sum::<u32>();
            part.1 += 4;
        }
        let each = parts.map(|(sum, n)| sum as f32 / n.max(1) as f32);
        (each.iter().sum::<f32>() / each.len() as f32, each.into_iter().fold(0.0, f32::max))
    }
}

/// For each of `to` pixels: the first of the `from` ones that counts, and how much each does.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let step = from as f32 / to as f32;
    let wide = step.max(1.0);
    // Catmull and Rom's curve: 1 in the middle, 0 two pixels away.
    let curve = |x: f32| match x.abs() {
        x if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
        x if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
        _ => 0.0,
    };
    (0..to)
        .map(|i| {
            let mid = (i as f32 + 0.5) * step - 0.5;
            let first = ((mid - 2.0 * wide).ceil().max(0.0) as usize).min(from - 1);
            let last = ((mid + 2.0 * wide).floor().max(0.0) as usize).min(from - 1);
            let w: Vec<f32> = (first..=last).map(|j| curve((j as f32 - mid) / wide)).collect();
            let sum: f32 = w.iter().sum();
            (first, w.into_iter().map(|w| w / sum).collect())
        })
        .collect()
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
        self.square(&bitmap).map(|p| Pic::new(p.size, multiplied(p.px)))
    }

    /// A picture saved as a PNG.
    pub(crate) unsafe fn png(&self, png: &[u8]) -> Option<Pic> {
        let stream = self.0.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let frame = self.0.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        self.square(&frame)
    }

    /// The middle of a picture file, `side` px large.
    pub(crate) unsafe fn file(&self, path: &str, side: u32) -> Option<Pic> {
        let frame = self.0.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        self.middle(&frame, side)
    }

    unsafe fn middle(&self, frame: &IWICBitmapSource, side: u32) -> Option<Pic> {
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let least = w.min(h).max(1) as u64;
        let (tw, th) = [w, h].map(|v| (v as u64 * side as u64 / least).clamp(side as u64, 8 * side as u64) as i32).into();
        let small = self.0.CreateBitmapScaler().ok()?;
        small.Initialize(frame, tw as u32, th as u32, WICBitmapInterpolationModeFant).ok()?;
        let cut = self.0.CreateBitmapClipper().ok()?;
        let side = side as i32;
        cut.Initialize(&small, &WICRect { X: (tw - side) / 2, Y: (th - side) / 2, Width: side, Height: side }).ok()?;
        self.square(&cut)
    }

    unsafe fn frame(&self, bytes: &[u8]) -> Option<IWICBitmapFrameDecode> {
        let stream = self.0.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        self.0.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?.GetFrame(0).ok()
    }

    /// A copied picture (CF_DIB) as a PNG, its size, and a small one of `side` px.
    pub(crate) unsafe fn shrink(&self, dib: &[u8], side: u32) -> Option<(Vec<u8>, (u32, u32), Pic)> {
        let file = bmp(dib)?;
        let frame = self.frame(&file)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let plain = self.0.CreateFormatConverter().ok()?;
        plain.Initialize(&frame, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let out = SHCreateMemStream(None)?;
        let encoder = self.0.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        encoder.Initialize(&out, WICBitmapEncoderNoCache).ok()?;
        let mut page = None;
        encoder.CreateNewFrame(&mut page, std::ptr::null_mut()).ok()?;
        let page = page?;
        page.Initialize(None).ok()?;
        page.WriteSource(&plain, std::ptr::null()).ok()?;
        page.Commit().ok()?;
        encoder.Commit().ok()?;
        let mut size = 0u64;
        out.Seek(0, STREAM_SEEK_END, Some(&mut size)).ok()?;
        out.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let (mut png, mut read) = (vec![0u8; size as usize], 0u32);
        out.Read(png.as_mut_ptr().cast(), png.len() as u32, Some(&mut read)).ok().ok()?;
        png.truncate(read as usize);
        Some((png, (w, h), self.middle(&plain, side)?))
    }

    /// A PNG's size and small picture.
    pub(crate) unsafe fn look(&self, png: &[u8], side: u32) -> Option<((u32, u32), Pic)> {
        let frame = self.frame(png)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        Some(((w, h), self.middle(&frame, side)?))
    }

    /// The way back: a PNG as CF_DIB has it, rows from the bottom up.
    pub(crate) unsafe fn dib(&self, png: &[u8]) -> Option<Vec<u8>> {
        let to = self.0.CreateFormatConverter().ok()?;
        to.Initialize(&self.frame(png)?, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0, 0);
        to.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; w as usize * h as usize * 4];
        to.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        // BITMAPINFOHEADER: 40 bytes, one plane, 32 bits, not packed.
        let head: Vec<u8> = [40, w, h].into_iter().flat_map(u32::to_le_bytes).chain([1, 0, 32, 0]).chain([0u8; 24]).collect();
        Some(head.into_iter().chain(px.chunks_exact(w as usize * 4).rev().flatten().copied()).collect())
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
        Some(Pic::new(size as u32, px))
    }
}

/// A copied picture as a .bmp file: that needs a header more, which says where the pixels begin.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (head, bits, packed, colours) = (at(0)?, at(12)? >> 16, at(16)?, at(32)?);
    if !(40..=124).contains(&head) || dib.len() > 1 << 28 {
        return None;
    }
    let masks = if head == 40 && packed == 3 { 12 } else { 0 };
    let palette = if colours > 0 { colours.min(256) } else if bits <= 8 { 1 << bits } else { 0 } * 4;
    let from = 14 + head + masks + palette;
    let size = 14 + dib.len() as u32;
    (from < size).then(|| [&b"BM"[..], &size.to_le_bytes(), &[0; 4], &from.to_le_bytes(), dib].concat())
}

/// The shell gives some icons with colours that aren't multiplied by how solid they are, without
/// saying so: their soft edges come out bright and jagged. They're known by colours stronger than
/// their pixel is solid.
fn multiplied(mut px: Vec<u8>) -> Vec<u8> {
    let (all, _) = px.as_chunks_mut::<4>();
    if all.iter().all(|p| p[3] == 0) {
        all.iter_mut().for_each(|p| p[3] = 255); // an old one, without any transparency
    } else if all.iter().any(|p| p[..3].iter().any(|c| *c > p[3].saturating_add(2))) {
        for p in all {
            let a = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = ((*c as u32 * a + 127) / 255) as u8);
        }
    }
    px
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
