//! The glass material as one pixel shader, ported from the Nex glass renderer
//! (`glass_ps.hlsl`, MIT, after tomacco/amazing-glass).
//!
//! One pass bends, frosts, tints, lights and cuts the silhouette of a piece of glass
//! per pixel, from a captured copy of the desktop behind it. The same pass draws the
//! rim's refraction (Snell), the dispersion at the edge, the frost from a mip chain of
//! the backdrop, the tint, the rim light, the inner shade and the outer shadow.
//!
//! Passes, all full-screen triangles:
//! 1. `PSCrop` — copy the screen into the working texture.
//! 2. `PSDown` ×n — 13-tap downsample for the frost pyramid.
//! 3. `PSGlass` — one shape's material, blended into the swap chain's back buffer.

use std::cell::RefCell;
use std::ffi::c_void;
use windows::Win32::Foundation::RECT as D3DRECT;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use smooth_shapes::Rect;

mod embedded {
    pub const VS_MAIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vs_main.dxbc"));
    pub const PS_DOWN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_down.dxbc"));
    pub const PS_GLASS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_glass.dxbc"));
    pub const PS_INK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps_ink.dxbc"));
}

const MAX_LENSES: usize = 8;
/// Most panes one ink vote can classify at once.
const MAX_INK_SHAPES: usize = 16;

/// Which foreground the glass over a backdrop needs: white ink on dark glass,
/// black ink on light glass. The same two categories as Nex's optical ink vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkTone {
    White = 1,
    Black = 2,
}

impl InkTone {
    /// The light palette (dark text) is for black ink.
    pub fn light(self) -> bool {
        matches!(self, InkTone::Black)
    }
}

/// The look, in the shader's own units (CSS px, and fractions of the shape).
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Thickness of the glass as a share of the rim width: how far a ray is
    /// carried sideways at the edge.
    pub depth: f32,
    /// Rim width as a fraction of the short side.
    pub bezel: f32,
    /// ...capped, CSS px.
    pub max_bezel: f32,
    pub zoom: f32,
    /// Colour split at the rim, as a fraction of the shift.
    pub dispersion: f32,
    /// Frost, a Gaussian's standard deviation in CSS px.
    pub blur: f32,
    pub saturate: f32,
    pub lum: f32,
    pub contrast: f32,
    /// Rim light gain.
    pub rim: f32,
    /// Rim light line width, CSS px.
    pub rim_width: f32,
    /// Inner dark line on the side away from the light.
    pub shade: f32,
    /// Light direction, degrees (y down: -135 is the top left).
    pub light: f32,
    /// Share of the frost left on the outermost ring, so the bend stays visible.
    pub rim_frost: f32,
    pub balance_frost: bool,
    /// Shared refractive shell profile with a source-coloured rim.
    pub liquid: bool,
    pub tint: [f32; 4],
    /// Contact shadow: opacity at the outline, offset down, and reach, CSS px.
    pub shadow: [f32; 3],
    pub fade: f32,
}

impl Look {
    /// The live Liquid glass of the reference app: a light softening (never a frost),
    /// a thin lit rim, a small magnification of the backdrop, and the bend carried far
    /// enough in to be seen.
    pub fn liquid(tint: [f32; 4]) -> Look {
        Look {
            depth: 2.4,
            bezel: 0.44,
            max_bezel: 24.0,
            zoom: 1.05,
            dispersion: 0.018,
            blur: 2.0,
            saturate: 1.06,
            lum: 1.0,
            contrast: 1.0,
            rim: 0.24,
            rim_width: 0.58,
            shade: 0.03,
            light: -135.0,
            rim_frost: 1.0,
            balance_frost: true,
            liquid: true,
            tint,
            shadow: [0.16, 2.0, 30.0],
            fade: 1.0,
        }
    }

    /// A strip's lens: the same glass, with a rim a 30–56 px band can hold without
    /// bending its own content.
    pub fn bar(tint: [f32; 4]) -> Look {
        Look { bezel: 0.15, max_bezel: 24.0, ..Look::liquid(tint) }
    }
}

/// The constant buffer, field for field with `cbuffer CB` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Cb {
    win: [f32; 4],
    reg: [f32; 4],
    shape: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    d: [f32; 4],
    tint: [f32; 4],
    pass: [f32; 4],
    ext: [f32; 4],
    sub: [f32; 4],
    opt: [f32; 4],
    lens_a: [f32; 4],
    lens_b: [f32; 4],
    lens_c: [f32; 4],
    lens_t: [f32; 4],
    lens: [[f32; 4]; 3 * MAX_LENSES],
    classic: [f32; 4],
    liquid: [f32; 4],
    fade: [f32; 4],
}

