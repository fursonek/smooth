//! 1:1 GPU Genie / Scale / Suck overlay renderer (Direct3D 11 + DirectComposition).
//! Exact port of Cove's `DKGenieOverlayController.m` 2-pass Metal pipeline.

use smooth_motion::genie::{
    compute_genie_mesh, compute_scale_mesh, compute_suck_mesh, direction_for_dock, emit_triangles, emit_triangles_r, frame_passes, DockEdge, GpuVertex, MinimizeDirection, MinimizeEffect, RectF,
};
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{s, w, Error, Interface, Result, BOOL, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, HANDLE, HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_EXCLUDED_FROM_PEEK, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice3, IDXGIFactory2, IDXGISwapChain1, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Exact HLSL port of Cove's `kDKGenieMetalShaderSource` (`dk_genie_vertex` + `dk_genie_fragment`).
const HLSL_SOURCE: &str = r#"
Texture2D tex : register(t0);
SamplerState samp : register(s0);

struct VSIn {
    float2 pos      : POSITION;
    float2 uv       : TEXCOORD0;
    float2 winSize  : TEXCOORD1;
    float  alpha    : TEXCOORD2;
    float  isShadow : TEXCOORD3;
    float  radius   : TEXCOORD4;
};

struct VSOut {
    float4 pos      : SV_POSITION;
    float2 uv       : TEXCOORD0;
    float2 winSize  : TEXCOORD1;
    float  alpha    : TEXCOORD2;
    float  isShadow : TEXCOORD3;
    float  radius   : TEXCOORD4;
};

VSOut dk_genie_vs(VSIn input) {
    VSOut o;
    o.pos = float4(input.pos, 0.0, 1.0);
    o.uv = input.uv;
    o.winSize = input.winSize;
    o.alpha = input.alpha;
    o.isShadow = input.isShadow;
    o.radius = input.radius;
    return o;
}

static float dk_rrect_sdf(float2 p, float2 halfSize, float radius) {
    float2 q = abs(p) - (halfSize - float2(radius, radius));
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

float4 dk_genie_ps(VSOut input) : SV_TARGET {
    float2 halfSz = max(input.winSize * 0.5, float2(1.0, 1.0));
    float2 p = (input.uv - 0.5) * input.winSize;
    if (input.isShadow > 0.5) {
        // Soft macOS 27 elevation shadow hugging the warped rounded window
        float shadowRadius = max(input.radius, min(14.0, min(halfSz.x, halfSz.y) * 0.25));
        float sd = dk_rrect_sdf(p, halfSz, shadowRadius);
        float blur = 26.0;
        float mask = 1.0 - smoothstep(-5.0, blur, sd);
        float a = mask * mask * input.alpha;
        return float4(0.0, 0.0, 0.0, a);
    }
    // Preserve captured window corners while gently anti-aliasing warped edges
    float edgeRadius = min(input.radius, min(halfSz.x, halfSz.y) * 0.5);
    float d = dk_rrect_sdf(p, halfSz, edgeRadius);
    float aa = 1.0 - smoothstep(-0.5, 0.5, d);
    if (aa <= 0.001) return float4(0.0, 0.0, 0.0, 0.0);
    float4 c = tex.Sample(samp, clamp(input.uv, 0.0, 1.0));
    return c * (input.alpha * aa);
}
"#;

const OVERLAY_CLASS: PCWSTR = w!("SmoothGenieOverlay");
/// Hold settled unminimized frame after real window reports `!IsIconic` so dark-mode / DirectUI / Chromium
/// clients finish repainting cleanly behind the pixel-identical overlay before atomic detach.
const SETTLE_HOLD_AFTER_VISIBLE_MS: u64 = 140;
const SETTLE_MAX_WAIT_VISIBLE_MS: u64 = 140;
const HIDE_MAX_WAIT_MS: u64 = 20;
const MAX_TEX_DIM: u32 = 4096;

pub struct GenieFrameImage {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA8 pixels (`w * h * 4` bytes), shared zero-copy from snapshot cache.
    pub bgra: Arc<Vec<u8>>,
}

pub struct GenieSpec {
    pub image: GenieFrameImage,
    pub src_rect: RectF,
    pub dst_rect: RectF,
    pub canvas_rect: RectF,
    pub edge: DockEdge,
    pub effect: MinimizeEffect,
    pub minimizing: bool,
    pub fade_out_at_end: bool,
    pub duration_ms: f64,
    /// Optional head-start offset (ms) when catching an already-started external minimize so the
    /// window smoothly enters the funnel instead of popping back static at `progress = 0.0`.
    pub initial_elapsed_ms: f64,
    /// Corner radius (px) of the window on screen; 0 for square corners.
    pub corner_radius: f32,
    /// Optional predicate polled after Frame 0 commits (e.g. `wins::minimized(h)`): holds Frame 0
    /// briefly (up to 20ms) so the real window disappears behind the 1:1 overlay before warping begins.
    pub wait_until_hidden: Option<Box<dyn Fn() -> bool + Send>>,
    /// Optional predicate polled after unminimize `on_complete` (e.g. `!wins::minimized(h)`): keeps
    /// the settled unwarped frame pinned until the restored window finishes painting underneath.
    pub wait_until_visible: Option<Box<dyn Fn() -> bool + Send>>,
    pub on_first_frame: Option<Box<dyn FnOnce() + Send>>,
    pub on_complete: Option<Box<dyn FnOnce() + Send>>,
}

enum Cmd {
    /// Build the device and the shaders ahead of the first animation, so that one does not stutter.
    Warm(RectF),
    PlayBatch(Vec<GenieSpec>),
    CancelAll,
    Shutdown,
}

struct Worker {
    tx: Sender<Cmd>,
    join: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct GenieOverlay {
    worker: Mutex<Option<Worker>>,
}

impl GenieOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_worker(&self) -> Option<Sender<Cmd>> {
        let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = guard.as_ref() {
            return Some(w.tx.clone());
        }
        let (tx, rx) = mpsc::channel();
        let join = std::thread::Builder::new().name("genie-gpu".into()).spawn(move || run_worker(rx)).ok()?;
        let out = tx.clone();
        *guard = Some(Worker { tx, join: Some(join) });
        Some(out)
    }

    pub fn play(&self, spec: GenieSpec) {
        self.play_batch(vec![spec]);
    }

    pub fn play_batch(&self, specs: Vec<GenieSpec>) {
        if specs.is_empty() {
            return;
        }
        if let Some(tx) = self.ensure_worker() {
            let _ = tx.send(Cmd::PlayBatch(specs));
        }
    }

    /// Get everything ready for the first animation (shaders, device, swap chain).
    pub fn warm(&self, canvas: RectF) {
        if let Some(tx) = self.ensure_worker() {
            let _ = tx.send(Cmd::Warm(canvas));
        }
    }

    pub fn cancel_all(&self) {
        let guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = guard.as_ref() {
            let _ = w.tx.send(Cmd::CancelAll);
        }
    }

    pub fn shutdown(&self) {
        let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut w) = worker {
            let _ = w.tx.send(Cmd::Shutdown);
            if let Some(j) = w.join.take() {
                let _ = j.join();
            }
        }
    }
}

impl Drop for GenieOverlay {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Dynamic HLSL compilation via System32 d3dcompiler_47.dll
// ---------------------------------------------------------------------------

type D3DCompileFn = unsafe extern "system" fn(
    p_src_data: *const c_void,
    src_data_size: usize,
    p_source_name: PCSTR,
    p_defines: *const c_void,
    p_include: *const c_void,
    p_entrypoint: PCSTR,
    p_target: PCSTR,
    flags1: u32,
    flags2: u32,
    pp_code: *mut Option<ID3DBlob>,
    pp_error_msgs: *mut Option<ID3DBlob>,
) -> HRESULT;

fn d3d_compile_fn() -> Option<D3DCompileFn> {
    static FN: OnceLock<Option<D3DCompileFn>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let p = GetProcAddress(m, s!("D3DCompile"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, D3DCompileFn>(p))
    })
}

fn compile_shader(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let f = d3d_compile_fn().ok_or_else(|| Error::from_hresult(E_FAIL))?;
    let mut code: Option<ID3DBlob> = None;
    let mut errs: Option<ID3DBlob> = None;
    const D3DCOMPILE_OPT_LEVEL3: u32 = 1 << 15;
    let hr =
        unsafe { f(HLSL_SOURCE.as_ptr() as *const c_void, HLSL_SOURCE.len(), s!("dk_genie.hlsl"), std::ptr::null(), std::ptr::null(), entry, target, D3DCOMPILE_OPT_LEVEL3, 0, &mut code, &mut errs) };
    if hr.is_err() {
        return Err(Error::from_hresult(hr));
    }
    let blob = code.ok_or_else(|| Error::from_hresult(E_FAIL))?;
    let bytes = unsafe { std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()) };
    Ok(bytes.to_vec())
}

