//! Liquid glass: what's behind a window, bent at the rim like a thick lens, frosted in the middle so words can be read
//! over it, and lit along its edge. Our own shaders (liquid.hlsl) on the graphics card, only while this material is
//! chosen and something of it shows.
//!
//! Where the picture comes from (found 28 Dec 2026): Windows' window manager already keeps a live one of what's behind each
//! pane (behind.rs), as a visual of ours. `GraphicsCaptureItem::CreateFromVisual` hands that over as a texture. So the
//! screen is never captured, no window of ours is in it, and it never leaves the graphics card.
//! - The visual has to be on a window that's shown, or nothing comes.
//! - A frame comes when something there has changed; `Eyes` says so, and nothing is drawn in between.
//!
//! Nothing here knows of the app: the Material Lab (lab/) is made with this very file.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureDirtyRegionMode, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::core::BOOL;
use windows::Win32::Foundation::{E_FAIL, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::UI::Composition::Visual;

/// So many shapes one pane can have.
pub(crate) const FORMS: usize = 4;
/// What's blurred is so many times smaller. At this blur that changes no colour by a whole step (measured).
const LESS: u32 = 4;
const TAPS: usize = 15;

/// An outline as the shader has it (`Form` there).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct Form {
    pub(crate) turn: [f32; 4],
    pub(crate) at: [f32; 4],
    pub(crate) size: [f32; 4],
    pub(crate) how: [f32; 4],
}

/// How it looks; px.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Look {
    pub(crate) rim: f32,
    pub(crate) bend: f32,
    pub(crate) parted: f32,
    pub(crate) melt: f32,
    pub(crate) shade: f32,
    pub(crate) vivid: f32,
    /// How frosted its middle is, 0 to 1, and how far that blur goes.
    pub(crate) frost: f32,
    pub(crate) blur: f32,
    pub(crate) grain: f32,
    pub(crate) light: [f32; 2],
    pub(crate) shine: f32,
    pub(crate) line: f32,
    pub(crate) hues: [[f32; 3]; 3],
    pub(crate) hued: f32,
    pub(crate) calm: f32,
    /// Its edges are soft by themselves; else what it's on is cut to shape.
    pub(crate) alone: bool,
}

impl Look {
    /// Clear at the rim, calm in the middle. `s`: how large the screen's scaling makes things.
    pub(crate) fn new(s: f32) -> Look {
        Look { rim: 28.0 * s, bend: 40.0 * s, parted: 0.06, melt: 14.0 * s, shade: 0.45, vivid: 1.9, frost: 0.85, blur: 12.0 * s, grain: 1.5, light: [-0.55, -0.83], shine: 0.8, line: 1.1 * s, hues: [[0.0; 3]; 3], hued: 0.0, calm: 0.85, alone: false }
    }
}