/// The backdrop and its frost pyramid.
struct Region {
    w: u32,
    h: u32,
    levels: u32,
    tex: ID3D11Texture2D,
    rtv: Vec<ID3D11RenderTargetView>,
    srv: Vec<ID3D11ShaderResourceView>,
    full: ID3D11ShaderResourceView,
}

impl Region {
    unsafe fn new(dev: &ID3D11Device, w: u32, h: u32) -> Result<Region, String> {
        let levels = MAX_LOD_LEVELS.min(32 - w.min(h).leading_zeros()).max(1);
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            dev.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: levels,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut tex as *mut _),
            )
        }
        .map_err(|e| format!("region texture failed: {e:?}"))?;
        let tex = tex.ok_or("region texture came back empty")?;
        let mut rtv = Vec::with_capacity(levels as usize);
        let mut srv = Vec::with_capacity(levels as usize);
        for mip in 0..levels {
            let mut r: Option<ID3D11RenderTargetView> = None;
            unsafe {
                dev.CreateRenderTargetView(
                    &tex,
                    Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_RTV { MipSlice: mip } },
                    } as *const _),
                    Some(&mut r as *mut _),
                )
            }
            .map_err(|e| format!("region rtv {mip} failed: {e:?}"))?;
            rtv.push(r.ok_or("region rtv came back empty")?);
            srv.push(unsafe { srv_mip(dev, &tex, mip, 1)? });
        }
        let full = unsafe { srv_mip(dev, &tex, 0, levels)? };
        Ok(Region { w, h, levels, tex, rtv, srv, full })
    }
}

const MAX_LOD_LEVELS: u32 = 9;

unsafe fn srv_mip(dev: &ID3D11Device, tex: &ID3D11Texture2D, mip: u32, count: u32) -> Result<ID3D11ShaderResourceView, String> {
    let mut view: Option<ID3D11ShaderResourceView> = None;
    unsafe {
        dev.CreateShaderResourceView(
            tex,
            Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: mip, MipLevels: count } },
            } as *const _),
            Some(&mut view as *mut _),
        )
    }
    .map_err(|e| format!("region srv failed: {e:?}"))?;
    view.ok_or_else(|| "region srv came back empty".to_string())
}

/// A 1×N R8 target for the categorical ink vote of every pane in a frame,
/// and a matching staging texture to read those bytes back.
struct InkProbe {
    target: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    staging: ID3D11Texture2D,
}

pub struct GlassPs {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps_down: ID3D11PixelShader,
    ps_glass: ID3D11PixelShader,
    ps_ink: ID3D11PixelShader,
    cb: ID3D11Buffer,
    smp: ID3D11SamplerState,
    smp_ani: ID3D11SamplerState,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    region: RefCell<Option<Region>>,
    ink: InkProbe,
}

impl InkProbe {
    fn new(dev: &ID3D11Device) -> Result<InkProbe, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: MAX_INK_SHAPES as u32,
            Height: 1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let texture = |d: &D3D11_TEXTURE2D_DESC| -> Result<ID3D11Texture2D, String> {
            let mut out: Option<ID3D11Texture2D> = None;
            unsafe { dev.CreateTexture2D(d, None, Some(&mut out)) }.map_err(|e| format!("ink texture failed: {e:?}"))?;
            out.ok_or_else(|| "ink texture came back empty".to_string())
        };
        let target = texture(&desc)?;
        let staging = texture(&D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        })?;
        let mut view: Option<ID3D11RenderTargetView> = None;
        unsafe { dev.CreateRenderTargetView(&target, None, Some(&mut view)) }.map_err(|e| format!("ink target failed: {e:?}"))?;
        Ok(InkProbe { target, view: view.ok_or("ink target came back empty")?, staging })
    }
}