type ShaderPair = (Vec<u8>, Vec<u8>);

fn compiled_shaders() -> Result<&'static ShaderPair> {
    static CACHE: OnceLock<std::result::Result<ShaderPair, HRESULT>> = OnceLock::new();
    match CACHE.get_or_init(|| {
        let vs = compile_shader(s!("dk_genie_vs"), s!("vs_4_0")).map_err(|e| e.code())?;
        let ps = compile_shader(s!("dk_genie_ps"), s!("ps_4_0")).map_err(|e| e.code())?;
        Ok((vs, ps))
    }) {
        Ok(pair) => Ok(pair),
        Err(hr) => Err(Error::from_hresult(*hr)),
    }
}

// ---------------------------------------------------------------------------
// Shared D3D11 pipeline core (used by both live DComp overlay and offscreen debug renderer)
// ---------------------------------------------------------------------------

struct GeniePipeline {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    sampler: ID3D11SamplerState,
    vb: ID3D11Buffer,
    vb_cap: usize,
}

impl GeniePipeline {
    fn new(prefer_hardware: bool) -> Result<Self> {
        let (vs_bytes, ps_bytes) = compiled_shaders()?;
        let drivers = if prefer_hardware { [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] } else { [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] };

        let mut device = None;
        let mut ctx = None;
        let mut last = Error::from_hresult(E_FAIL);
        for kind in drivers {
            match unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx)) } {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        let device = device.ok_or(last)?;
        let ctx = ctx.ok_or_else(|| Error::from_hresult(E_FAIL))?;

        unsafe {
            let mut vs = None;
            device.CreateVertexShader(vs_bytes, None, Some(&mut vs))?;
            let vs = vs.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            let mut ps = None;
            device.CreatePixelShader(ps_bytes, None, Some(&mut ps))?;
            let ps = ps.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            let elems = [
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("POSITION"),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 0,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 0,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 8,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 1,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 16,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 2,
                    Format: DXGI_FORMAT_R32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 24,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 3,
                    Format: DXGI_FORMAT_R32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 28,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
                D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: s!("TEXCOORD"),
                    SemanticIndex: 4,
                    Format: DXGI_FORMAT_R32_FLOAT,
                    InputSlot: 0,
                    AlignedByteOffset: 32,
                    InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                    InstanceDataStepRate: 0,
                },
            ];
            let mut layout = None;
            device.CreateInputLayout(&elems, vs_bytes, Some(&mut layout))?;
            let layout = layout.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            // Premultiplied alpha blending matching Cove's MTLRenderPipelineColorAttachmentDescriptor.
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            device.CreateBlendState(&bd, Some(&mut blend))?;
            let blend = blend.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            let rd = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: false.into(), ..Default::default() };
            let mut raster = None;
            device.CreateRasterizerState(&rd, Some(&mut raster))?;
            let raster = raster.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            // Linear mipmapped + 8x anisotropic filtering matching Cove's MTLSamplerDescriptor.
            let sd = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_ANISOTROPIC,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 8,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler = None;
            device.CreateSamplerState(&sd, Some(&mut sampler))?;
            let sampler = sampler.ok_or_else(|| Error::from_hresult(E_FAIL))?;

            let vb_cap = 65536;
            let vb = Self::create_vb(&device, vb_cap)?;

            Ok(Self { device, ctx, vs, ps, layout, blend, raster, sampler, vb, vb_cap })
        }
    }

    fn create_vb(device: &ID3D11Device, cap: usize) -> Result<ID3D11Buffer> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: (cap * size_of::<GpuVertex>()) as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            ..Default::default()
        };
        let mut vb = None;
        unsafe { device.CreateBuffer(&desc, None, Some(&mut vb))? };
        vb.ok_or_else(|| Error::from_hresult(E_FAIL))
    }

    fn ensure_vb(&mut self, needed: usize) -> Result<()> {
        if needed <= self.vb_cap {
            return Ok(());
        }
        let next_cap = needed.next_power_of_two().max(65536);
        self.vb = Self::create_vb(&self.device, next_cap)?;
        self.vb_cap = next_cap;
        Ok(())
    }

    /// Uploads a premultiplied BGRA8 image into a hardware-mipmapped texture + SRV.
    fn create_texture_srv(&self, img: &GenieFrameImage) -> Result<ID3D11ShaderResourceView> {
        if img.w == 0 || img.h == 0 || img.bgra.len() < (img.w as usize * img.h as usize * 4) {
            return Err(Error::from_hresult(E_FAIL));
        }
        let (w, h, owned);
        let pixels: &[u8] = if img.w <= MAX_TEX_DIM && img.h <= MAX_TEX_DIM {
            w = img.w;
            h = img.h;
            &img.bgra
        } else {
            let scale = MAX_TEX_DIM as f64 / img.w.max(img.h) as f64;
            w = ((img.w as f64 * scale).floor() as u32).max(1);
            h = ((img.h as f64 * scale).floor() as u32).max(1);
            owned = downsample_bgra(&img.bgra, img.w, img.h, w, h);
            &owned
        };

        let td = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 0,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        unsafe {
            let mut tex = None;
            self.device.CreateTexture2D(&td, None, Some(&mut tex))?;
            let tex = tex.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            self.ctx.UpdateSubresource(&tex, 0, None, pixels.as_ptr() as *const c_void, w * 4, 0);
            let mut srv = None;
            self.device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            let srv = srv.ok_or_else(|| Error::from_hresult(E_FAIL))?;
            self.ctx.GenerateMips(&srv);
            Ok(srv)
        }
    }

    fn bind_pipeline(&self, rtv: &ID3D11RenderTargetView, w: u32, h: u32, clear: [f32; 4]) {
        unsafe {
            self.ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.ctx.ClearRenderTargetView(rtv, &clear);
            let vp = D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 };
            self.ctx.RSSetViewports(Some(&[vp]));
            self.ctx.RSSetState(&self.raster);
            self.ctx.OMSetBlendState(&self.blend, Some(&[0.0; 4]), 0xFFFF_FFFF);
            self.ctx.IASetInputLayout(&self.layout);
            self.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.VSSetShader(&self.vs, None);
            self.ctx.PSSetShader(&self.ps, None);
            self.ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
    }

    fn draw_batches(&mut self, verts: &[GpuVertex], draws: &[(ID3D11ShaderResourceView, u32, u32)]) -> Result<()> {
        if verts.is_empty() || draws.is_empty() {
            return Ok(());
        }
        self.ensure_vb(verts.len())?;
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.vb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(verts.as_ptr(), mapped.pData as *mut GpuVertex, verts.len());
            self.ctx.Unmap(&self.vb, 0);

            let stride = size_of::<GpuVertex>() as u32;
            let offset = 0u32;
            self.ctx.IASetVertexBuffers(0, 1, Some(&Some(self.vb.clone())), Some(&stride), Some(&offset));

            for (srv, start, count) in draws {
                if *count > 0 {
                    self.ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
                    self.ctx.Draw(*count, *start);
                }
            }
            // Unbind SRV cleanly so textures can be released promptly.
            self.ctx.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    fn trim(&self) {
        unsafe {
            if let Ok(d) = self.device.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

fn downsample_bgra(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for y in 0..dh {
        let sy = (y as u64 * sh as u64 / dh as u64).min(sh as u64 - 1) as usize;
        for x in 0..dw {
            let sx = (x as u64 * sw as u64 / dw as u64).min(sw as u64 - 1) as usize;
            let si = (sy * sw as usize + sx) * 4;
            let di = (y as usize * dw as usize + x as usize) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Live DirectComposition overlay worker
// ---------------------------------------------------------------------------

struct ActiveAnim {
    srv: ID3D11ShaderResourceView,
    src_rect: RectF,
    dst_rect: RectF,
    edge: DockEdge,
    effect: MinimizeEffect,
    minimizing: bool,
    fade_out_at_end: bool,
    duration_sec: f64,
    initial_elapsed: Duration,
    radius: f32,
    first_presented_at: Option<Instant>,
    started_at: Option<Instant>,
    first_frame_fired: bool,
    completion_fired: bool,
    finished_at: Option<Instant>,
    visible_since: Option<Instant>,
    wait_until_hidden: Option<Box<dyn Fn() -> bool + Send>>,
    wait_until_visible: Option<Box<dyn Fn() -> bool + Send>>,
    on_first_frame: Option<Box<dyn FnOnce() + Send>>,
    on_complete: Option<Box<dyn FnOnce() + Send>>,
}

struct LiveSurface {
    pipeline: GeniePipeline,
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    hwnd: HWND,
    canvas: RectF,
    px_size: (u32, u32),
    attached: bool,
}

unsafe extern "system" fn overlay_wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

impl LiveSurface {
    fn new(canvas: RectF) -> Result<Self> {
        let pipeline = GeniePipeline::new(true)?;
        let cw = (canvas.w.round() as u32).max(1);
        let ch = (canvas.h.round() as u32).max(1);

        unsafe {
            let hi = GetModuleHandleW(None)?;
            let wc = WNDCLASSW { lpfnWndProc: Some(overlay_wnd_proc), hInstance: hi.into(), lpszClassName: OVERLAY_CLASS, ..Default::default() };
            RegisterClassW(&wc);

            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let hwnd = CreateWindowExW(ex, OVERLAY_CLASS, w!(""), WS_POPUP | WS_VISIBLE, canvas.x.round() as i32, canvas.y.round() as i32, cw as i32, ch as i32, None, None, Some(hi.into()), None)?;
            let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
            // Match Smooth's own overlay: never trigger fullscreen DND / Peek / DWM window-show transitions.
            let _ = SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, 4);

            let dxgi_dev: IDXGIDevice = pipeline.device.cast()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;
            let adapter = dxgi_dev.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: cw,
                Height: ch,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = factory.CreateSwapChainForComposition(&pipeline.device, &desc, None)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            // Start detached (0% GPU compositing cost while idle; HWND stays WS_VISIBLE to eliminate show/hide blinks).
            target.SetRoot(&visual)?;
            dcomp.Commit()?;

            let mut s = Self { pipeline, dcomp, _target: target, visual, swap_chain, rtv: None, hwnd, canvas, px_size: (cw, ch), attached: false };
            s.recreate_rtv()?;
            Ok(s)
        }
    }

    fn recreate_rtv(&mut self) -> Result<()> {
        unsafe {
            let bb: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut rtv = None;
            self.pipeline.device.CreateRenderTargetView(&bb, None, Some(&mut rtv))?;
            self.rtv = rtv;
            Ok(())
        }
    }

    fn ensure_canvas(&mut self, canvas: RectF) -> Result<()> {
        let cw = (canvas.w.round() as u32).max(1);
        let ch = (canvas.h.round() as u32).max(1);
        let pos_changed = (self.canvas.x - canvas.x).abs() > 0.5 || (self.canvas.y - canvas.y).abs() > 0.5;
        let size_changed = self.px_size != (cw, ch);

        if size_changed {
            unsafe {
                self.pipeline.ctx.OMSetRenderTargets(None, None);
                self.rtv = None;
                self.pipeline.ctx.Flush();
                self.swap_chain.ResizeBuffers(2, cw, ch, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))?;
            }
            self.px_size = (cw, ch);
            self.recreate_rtv()?;
        }
        self.canvas = canvas;
        unsafe {
            let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOREDRAW;
            if !pos_changed && !size_changed {
                flags |= SWP_NOMOVE | SWP_NOSIZE;
            }
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), canvas.x.round() as i32, canvas.y.round() as i32, cw as i32, ch as i32, flags);
        }
        Ok(())
    }

    fn attach_visual(&mut self) {
        if !self.attached {
            unsafe {
                let _ = self.visual.SetContent(&self.swap_chain);
            }
            self.attached = true;
        }
    }

    fn hide_and_clear(&mut self) {
        if self.attached {
            unsafe {
                let _ = self.visual.SetContent(None);
                let _ = self.dcomp.Commit();
            }
            self.attached = false;
        }
        self.pipeline.trim();
    }
}

impl Drop for LiveSurface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn pump_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn union_rect(a: RectF, b: RectF) -> RectF {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = (a.x + a.w).max(b.x + b.w);
    let y1 = (a.y + a.h).max(b.y + b.h);
    RectF::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
}

fn fire_cancelled(specs: Vec<GenieSpec>) {
    for mut s in specs {
        if let Some(f) = s.on_first_frame.take() {
            f();
        }
        if let Some(c) = s.on_complete.take() {
            c();
        }
    }
}

fn run_worker(rx: Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut surface: Option<LiveSurface> = None;
    let mut active: Vec<ActiveAnim> = Vec::new();
    let mut frame_verts: Vec<GpuVertex> = Vec::with_capacity(16384);
    let mut draws: Vec<(ID3D11ShaderResourceView, u32, u32)> = Vec::with_capacity(32);

    'outer: loop {
        // When idle, park completely with 0% CPU until a new command arrives.
        let first_cmd = if active.is_empty() {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break 'outer,
            }
        } else {
            rx.try_recv().ok()
        };

        let mut pending_cmds = Vec::new();
        if let Some(c) = first_cmd {
            pending_cmds.push(c);
            while let Ok(more) = rx.try_recv() {
                pending_cmds.push(more);
            }
        }

        let mut has_new_batch = false;
        for cmd in pending_cmds {
            match cmd {
                Cmd::Shutdown => {
                    for mut a in active.drain(..) {
                        if !a.first_frame_fired {
                            if let Some(f) = a.on_first_frame.take() {
                                f();
                            }
                        }
                        if !a.completion_fired {
                            if let Some(c) = a.on_complete.take() {
                                c();
                            }
                        }
                    }
                    if let Some(s) = surface.as_mut() {
                        s.hide_and_clear();
                    }
                    break 'outer;
                }
                Cmd::Warm(canvas) => {
                    if surface.is_none() {
                        surface = LiveSurface::new(canvas).ok();
                        if let Some(s) = surface.as_mut() {
                            s.hide_and_clear();
                        }
                    }
                }
                Cmd::CancelAll => {
                    for mut a in active.drain(..) {
                        if !a.first_frame_fired {
                            if let Some(f) = a.on_first_frame.take() {
                                f();
                            }
                        }
                        if !a.completion_fired {
                            if let Some(c) = a.on_complete.take() {
                                c();
                            }
                        }
                    }
                    if let Some(s) = surface.as_mut() {
                        s.hide_and_clear();
                    }
                }
                Cmd::PlayBatch(specs) => {
                    let mut canvas = specs[0].canvas_rect;
                    for sp in specs.iter().skip(1) {
                        canvas = union_rect(canvas, sp.canvas_rect);
                    }
                    if !active.is_empty() {
                        if let Some(s) = surface.as_ref() {
                            canvas = union_rect(s.canvas, canvas);
                        }
                    }
                    // Recover surface if device was removed or not yet created.
                    let need_new = surface.as_ref().is_none_or(|s| unsafe { s.pipeline.device.GetDeviceRemovedReason().is_err() });
                    if need_new {
                        surface = LiveSurface::new(canvas).ok();
                    }
                    let Some(s) = surface.as_mut() else {
                        fire_cancelled(specs);
                        continue;
                    };
                    if s.ensure_canvas(canvas).is_err() {
                        fire_cancelled(specs);
                        continue;
                    }
                    for mut spec in specs {
                        match s.pipeline.create_texture_srv(&spec.image) {
                            Ok(srv) => {
                                active.push(ActiveAnim {
                                    srv,
                                    src_rect: spec.src_rect,
                                    dst_rect: spec.dst_rect,
                                    edge: spec.edge,
                                    effect: spec.effect,
                                    minimizing: spec.minimizing,
                                    fade_out_at_end: spec.fade_out_at_end,
                                    duration_sec: (spec.duration_ms / 1000.0).max(0.08),
                                    initial_elapsed: Duration::from_secs_f64((spec.initial_elapsed_ms / 1000.0).clamp(0.0, 0.12)),
                                    radius: spec.corner_radius,
                                    first_presented_at: None,
                                    started_at: None,
                                    first_frame_fired: false,
                                    completion_fired: false,
                                    finished_at: None,
                                    visible_since: None,
                                    wait_until_hidden: spec.wait_until_hidden.take(),
                                    wait_until_visible: spec.wait_until_visible.take(),
                                    on_first_frame: spec.on_first_frame.take(),
                                    on_complete: spec.on_complete.take(),
                                });
                                has_new_batch = true;
                            }
                            Err(_) => {
                                if let Some(f) = spec.on_first_frame.take() {
                                    f();
                                }
                                if let Some(c) = spec.on_complete.take() {
                                    c();
                                }
                            }
                        }
                    }
                }
            }
        }

        pump_messages();

        if active.is_empty() {
            continue;
        }
        let Some(s) = surface.as_mut() else {
            active.clear();
            continue;
        };

        let now = Instant::now();
        frame_verts.clear();
        draws.clear();
        let mut newly_presented: Vec<Box<dyn FnOnce() + Send>> = Vec::new();
        let mut newly_completed: Vec<Box<dyn FnOnce() + Send>> = Vec::new();

        for anim in &mut active {
            let raw = if let Some(start) = anim.started_at {
                ((now.saturating_duration_since(start) + anim.initial_elapsed).as_secs_f64() / anim.duration_sec).clamp(0.0, 1.0)
            } else if let Some(ref pred) = anim.wait_until_hidden {
                let waited = anim.first_presented_at.map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
                if anim.first_frame_fired && (pred() || waited >= Duration::from_millis(HIDE_MAX_WAIT_MS)) {
                    anim.started_at = Some(now);
                }
                0.0
            } else {
                anim.started_at = Some(now);
                (anim.initial_elapsed.as_secs_f64() / anim.duration_sec).clamp(0.0, 1.0)
            };
            let done = raw >= 1.0;
            let progress = if anim.minimizing { raw as f32 } else { (1.0 - raw) as f32 };

            let dir = direction_for_dock(anim.edge, anim.src_rect, anim.dst_rect);
            let mesh = match anim.effect {
                MinimizeEffect::Scale => compute_scale_mesh(anim.src_rect, anim.dst_rect, progress),
                MinimizeEffect::Suck => compute_suck_mesh(anim.src_rect, anim.dst_rect, progress),
                MinimizeEffect::Genie => compute_genie_mesh(anim.src_rect, anim.dst_rect, dir, progress),
            };

            if let Some(mesh) = mesh {
                let passes = frame_passes(progress, raw, anim.minimizing, anim.fade_out_at_end);
                // Pass 1: Soft floating elevation drop shadow
                if passes.shadow_alpha > 0.01 {
                    let v_start = frame_verts.len() as u32;
                    let v_cnt = emit_triangles_r(&mesh, anim.src_rect, s.canvas, passes.shadow_alpha, true, passes.shadow_pad, passes.shadow_shift_y, anim.radius, &mut frame_verts) as u32;
                    if v_cnt > 0 {
                        draws.push((anim.srv.clone(), v_start, v_cnt));
                    }
                }
                // Pass 2: Warped mipmapped window texture with rounded-rect AA & end crossfade
                if passes.window_alpha > 0.001 {
                    let v_start = frame_verts.len() as u32;
                    let v_cnt = emit_triangles_r(&mesh, anim.src_rect, s.canvas, passes.window_alpha, false, 0.0, 0.0, anim.radius, &mut frame_verts) as u32;
                    if v_cnt > 0 {
                        draws.push((anim.srv.clone(), v_start, v_cnt));
                    }
                }
            }

            if !anim.first_frame_fired {
                anim.first_frame_fired = true;
                anim.first_presented_at = Some(now);
                if let Some(cb) = anim.on_first_frame.take() {
                    newly_presented.push(cb);
                }
            }
            if done && !anim.completion_fired {
                anim.completion_fired = true;
                anim.finished_at = Some(now);
                if let Some(cb) = anim.on_complete.take() {
                    newly_completed.push(cb);
                }
            }
        }

        let had_first_callbacks = !newly_presented.is_empty();
        if let Some(rtv) = s.rtv.as_ref() {
            s.pipeline.bind_pipeline(rtv, s.px_size.0, s.px_size.1, [0.0; 4]);
            let _ = s.pipeline.draw_batches(&frame_verts, &draws);
            unsafe {
                let _ = s.swap_chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
                let just_attached = !s.attached;
                if just_attached {
                    s.attach_visual();
                }
                if has_new_batch || just_attached {
                    let _ = s.dcomp.Commit();
                }
                // On Frame 0 with an `on_first_frame` handoff (e.g. hiding the real window), wait until
                // DWM actually finishes composing our committed Frame 0 onto the display (0ms blink!).
                if had_first_callbacks {
                    if s.dcomp.WaitForCommitCompletion().is_err() && DwmFlush().is_err() {
                        std::thread::sleep(Duration::from_millis(8));
                    }
                } else if DwmFlush().is_err() {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
        }

        // Fire Frame-0 callbacks right after Frame 0 is composited on screen (0ms blink).
        for cb in newly_presented {
            cb();
        }
        // Fire completion callbacks (for unminimize/open, real window reveals cleanly underneath).
        for cb in newly_completed {
            cb();
        }

        let after = Instant::now();
        active.retain_mut(|a| {
            let Some(fin) = a.finished_at else { return true };
            if a.minimizing {
                return false;
            }
            if let Some(ref pred) = a.wait_until_visible {
                if a.visible_since.is_none() && (pred() || after.saturating_duration_since(fin) >= Duration::from_millis(SETTLE_MAX_WAIT_VISIBLE_MS)) {
                    a.visible_since = Some(after);
                }
                match a.visible_since {
                    Some(v) => after.saturating_duration_since(v) < Duration::from_millis(SETTLE_HOLD_AFTER_VISIBLE_MS),
                    None => true,
                }
            } else {
                after.saturating_duration_since(fin) < Duration::from_millis(SETTLE_HOLD_AFTER_VISIBLE_MS)
            }
        });

        if active.is_empty() {
            s.hide_and_clear();
        }
    }

    drop(surface);
    unsafe {
        CoUninitialize();
    }
}

// ---------------------------------------------------------------------------
// Offscreen Verification Renderer (mirrors Cove's renderDebugFrameWithWindowImage)
// ---------------------------------------------------------------------------

pub fn render_debug_frame(image: &GenieFrameImage, src: RectF, dst: RectF, direction: MinimizeDirection, effect: MinimizeEffect, progress: f32, canvas: RectF) -> Result<Vec<u8>> {
    let cw = (canvas.w.round() as u32).max(1);
    let ch = (canvas.h.round() as u32).max(1);
    let mut pipeline = GeniePipeline::new(true)?;
    let srv = pipeline.create_texture_srv(image)?;

    let mesh = match effect {
        MinimizeEffect::Scale => compute_scale_mesh(src, dst, progress),
        MinimizeEffect::Suck => compute_suck_mesh(src, dst, progress),
        MinimizeEffect::Genie => compute_genie_mesh(src, dst, direction, progress),
    }
    .ok_or_else(|| Error::from_hresult(E_FAIL))?;

    let td = D3D11_TEXTURE2D_DESC {
        Width: cw,
        Height: ch,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let stage_desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..td };

    unsafe {
        let mut rt_tex = None;
        pipeline.device.CreateTexture2D(&td, None, Some(&mut rt_tex))?;
        let rt_tex = rt_tex.ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let mut rtv = None;
        pipeline.device.CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))?;
        let rtv = rtv.ok_or_else(|| Error::from_hresult(E_FAIL))?;

        let mut staging = None;
        pipeline.device.CreateTexture2D(&stage_desc, None, Some(&mut staging))?;
        let staging = staging.ok_or_else(|| Error::from_hresult(E_FAIL))?;

        let mut verts = Vec::with_capacity(4096);
        let mut draws = Vec::with_capacity(2);
        let passes = frame_passes(progress, progress as f64, true, false);
        if passes.shadow_alpha > 0.01 {
            let start = verts.len() as u32;
            let count = emit_triangles(&mesh, src, canvas, passes.shadow_alpha, true, passes.shadow_pad, passes.shadow_shift_y, &mut verts) as u32;
            if count > 0 {
                draws.push((srv.clone(), start, count));
            }
        }
        let start = verts.len() as u32;
        let count = emit_triangles(&mesh, src, canvas, 1.0, false, 0.0, 0.0, &mut verts) as u32;
        if count > 0 {
            draws.push((srv, start, count));
        }

        pipeline.bind_pipeline(&rtv, cw, ch, [0.0; 4]);
        pipeline.draw_batches(&verts, &draws)?;
        pipeline.ctx.CopyResource(&staging, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        pipeline.ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let row_bytes = (cw as usize) * 4;
        let mut out = Vec::with_capacity(row_bytes * ch as usize);
        for y in 0..ch as usize {
            let ptr = (mapped.pData as *const u8).add(y * mapped.RowPitch as usize);
            out.extend_from_slice(std::slice::from_raw_parts(ptr, row_bytes));
        }
        pipeline.ctx.Unmap(&staging, 0);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn make_test_window(w: u32, h: u32) -> GenieFrameImage {
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                if y < 32 {
                    bgra[i] = 240;
                    bgra[i + 1] = 235;
                    bgra[i + 2] = 230;
                    bgra[i + 3] = 255;
                } else {
                    bgra[i] = 235;
                    bgra[i + 1] = 140;
                    bgra[i + 2] = 40;
                    bgra[i + 3] = 255;
                }
            }
        }
        GenieFrameImage { w, h, bgra: Arc::new(bgra) }
    }

    fn pixel_at(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn hlsl_shaders_compile_and_render_genie_frame_with_shadow_and_funnel() {
        let img = make_test_window(400, 300);
        let src = RectF::new(100.0, 60.0, 400.0, 300.0);
        let dst = RectF::new(900.0, 660.0, 48.0, 48.0);
        let canvas = RectF::new(0.0, 0.0, 1280.0, 720.0);

        let f0 = render_debug_frame(&img, src, dst, MinimizeDirection::Bottom, MinimizeEffect::Genie, 0.0, canvas).expect("t=0.0 debug render must succeed");
        assert_eq!(f0.len(), 1280 * 720 * 4);
        let center0 = pixel_at(&f0, 1280, 300, 210);
        assert!(center0[3] > 250 && center0[0] > 200, "t=0 center should be opaque blue, got {center0:?}");
        let shadow0 = pixel_at(&f0, 1280, 300, 370);
        assert!(shadow0[3] > 10 && shadow0[3] < 160 && shadow0[0] < 10, "t=0 shadow below window expected, got {shadow0:?}");
        let empty0 = pixel_at(&f0, 1280, 20, 20);
        assert_eq!(empty0, [0, 0, 0, 0], "t=0 far corner must be transparent");

        let f55 = render_debug_frame(&img, src, dst, MinimizeDirection::Bottom, MinimizeEffect::Genie, 0.55, canvas).expect("t=0.55 debug render must succeed");
        let old_corner = pixel_at(&f55, 1280, 110, 70);
        assert_eq!(old_corner[3], 0, "t=0.55 original top-left should be clear, got {old_corner:?}");
        let mut warped_pixels = 0usize;
        for y in 400..700 {
            for x in 500..960 {
                if pixel_at(&f55, 1280, x, y)[3] > 128 {
                    warped_pixels += 1;
                }
            }
        }
        assert!(warped_pixels > 500, "t=0.55 should have substantial warped funnel pixels toward dock, got {warped_pixels}");
    }

    #[test]
    fn genie_overlay_live_lifecycle_fires_first_frame_and_completion() {
        let overlay = GenieOverlay::new();
        let (tx, rx) = mpsc::channel::<(&'static str, Instant)>();
        let tx1 = tx.clone();
        let tx2 = tx.clone();
        overlay.play(GenieSpec {
            image: make_test_window(160, 120),
            src_rect: RectF::new(100.0, 100.0, 160.0, 120.0),
            dst_rect: RectF::new(500.0, 600.0, 40.0, 40.0),
            canvas_rect: RectF::new(0.0, 0.0, 800.0, 680.0),
            edge: DockEdge::Bottom,
            effect: MinimizeEffect::Genie,
            minimizing: true,
            fade_out_at_end: true,
            duration_ms: 90.0,
            initial_elapsed_ms: 0.0,
            corner_radius: 0.0,
            wait_until_hidden: None,
            wait_until_visible: None,
            on_first_frame: Some(Box::new(move || {
                let _ = tx1.send(("first", Instant::now()));
            })),
            on_complete: Some(Box::new(move || {
                let _ = tx2.send(("done", Instant::now()));
            })),
        });
        let first = rx.recv_timeout(Duration::from_secs(3)).expect("first frame callback timed out");
        let done = rx.recv_timeout(Duration::from_secs(3)).expect("completion callback timed out");
        assert_eq!(first.0, "first");
        assert_eq!(done.0, "done");
        assert!(done.1 >= first.1);
        overlay.shutdown();
    }
}