impl Look {
    /// So far from a shape what's behind it can still be seen in it, px.
    pub(crate) fn reach(&self) -> f32 {
        let bent = self.bend.abs() * (1.0 + self.parted.abs());
        bent.max(self.rim) + self.blur * 3.5 + 4.0 * LESS as f32
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Frame {
    back: [f32; 4],
    lens: [f32; 4],
    tone: [f32; 4],
    light: [f32; 4],
    hues: [[f32; 4]; 3],
    more: [f32; 4],
    forms: [Form; FORMS],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Blur {
    step: [f32; 4],
    taps: [[f32; 4]; 16],
}

/// A bell curve this wide, read two pixels at a time: between two is both of them.
fn taps(sigma: f32) -> (usize, [[f32; 4]; 16]) {
    let mut out = [[0.0f32; 4]; 16];
    let sigma = sigma.max(0.05);
    let at = |x: f32| (-x * x / (2.0 * sigma * sigma)).exp();
    let reach = ((3.0 * sigma).ceil() as usize).clamp(1, 2 * (TAPS - 1));
    let pairs = reach.div_ceil(2);
    out[0][1] = at(0.0);
    let mut all = out[0][1];
    for i in 0..pairs {
        let (a, b) = ((2 * i + 1) as f32, (2 * i + 2) as f32);
        let (wa, wb) = (at(a), at(b));
        out[i + 1][0] = (a * wa + b * wb) / (wa + wb).max(1e-20);
        out[i + 1][1] = wa + wb;
        all += 2.0 * (wa + wb);
    }
    out[..=pairs].iter_mut().for_each(|t| t[1] /= all);
    (pairs + 1, out)
}

/// The graphics card, and what's drawn with on it.
pub(crate) struct Gpu {
    pub(crate) device: ID3D11Device,
    pub(crate) ctx: ID3D11DeviceContext,
    pub(crate) factory: IDXGIFactory2,
    winrt: IDirect3DDevice,
    corner: ID3D11VertexShader,
    quarter: ID3D11PixelShader,
    blur: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    smooth: ID3D11SamplerState,
    frame: ID3D11Buffer,
    kernel: ID3D11Buffer,
    judge: Arc<Mutex<Judge>>,
    /// Pictures are judged on another thread, by the same card: one at a time tells it what to do.
    turns: ID3D11Multithread,
}

/// Tells whether two pictures are the same, without either leaving the graphics card.
struct Judge {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext4,
    turns: ID3D11Multithread,
    corner: ID3D11VertexShader,
    other: ID3D11PixelShader,
    part: ID3D11Buffer,
    any: ID3D11Query,
    done: ID3D11Fence,
    woken: HANDLE,
    nth: u64,
    /// Something has to be drawn on, so large.
    on: Option<((u32, u32), ID3D11RenderTargetView)>,
}

// SAFETY: a D3D11 device's things may go from thread to thread; the context is only used within `turns`.
unsafe impl Send for Judge {}

impl Drop for Judge {
    fn drop(&mut self) {
        // SAFETY: made by us, not used again.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.woken) };
    }
}

impl Judge {
    /// Is anything another in that part of them (left, top, right, bottom)? None if that can't be told.
    unsafe fn other(&mut self, a: &ID3D11Texture2D, b: &ID3D11Texture2D, part: [i32; 4]) -> Option<bool> {
        /// A card that takes longer has other things to do: then it's as if it were another.
        const LONG_MS: u32 = 30;
        let (mut da, mut db) = (D3D11_TEXTURE2D_DESC::default(), D3D11_TEXTURE2D_DESC::default());
        a.GetDesc(&mut da);
        b.GetDesc(&mut db);
        if (da.Width, da.Height) != (db.Width, db.Height) {
            return Some(true);
        }
        let part = [part[0].max(0), part[1].max(0), part[2].min(da.Width as i32), part[3].min(da.Height as i32)];
        let (w, h) = (part[2] - part[0], part[3] - part[1]);
        if w <= 0 || h <= 0 {
            return Some(false);
        }
        let (w, h) = ((w as u32).div_ceil(8), (h as u32).div_ceil(8));
        let (a, b) = (seen(&self.device, a).ok()?, seen(&self.device, b).ok()?);
        if self.on.as_ref().is_none_or(|on| on.0 .0 < w || on.0 .1 < h) {
            let size = self.on.take().map_or((w, h), |on| (on.0 .0.max(w), on.0 .1.max(h)));
            let how = D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
            let (mut on, mut draw) = (None, None);
            self.device.CreateTexture2D(&how, None, Some(&mut on)).ok()?;
            self.device.CreateRenderTargetView(&on?, None, Some(&mut draw)).ok()?;
            self.on = Some((size, draw?));
        }
        let on = self.on.as_ref()?.1.clone();
        self.nth += 1;
        {
            let _turn = Turn::take(&self.turns);
            let c = &self.ctx;
            c.UpdateSubresource(&self.part, 0, None, part.as_ptr().cast::<c_void>(), 0, 0);
            c.PSSetShaderResources(0, Some(&[None, None, None]));
            c.OMSetRenderTargets(Some(&[Some(on)]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corner, None);
            c.PSSetShader(&self.other, None);
            c.PSSetConstantBuffers(2, Some(&[Some(self.part.clone())]));
            c.PSSetShaderResources(0, Some(&[a, b]));
            c.Begin(&self.any);
            c.Draw(3, 0);
            c.End(&self.any);
            c.PSSetShaderResources(0, Some(&[None, None, None]));
            c.OMSetRenderTargets(None, None);
            c.Signal(&self.done, self.nth).ok()?;
            c.Flush();
        }
        self.done.SetEventOnCompletion(self.nth, self.woken).ok()?;
        if WaitForSingleObject(self.woken, LONG_MS) != WAIT_OBJECT_0 {
            return None;
        }
        let mut any = BOOL::default();
        let _turn = Turn::take(&self.turns);
        self.ctx.GetData(&self.any, Some((&raw mut any).cast()), size_of::<BOOL>() as u32, 0).ok()?;
        Some(any.as_bool())
    }
}

/// While it's there no other thread tells the card anything.
struct Turn<'a>(&'a ID3D11Multithread);

impl Turn<'_> {
    unsafe fn take(turns: &ID3D11Multithread) -> Turn<'_> {
        turns.Enter();
        Turn(turns)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        // SAFETY: entered as it was made.
        unsafe { self.0.Leave() };
    }
}

impl Gpu {
    /// On the card whose screen it's on: Windows draws there anyway, and no other has to wake up. An error if that's no
    /// real one.
    pub(crate) unsafe fn new(output: Option<&IDXGIOutput>) -> Result<Gpu> {
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let adapter: IDXGIAdapter1 = match output.and_then(|o| o.GetParent::<IDXGIAdapter1>().ok()) {
            Some(a) => a,
            None => factory.EnumAdapters1(0)?,
        };
        if adapter.GetDesc1()?.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            return Err(E_FAIL.into());
        }
        // The driver has threads of its own to share out the work of a game. Ours is six triangles, and handing those over took
        // nearly half of what one of them costs (2.4 and 1.4 million cycles).
        let alone = D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | alone, Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0]), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))?;
        let (device, ctx) = (device.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
        // Windows hands frames over on a thread of its own.
        let turns: ID3D11Multithread = ctx.cast()?;
        let _ = turns.SetMultithreadProtected(true);
        let winrt = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
        let (mut corner, mut smooth) = (None, None);
        device.CreateVertexShader(include_bytes!("shaders/corner.cso"), None, Some(&mut corner))?;
        let pixel = |code: &[u8]| -> Result<ID3D11PixelShader> {
            let mut out = None;
            device.CreatePixelShader(code, None, Some(&mut out))?;
            out.ok_or(E_FAIL.into())
        };
        let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
        device.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: clamp, AddressV: clamp, AddressW: clamp, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut smooth))?;
        let room = |size: usize| -> Result<ID3D11Buffer> {
            let mut out = None;
            device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut out))?;
            out.ok_or(E_FAIL.into())
        };
        let corner = corner.ok_or(E_FAIL)?;
        let (mut any, mut done) = (None, None);
        device.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_OCCLUSION_PREDICATE, MiscFlags: 0 }, Some(&mut any))?;
        device.cast::<ID3D11Device5>()?.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut done)?;
        let judge = Judge {
            other: pixel(include_bytes!("shaders/other.cso"))?,
            part: room(size_of::<[i32; 4]>())?,
            any: any.ok_or(E_FAIL)?,
            done: done.ok_or(E_FAIL)?,
            woken: CreateEventW(None, false, false, None)?,
            nth: 0,
            on: None,
            device: device.clone(), ctx: ctx.cast()?, turns: turns.clone(), corner: corner.clone(),
        };
        Ok(Gpu {
            judge: Arc::new(Mutex::new(judge)),
            turns,
            quarter: pixel(include_bytes!("shaders/quarter.cso"))?,
            blur: pixel(include_bytes!("shaders/blur.cso"))?,
            glass: pixel(include_bytes!("shaders/glass.cso"))?,
            corner,
            smooth: smooth.ok_or(E_FAIL)?,
            frame: room(size_of::<Frame>())?,
            kernel: room(size_of::<Blur>())?,
            device, ctx, factory, winrt,
        })
    }

    /// It's still there: a driver may have been updated, or the card taken away.
    pub(crate) unsafe fn alive(&self) -> bool {
        self.device.GetDeviceRemovedReason().is_ok()
    }

    unsafe fn put<T>(&self, to: &ID3D11Buffer, what: &T) {
        self.ctx.UpdateSubresource(to, 0, None, (what as *const T).cast::<c_void>(), 0, 0);
    }

    /// Fill all of `to` by this shader, from these pictures.
    unsafe fn fill(&self, to: &ID3D11RenderTargetView, (w, h): (u32, u32), by: &ID3D11PixelShader, from: &[Option<ID3D11ShaderResourceView>]) {
        let c = &self.ctx;
        c.PSSetShaderResources(0, Some(&[None, None, None])); // what was drawn on before is read from next
        c.OMSetRenderTargets(Some(&[Some(to.clone())]), None);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
        c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        c.VSSetShader(&self.corner, None);
        c.PSSetShader(by, None);
        c.PSSetConstantBuffers(0, Some(&[Some(self.frame.clone()), Some(self.kernel.clone())]));
        c.PSSetSamplers(0, Some(&[Some(self.smooth.clone())]));
        c.PSSetShaderResources(0, Some(from));
        c.Draw(3, 0);
    }
}