impl GlassPs {
    pub fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<GlassPs, String> {
        for (name, bytes) in [("PSGlass", embedded::PS_GLASS), ("PSDown", embedded::PS_DOWN), ("PSSurfaceInk", embedded::PS_INK), ("VSMain", embedded::VS_MAIN)] {
            if bytes.is_empty() {
                return Err(format!("{name} was not compiled at build time; the shader path is off"));
            }
        }
        let vs = unsafe { shader_vs(dev, embedded::VS_MAIN)? };
        let ps_down = unsafe { shader_ps(dev, embedded::PS_DOWN, "PSDown")? };
        let ps_glass = unsafe { shader_ps(dev, embedded::PS_GLASS, "PSGlass")? };
        let ps_ink = unsafe { shader_ps(dev, embedded::PS_INK, "PSSurfaceInk")? };
        let ink = InkProbe::new(dev)?;
        let mut cb: Option<ID3D11Buffer> = None;
        unsafe {
            dev.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: std::mem::size_of::<Cb>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                },
                None,
                Some(&mut cb as *mut _),
            )
        }
        .map_err(|e| format!("constant buffer failed: {e:?}"))?;
        let sampler = |filter: D3D11_FILTER, aniso: u32| D3D11_SAMPLER_DESC {
            Filter: filter,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: aniso,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let (mut smp, mut smp_ani): (Option<ID3D11SamplerState>, Option<ID3D11SamplerState>) = (None, None);
        unsafe {
            dev.CreateSamplerState(&sampler(D3D11_FILTER_MIN_MAG_MIP_LINEAR, 1), Some(&mut smp as *mut _))
                .map_err(|e| format!("sampler failed: {e:?}"))?;
            dev.CreateSamplerState(&sampler(D3D11_FILTER_ANISOTROPIC, 16), Some(&mut smp_ani as *mut _))
                .map_err(|e| format!("anisotropic sampler failed: {e:?}"))?;
        }
        // Premultiplied source over destination, so panes compose on one buffer.
        let mut blend: Option<ID3D11BlendState> = None;
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: 0x0f,
        };
        unsafe { dev.CreateBlendState(&desc, Some(&mut blend as *mut _)) }.map_err(|e| format!("blend state failed: {e:?}"))?;
        // Scissor test on: one pane's draw stays inside its own rectangle and shadow.
        let rdesc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            ScissorEnable: true.into(),
            ..Default::default()
        };
        let mut raster: Option<ID3D11RasterizerState> = None;
        unsafe { dev.CreateRasterizerState(&rdesc, Some(&mut raster as *mut _)) }.map_err(|e| format!("rasterizer state failed: {e:?}"))?;
        Ok(GlassPs {
            dev: dev.clone(),
            ctx: ctx.clone(),
            vs,
            ps_down,
            ps_glass,
            ps_ink,
            cb: cb.ok_or("constant buffer came back empty")?,
            smp: smp.ok_or("sampler came back empty")?,
            smp_ani: smp_ani.ok_or("anisotropic sampler came back empty")?,
            blend: blend.ok_or("blend state came back empty")?,
            raster: raster.ok_or("rasterizer state came back empty")?,
            region: RefCell::new(None),
            ink,
        })
    }

    /// Copy the captured screen into the working texture and build its frost pyramid.
    /// One call per frame, then `draw_shape` for every pane on the screen.
    pub fn prepare(&self, source: &ID3D11Texture2D, size: (u32, u32)) -> Result<(), String> {
        let (rw, rh) = size;
        if rw == 0 || rh == 0 {
            return Err("empty backdrop".into());
        }
        let mut slot = self.region.borrow_mut();
        let need_new = match slot.as_ref() {
            Some(r) => r.w != rw || r.h != rh,
            None => true,
        };
        if need_new {
            *slot = Some(unsafe { Region::new(&self.dev, rw, rh)? });
        }
        let region = slot.as_ref().ok_or("no region")?;
        unsafe {
            let ctx = &self.ctx;
            // Only mip 0: the destination carries the whole frost pyramid, so CopyResource
            // (which needs identical mip counts) silently does nothing.
            ctx.CopySubresourceRegion(&region.tex, 0, 0, 0, 0, source, 0, None);
            // Scissor is enabled in the shared rasterizer state; without a rect the
            // frost mip passes draw nothing and every frosted sample stays black.
            ctx.RSSetScissorRects(Some(&[D3DRECT { left: 0, top: 0, right: rw as i32, bottom: rh as i32 }]));
            let mut w = rw;
            let mut h = rh;
            for level in 1..region.levels {
                let cb = Cb { pass: [1.0 / w as f32, 1.0 / h as f32, (w / 2).max(1) as f32, (h / 2).max(1) as f32], ..Cb::default() };
                self.pass(&self.ps_down, &region.rtv[level as usize], (w / 2).max(1), (h / 2).max(1), &region.srv[(level - 1) as usize], &cb);
                w = (w / 2).max(1);
                h = (h / 2).max(1);
            }
        }
        Ok(())
    }

    /// Classify the ink for each pane in the prepared backdrop. `shapes` are pane
    /// rectangles and radii in device pixels; `held` is the previous vote per pane,
    /// used as the shader's hysteresis input. Writes one byte per pane.
    pub fn probe_inks(&self, shapes: &[(Rect, f32)], scale: f32, held: &[Option<InkTone>]) -> Result<(), String> {
        if shapes.is_empty() {
            return Ok(());
        }
        if shapes.len() > MAX_INK_SHAPES {
            return Err(format!("too many ink shapes: {}", shapes.len()));
        }
        let region = self.region.borrow();
        let region = region.as_ref().ok_or("no prepared backdrop")?;
        unsafe {
            self.ctx.ClearRenderTargetView(&self.ink.view, &[0.0; 4]);
            self.ctx.RSSetScissorRects(Some(&[D3DRECT { left: 0, top: 0, right: MAX_INK_SHAPES as i32, bottom: 1 }]));
        }
        for (i, (r, radius)) in shapes.iter().enumerate() {
            let held = held.get(i).copied().flatten();
            let cb = Cb {
                win: [region.w as f32, region.h as f32, region.w as f32, region.h as f32],
                // PSSurfaceInk samples the pane from `reg.xy` + the shape's size.
                reg: [r.x, r.y, region.w as f32, region.h as f32],
                shape: [(r.w / (2.0 * scale)).max(1e-3), (r.h / (2.0 * scale)).max(1e-3), radius / scale, scale],
                // z: held ink, 0 unknown, 1 white ink (dark glass), 2 black ink (light glass).
                opt: [0.0, 1.0, held.map_or(0.0, |t| t as u8 as f32), 0.0],
                // z: adaptive ink on; w: liquid shell voting path.
                classic: [0.0, 0.0, 1.0, 1.0],
                ..Cb::default()
            };
            unsafe { self.probe_pass(i as u32, &region.full, &cb) };
        }
        self.unbind();
        unsafe {
            self.ctx.CopyResource(&self.ink.staging, &self.ink.target);
            // The probe can be the only command queued on a still desktop.
            self.ctx.Flush();
        }
        Ok(())
    }

    /// Read the bytes written by `probe_inks`. `Ok(None)` means the GPU is still busy;
    /// try again on the next tick.
    pub fn read_inks(&self, count: usize) -> Result<Option<Vec<InkTone>>, String> {
        if count == 0 {
            return Ok(Some(Vec::new()));
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        match unsafe { self.ctx.Map(&self.ink.staging, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32, Some(&mut mapped)) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
            Err(e) => return Err(format!("ink readback failed: {e:?}")),
        }
        let n = count.min(MAX_INK_SHAPES);
        let bytes = unsafe { std::slice::from_raw_parts(mapped.pData as *const u8, n) };
        let tones = bytes.iter().map(|b| if *b >= 128 { InkTone::Black } else { InkTone::White }).collect();
        unsafe { self.ctx.Unmap(&self.ink.staging, 0) };
        Ok(Some(tones))
    }

    unsafe fn probe_pass(&self, x: u32, srv: &ID3D11ShaderResourceView, cb: &Cb) {
        let ctx = &self.ctx;
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.UpdateSubresource(&self.cb, 0, None, cb as *const Cb as *const c_void, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(self.ink.view.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: x as f32, TopLeftY: 0.0, Width: 1.0, Height: 1.0, MinDepth: 0.0, MaxDepth: 1.0 }]));
            ctx.RSSetState(Some(&self.raster));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps_ink, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.smp.clone()), Some(self.smp_ani.clone())]));
            ctx.Draw(3, 0);
        }
    }

    /// Draw one piece of glass: `rect` is x, y, w, h in device pixels of the buffer,
    /// `radius` is the corner radius in device pixels, `scale` is device pixels per
    /// CSS pixel. The buffer is the whole screen; each shape blends into it.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_shape(&self, target: &ID3D11RenderTargetView, buffer: (u32, u32), rect: (f32, f32, f32, f32), radius: f32, scale: f32, look: &Look) -> Result<(), String> {
        let region = self.region.borrow();
        let region = region.as_ref().ok_or("no prepared backdrop")?;
        let (bx, by, bw, bh) = (rect.0, rect.1, rect.2, rect.3);
        let (half_w, half_h) = (bw / (2.0 * scale), bh / (2.0 * scale));
        let radius_css = radius / scale;
        let cb = Cb {
            win: [buffer.0 as f32, buffer.1 as f32, region.w as f32, region.h as f32],
            reg: [0.0, 0.0, region.w as f32, region.h as f32],
            shape: [half_w.max(1e-3), half_h.max(1e-3), radius_css, scale],
            a: [look.depth, look.bezel, look.max_bezel, look.zoom],
            b: [look.dispersion, look.blur, look.saturate, look.lum],
            c: [look.contrast, look.rim, look.rim_width, look.shade],
            d: [look.light, look.shadow[0], look.shadow[1], look.shadow[2]],
            tint: look.tint,
            pass: [0.0; 4],
            ext: [0.0, 0.0, 0.0, 0.0],
            // The glass centre against the buffer centre.
            sub: [bx + bw * 0.5 - buffer.0 as f32 * 0.5, by + bh * 0.5 - buffer.1 as f32 * 0.5, 0.0, 0.0],
            opt: [0.0, look.rim_frost, 0.0, if look.balance_frost { 1.0 } else { 0.0 }],
            classic: [0.0, 0.0, 0.0, if look.liquid { 1.0 } else { 0.0 }],
            liquid: [0.0, 0.0, 0.0, 0.0],
            fade: [look.fade.clamp(0.0, 1.0); 4],
            ..Cb::default()
        };
        // Only the pane and its shadow are drawn, so the rest of the buffer is kept.
        let reach = look.shadow[2] * scale + 4.0;
        let left = ((bx - reach).floor() as i32).max(0);
        let top = ((by - reach).floor() as i32).max(0);
        let right = ((bx + bw + reach).ceil() as i32).min(buffer.0 as i32);
        let bottom = ((by + bh + reach).ceil() as i32).min(buffer.1 as i32);
        if right <= left || bottom <= top {
            return Ok(());
        }
        let scissor = D3DRECT { left, top, right, bottom };
        unsafe {
            self.ctx.RSSetScissorRects(Some(&[scissor]));
            self.ctx.OMSetBlendState(Some(&self.blend), Some(&[0.0f32; 4]), u32::MAX);
            self.pass(&self.ps_glass, target, buffer.0, buffer.1, &region.full, &cb);
            self.unbind();
        }
        Ok(())
    }

    /// Empty the target before the shapes of a frame are drawn.
    pub fn clear(&self, target: &ID3D11RenderTargetView) {
        unsafe {
            let _ = self.ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            self.ctx.ClearRenderTargetView(target, &[0.0; 4]);
        }
    }

    unsafe fn pass(&self, ps: &ID3D11PixelShader, rtv: &ID3D11RenderTargetView, w: u32, h: u32, srv: &ID3D11ShaderResourceView, cb: &Cb) {
        let ctx = &self.ctx;
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.UpdateSubresource(&self.cb, 0, None, cb as *const Cb as *const c_void, 0, 0);
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            ctx.RSSetState(Some(&self.raster));
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.smp.clone()), Some(self.smp_ani.clone())]));
            ctx.Draw(3, 0);
        }
    }

    /// Leave nothing bound, so a resize or a release of the swap chain is not held up.
    pub fn unbind(&self) {
        unsafe {
            self.ctx.PSSetShaderResources(0, Some(&[None]));
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx.OMSetBlendState(None, None, u32::MAX);
        }
    }
}

unsafe fn shader_vs(dev: &ID3D11Device, bytes: &[u8]) -> Result<ID3D11VertexShader, String> {
    let mut vs: Option<ID3D11VertexShader> = None;
    unsafe { dev.CreateVertexShader(bytes, None, Some(&mut vs as *mut _)) }.map_err(|e| format!("VSMain failed: {e:?}"))?;
    vs.ok_or_else(|| "VSMain came back empty".to_string())
}

unsafe fn shader_ps(dev: &ID3D11Device, bytes: &[u8], entry: &str) -> Result<ID3D11PixelShader, String> {
    let mut ps: Option<ID3D11PixelShader> = None;
    unsafe { dev.CreatePixelShader(bytes, None, Some(&mut ps as *mut _)) }.map_err(|e| format!("{entry} failed: {e:?}"))?;
    ps.ok_or_else(|| format!("{entry} came back empty"))
}