/// A picture that's drawn on and read from.
struct Plate {
    draw: ID3D11RenderTargetView,
    read: Option<ID3D11ShaderResourceView>,
}

unsafe fn seen(device: &ID3D11Device, of: &ID3D11Texture2D) -> Result<Option<ID3D11ShaderResourceView>> {
    let mut read = None;
    device.CreateShaderResourceView(of, None, Some(&mut read))?;
    Ok(read)
}

impl Plate {
    unsafe fn new(device: &ID3D11Device, (w, h): (u32, u32)) -> Result<Plate> {
        let how = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R10G10B10A2_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..Default::default() };
        let (mut on, mut draw) = (None, None);
        device.CreateTexture2D(&how, None, Some(&mut on))?;
        let on = on.ok_or(E_FAIL)?;
        device.CreateRenderTargetView(&on, None, Some(&mut draw))?;
        Ok(Plate { draw: draw.ok_or(E_FAIL)?, read: seen(device, &on)? })
    }
}

/// What's behind, sharp and blurred.
struct Back {
    size: (u32, u32),
    small: (u32, u32),
    sharp: Option<ID3D11ShaderResourceView>,
    /// A quarter as large; between two passes; a little blurred; as much as it's to be.
    plates: [Plate; 4],
    /// How far they were blurred.
    blurred: f32,
}

/// The glass of one pane.
pub(crate) struct Glass {
    chain: IDXGISwapChain1,
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
    back: Option<Back>,
}

impl Glass {
    pub(crate) unsafe fn new(gpu: &Gpu, size: (u32, u32)) -> Result<Glass> {
        let size = (size.0.max(8), size.1.max(8));
        let how = DXGI_SWAP_CHAIN_DESC1 { Width: size.0, Height: size.1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, Scaling: DXGI_SCALING_STRETCH, ..Default::default() };
        let chain = gpu.factory.CreateSwapChainForComposition(&gpu.device, &how, None)?;
        Ok(Glass { chain, target: None, size, back: None })
    }

    /// What goes on a visual.
    pub(crate) fn content(&self) -> &IDXGISwapChain1 {
        &self.chain
    }

    /// Room for this much. It only ever gets larger: a card that opens and closes would make it anew each time.
    pub(crate) unsafe fn fit(&mut self, size: (u32, u32)) -> Result<()> {
        let to = (size.0.max(self.size.0), size.1.max(self.size.1));
        if to != self.size {
            self.target = None;
            self.chain.ResizeBuffers(0, to.0, to.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            self.size = to;
        }
        Ok(())
    }

    /// Another picture of what's behind.
    pub(crate) unsafe fn see(&mut self, gpu: &Gpu, picture: &ID3D11Texture2D) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        picture.GetDesc(&mut d);
        let size = (d.Width, d.Height);
        let sharp = seen(&gpu.device, picture)?;
        match &mut self.back {
            Some(b) if b.size == size => (b.sharp, b.blurred) = (sharp, -1.0),
            back => {
                let small = (size.0.div_ceil(LESS), size.1.div_ceil(LESS));
                let one = || Plate::new(&gpu.device, small);
                *back = Some(Back { size, small, sharp, plates: [one()?, one()?, one()?, one()?], blurred: -1.0 });
            }
        }
        Ok(())
    }

    /// Draw it and hand it to Windows.
    pub(crate) unsafe fn draw(&mut self, gpu: &Gpu, forms: &[Form], look: &Look, from: (f32, f32), time: f32) -> Result<()> {
        self.paint(gpu, forms, look, from, time)?;
        self.chain.Present(0, DXGI_PRESENT(0)).ok()
    }

    /// These shapes, the picture of what's behind beginning at `from` (px from the pane's corner), `time` in seconds for
    /// colours that drift.
    pub(crate) unsafe fn paint(&mut self, gpu: &Gpu, forms: &[Form], look: &Look, from: (f32, f32), time: f32) -> Result<()> {
        let _turn = Turn::take(&gpu.turns);
        let Some(back) = &mut self.back else { return Ok(()) };
        if back.blurred != look.blur {
            back.blurred = look.blur;
            let small = back.small;
            let one = [1.0 / small.0 as f32, 1.0 / small.1 as f32];
            let pass = |sigma: f32, step: [f32; 2]| {
                let (n, mut taps) = taps(sigma);
                (taps[15][0], taps[15][1]) = (one[0], one[1]);
                gpu.put(&gpu.kernel, &Blur { step: [step[0], step[1], n as f32, 0.0], taps });
            };
            pass(1.0, one);
            let [quarter, between, soft, frosted] = &back.plates;
            gpu.fill(&quarter.draw, small, &gpu.quarter, &[back.sharp.clone()]);
            // First a little, and that some more: together that's as far as the two squares added.
            let (whole, some) = (look.blur / LESS as f32, (look.blur / LESS as f32 * 0.4).min(1.4));
            for (sigma, from, to) in [(some, quarter, soft), ((whole * whole - some * some).max(0.0).sqrt(), soft, frosted)] {
                pass(sigma, [one[0], 0.0]);
                gpu.fill(&between.draw, small, &gpu.blur, &[from.read.clone()]);
                pass(sigma, [0.0, one[1]]);
                gpu.fill(&to.draw, small, &gpu.blur, &[between.read.clone()]);
            }
        }
        if self.target.is_none() {
            gpu.device.CreateRenderTargetView(&self.chain.GetBuffer::<ID3D11Texture2D>(0)?, None, Some(&mut self.target))?;
        }
        let Some(target) = &self.target else { return Ok(()) };
        let mut all = [Form::default(); FORMS];
        let n = forms.len().min(FORMS);
        all[..n].copy_from_slice(&forms[..n]);
        let hue = |i: usize| [look.hues[i][0], look.hues[i][1], look.hues[i][2], look.hued];
        gpu.put(&gpu.frame, &Frame {
            back: [-from.0, -from.1, 1.0 / back.size.0 as f32, 1.0 / back.size.1 as f32],
            lens: [look.rim, look.bend, look.parted, look.melt],
            tone: [look.shade, look.vivid, look.frost, look.grain],
            light: [look.light[0], look.light[1], look.shine, look.line],
            hues: [hue(0), hue(1), hue(2)],
            more: [time, n as f32, look.alone as u8 as f32, look.calm],
            forms: all,
        });
        let plates = &back.plates;
        if n > 0 {
            gpu.fill(target, self.size, &gpu.glass, &[back.sharp.clone(), plates[2].read.clone(), plates[3].read.clone()]);
        } else {
            gpu.ctx.ClearRenderTargetView(target, &[0.0; 4]);
        }
        gpu.ctx.OMSetRenderTargets(None, None);
        Ok(())
    }
}

/// Watches a visual of ours, and has its picture whenever that's another.
pub(crate) struct Eyes {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    /// What a thread of Windows' puts there.
    next: Arc<Mutex<Next>>,
    until: Option<Instant>,
    watch: Watch,
}

struct Next {
    /// The one that's shown: its picture is Windows' again once this goes.
    shown: Option<Direct3D11CaptureFrame>,
    /// The newest, and whether it's another as far as it's looked at (`part`: left, top, right, bottom, px).
    frame: Option<Direct3D11CaptureFrame>,
    told: bool,
    part: [i32; 4],
    /// Something there moves: so many aren't compared, they'll be others.
    moves: u32,
    /// Nothing of the glass is to be seen: the newest is kept, and nobody told.
    unseen: bool,
    ended: bool,
}

/// Told what's there, Windows leaves some of it out for a frame or two.
const THERE: Duration = Duration::from_millis(50);
/// Pictures come no closer together than this: a film behind it has fewer. Each costs half a millisecond of our time, most of it
/// to hand over what was drawn of it.
const APART: Duration = Duration::from_millis(16);
/// The same for what's only as deep as the closed notch: nothing can be followed in there.
const THIN: Duration = Duration::from_millis(33);
/// And for what's out of sight.
const UNSEEN: Duration = Duration::from_millis(250);

/// How closely something is looked at.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Watch {
    Closely,
    Thin,
    Unseen,
}

impl Drop for Eyes {
    fn drop(&mut self) {
        if let Ok(mut n) = self.next.lock() {
            (n.shown, n.frame, n.ended) = (None, None, true);
        }
        let _ = (self.session.Close(), self.pool.Close());
    }
}

impl Eyes {
    /// `came` is called on another thread, whenever there's one to look at.
    pub(crate) unsafe fn new(gpu: &Gpu, on: &Visual, size: (i32, i32), came: impl Fn() + Send + 'static) -> Result<Eyes> {
        let item = GraphicsCaptureItem::CreateFromVisual(on)?;
        // One that's shown, one that's ready and one that's being made.
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&gpu.winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, SizeInt32 { Width: size.0.max(1), Height: size.1.max(1) })?;
        let session = pool.CreateCaptureSession(&item)?;
        let next = Arc::new(Mutex::new(Next { shown: None, frame: None, told: false, part: [0, 0, i32::MAX, i32::MAX], moves: 0, unseen: false, ended: false }));
        let (into, first, judge) = (next.clone(), AtomicBool::new(true), gpu.judge.clone());
        pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(move |pool, _| {
            let (Ok(pool), Ok(mut n)) = (pool.ok(), into.lock()) else { return Ok(()) };
            if n.ended {
                return Ok(());
            }
            // Each is taken at once, or there's no room for the last one, which is the one that counts.
            let mut new = false;
            while let Ok(frame) = pool.TryGetNextFrame() {
                // (Before Windows 11 24H2 it doesn't say, and each counts.)
                let other = first.swap(false, Relaxed) || frame.DirtyRegions().and_then(|r| r.Size()).map_or(true, |n| n > 0);
                if other || n.frame.is_some() {
                    n.frame = Some(frame);
                }
                new |= other;
            }
            if !new || n.unseen || n.told {
                return Ok(()); // nobody looks, or it's told already that there's one
            }
            // One comes whenever a window in it draws anything, wherever that is. So it's compared, unless the last ones were others.
            let (shown, part) = (n.shown.clone(), n.part);
            n.moves = n.moves.saturating_sub(1);
            if let (Some(shown), Some(frame), 0) = (shown, n.frame.clone(), n.moves) {
                drop(n);
                let same = same(&judge, &shown, &frame, part);
                let Ok(again) = into.lock() else { return Ok(()) };
                n = again;
                // Meanwhile it may have been taken, or more of it is looked at.
                if n.ended || n.told || n.frame.is_none() || n.unseen || same && n.part == part && n.shown.as_ref() == Some(&shown) {
                    return Ok(());
                }
                n.moves = MOVES;
            }
            n.told = true;
            drop(n);
            came();
            Ok(())
        }))?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        // Both since Windows 11 24H2.
        let _ = session.SetMinUpdateInterval(APART.into());
        let _ = session.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly);
        session.StartCapture()?;
        Ok(Eyes { pool, session, _item: item, next, until: None, watch: Watch::Closely })
    }

    /// It's for something out of sight now, or thin, or something that can be looked into.
    pub(crate) fn watch(&mut self, how: Watch) {
        if std::mem::replace(&mut self.watch, how) != how {
            if let Ok(mut n) = self.next.lock() {
                n.unseen = how == Watch::Unseen;
                n.told |= !n.unseen && n.frame.is_some();
            }
            let _ = self.session.SetMinUpdateInterval(match how { Watch::Closely => APART, Watch::Thin => THIN, Watch::Unseen => UNSEEN }.into());
        }
    }

    /// Only this part of it is looked at (left, top, right, bottom, px): what's another elsewhere is of no interest.
    pub(crate) fn only(&mut self, part: [i32; 4]) {
        let Ok(mut n) = self.next.lock() else { return };
        let more = part[0] < n.part[0] || part[1] < n.part[1] || part[2] > n.part[2] || part[3] > n.part[3];
        n.part = part;
        // One that was the same up to here may not be, further out.
        n.told |= more && n.frame.is_some();
    }

    /// It was told that something else is there: what comes now isn't whole.
    pub(crate) fn wait(&mut self) {
        self.until = Some(Instant::now() + THERE);
    }

    /// Still so?
    pub(crate) fn waits(&self) -> bool {
        self.until.is_some()
    }

    /// The newest picture, if it's another than the one that's shown.
    pub(crate) unsafe fn look(&mut self) -> Option<ID3D11Texture2D> {
        if self.until.is_some_and(|t| Instant::now() < t) {
            return None;
        }
        self.until = None;
        let mut n = self.next.lock().ok()?;
        if !std::mem::take(&mut n.told) {
            return None;
        }
        n.shown = Some(n.frame.take()?);
        n.shown.as_ref().and_then(texture)
    }
}

fn texture(of: &Direct3D11CaptureFrame) -> Option<ID3D11Texture2D> {
    // SAFETY: what Windows says a surface is.
    unsafe { of.Surface().ok()?.cast::<IDirect3DDxgiInterfaceAccess>().ok()?.GetInterface().ok() }
}

/// So many pictures after one that was another aren't compared.
const MOVES: u32 = 8;

/// Are they the same in that part? Not if it can't be told.
fn same(judge: &Mutex<Judge>, a: &Direct3D11CaptureFrame, b: &Direct3D11CaptureFrame, part: [i32; 4]) -> bool {
    let (Some(a), Some(b), Ok(mut judge)) = (texture(a), texture(b), judge.lock()) else { return false };
    // SAFETY: both are held by their frames.
    unsafe { judge.other(&a, &b, part) == Some(false) }
}

#[cfg(test)]
#[path = "tests/liquid.rs"]
mod tests;
