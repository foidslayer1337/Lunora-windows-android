use std::collections::HashMap;
use std::ops::Range;

use egui::TextureId;
use egui::epaint::{ClippedPrimitive, ImageDelta, Vertex, textures::TexturesDelta};
use windows::Win32::Foundation::{DXGI_STATUS_OCCLUDED, HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result as Win, s};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

use super::{Backend, Batch, Clip, Globals, Rows, Shown, pixels};

const LEVELS: usize = 6;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

struct Target {
    draw: ID3D11RenderTargetView,
    read: ID3D11ShaderResourceView,
    size: [u32; 2],
}

struct Program {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
}

struct Pool {
    buffer: ID3D11Buffer,
    bytes: u32,
}

struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    mesh: Program,
    effect: Program,
    blur: Program,
    layout: ID3D11InputLayout,
    rows: ID3D11Buffer,
    vertices: Option<Pool>,
    indices: Option<Pool>,
    blend: ID3D11BlendState,
    clipped: ID3D11RasterizerState,
    free: ID3D11RasterizerState,
    textures: HashMap<TextureId, (ID3D11Texture2D, ID3D11ShaderResourceView)>,
    backdrops: [ID3D11ShaderResourceView; 2],
    window: Option<Target>,
    targets: Vec<Target>,
    size: [u32; 2],
    globals: [f32; 4],
}

/// A window with a Direct3D 11 picture in it.
pub struct Screen {
    renderer: Renderer,
    swap: IDXGISwapChain1,
    batch: Batch,
}

macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name))
    };
}

fn device(kind: D3D_DRIVER_TYPE) -> Win<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // One thread is enough. The driver would start several more on its own.
    let flags = D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0];
    unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), flags, Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
    Ok((device.unwrap(), context.unwrap()))
}

impl Screen {
    pub fn new(event_loop: &ActiveEventLoop, attributes: WindowAttributes) -> Result<(Window, Screen), String> {
        let window = event_loop.create_window(attributes).map_err(|e| trf!("Nie można otworzyć okna: {e}", "Could not open the window: {e}"))?;
        let screen = Screen::on(&window)?;
        Ok((window, screen))
    }

    /// Start drawing in a window. Also used after the graphics card was reset.
    pub fn on(window: &Window) -> Result<Screen, String> {
        let size = window.inner_size();
        Screen::connect(window, [size.width.max(1), size.height.max(1)]).map_err(|e| trf!("Nie można uruchomić grafiki: {}", "Could not start the graphics: {}", e.message()))
    }

    fn connect(window: &Window, size: [u32; 2]) -> Win<Screen> {
        unsafe {
            // Without a usable card Windows draws with the processor.
            let (device, context) = device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?;
            let dxgi: IDXGIDevice1 = device.cast()?;
            let _ = dxgi.SetMaximumFrameLatency(1);
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let handle = crate::platform::handle(window);
            let wanted = DXGI_SWAP_CHAIN_DESC1 {
                Width: size[0],
                Height: size[1],
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT | DXGI_USAGE_SHADER_INPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&device, handle, &wanted, None, None)?;
            // Alt+Enter would switch to exclusive full screen behind our back.
            factory.MakeWindowAssociation(handle, DXGI_MWA_NO_ALT_ENTER)?;
            let mut screen = Screen { renderer: Renderer::new(device, context)?, swap, batch: Batch::default() };
            screen.renderer.size = size;
            screen.attach()?;
            Ok(screen)
        }
    }

    fn attach(&mut self) -> Win<()> {
        let texture: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0)? };
        self.renderer.window = Some(self.renderer.view(&texture, self.renderer.size)?);
        Ok(())
    }

    pub fn max_texture_side(&self) -> usize {
        if unsafe { self.renderer.device.GetFeatureLevel() }.0 >= D3D_FEATURE_LEVEL_11_0.0 { 16384 } else { 8192 }
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        if size[0] == 0 || size[1] == 0 || size == self.renderer.size {
            return;
        }
        unsafe {
            // Every reference to the old pictures has to go first.
            self.renderer.window = None;
            self.renderer.targets.clear();
            self.renderer.context.ClearState();
            self.renderer.context.Flush();
            self.renderer.size = size;
            let _ = self.swap.ResizeBuffers(0, size[0], size[1], DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).and_then(|_| self.attach());
        }
    }

    pub fn textures(&mut self, delta: &TexturesDelta) {
        for (id, images) in &delta.set {
            for image in images {
                let _ = self.renderer.upload(*id, image);
            }
        }
    }

    pub fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.renderer.textures.remove(id);
        }
    }

    /// The new picture behind the glass. The previous one stays for the transition.
    pub fn set_backdrop(&mut self, size: [usize; 2], rgba: &[u8]) {
        if let Ok(new) = self.renderer.texture(size, rgba) {
            self.renderer.backdrops.swap(0, 1);
            self.renderer.backdrops[1] = new.1;
        }
    }

    pub fn paint(&mut self, primitives: &[ClippedPrimitive], globals: &Globals) -> Shown {
        if self.renderer.window.is_none() {
            return Shown::Lost;
        }
        let size = self.renderer.size;
        self.renderer.globals = [size[0] as f32, size[1] as f32, globals.scale, globals.mono];
        self.batch.draw(&mut self.renderer, primitives, globals, size);
        let shown = unsafe { self.swap.Present(1, DXGI_PRESENT(0)) };
        match shown {
            DXGI_STATUS_OCCLUDED => Shown::Hidden,
            e if e.is_err() => Shown::Lost,
            _ => Shown::Yes,
        }
    }

    /// A hidden window does not need its working pictures.
    pub fn rest(&mut self) {
        self.renderer.targets.clear();
        (self.renderer.vertices, self.renderer.indices) = (None, None);
        unsafe {
            self.renderer.context.ClearState();
            self.renderer.context.Flush();
            if let Ok(device) = self.renderer.device.cast::<IDXGIDevice3>() {
                device.Trim();
            }
        }
    }
}

impl Renderer {
    unsafe fn new(device: ID3D11Device, context: ID3D11DeviceContext) -> Win<Renderer> {
        unsafe {
            let program = |vertex: &[u8], pixel: &[u8]| -> Win<Program> {
                let (mut v, mut p) = (None, None);
                device.CreateVertexShader(vertex, None, Some(&mut v))?;
                device.CreatePixelShader(pixel, None, Some(&mut p))?;
                Ok(Program { vertex: v.unwrap(), pixel: p.unwrap() })
            };
            let mesh = program(shader!("mesh_vertex"), shader!("mesh_pixel"))?;
            let effect = program(shader!("effect_vertex"), shader!("effect_pixel"))?;
            let blur = program(shader!("blur_vertex"), shader!("blur_pixel"))?;
            let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
                SemanticName: name,
                Format: format,
                AlignedByteOffset: offset,
                InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
                ..Default::default()
            };
            let elements = [element(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0), element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8), element(s!("COLOR"), DXGI_FORMAT_R8G8B8A8_UNORM, 16)];
            let mut layout = None;
            device.CreateInputLayout(&elements, shader!("mesh_vertex"), Some(&mut layout))?;
            let mut rows = None;
            let numbers = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Rows>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&numbers, None, Some(&mut rows))?;
            // Colours carry their alpha already.
            let mut mode = D3D11_BLEND_DESC::default();
            mode.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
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
            device.CreateBlendState(&mode, Some(&mut blend))?;
            let raster = |scissor: bool| -> Win<ID3D11RasterizerState> {
                let mode = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ScissorEnable: scissor.into(), ..Default::default() };
                let mut state = None;
                device.CreateRasterizerState(&mode, Some(&mut state))?;
                Ok(state.unwrap())
            };
            let (clipped, free) = (raster(true)?, raster(false)?);
            // The default sampler is linear and clamped, which is all this program needs.
            let night = texture(&device, [1, 1], &[9, 14, 21, 255])?.1;
            Ok(Renderer {
                mesh,
                effect,
                blur,
                layout: layout.unwrap(),
                rows: rows.unwrap(),
                vertices: None,
                indices: None,
                blend: blend.unwrap(),
                clipped,
                free,
                textures: HashMap::new(),
                backdrops: [night.clone(), night],
                window: None,
                targets: vec![],
                size: [1, 1],
                globals: [1.; 4],
                device,
                context,
            })
        }
    }

    fn texture(&self, size: [usize; 2], rgba: &[u8]) -> Win<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
        texture(&self.device, size, rgba)
    }

    fn view(&self, texture: &ID3D11Texture2D, size: [u32; 2]) -> Win<Target> {
        let (mut draw, mut read) = (None, None);
        unsafe {
            self.device.CreateRenderTargetView(texture, None, Some(&mut draw))?;
            self.device.CreateShaderResourceView(texture, None, Some(&mut read))?;
        }
        Ok(Target { draw: draw.unwrap(), read: read.unwrap(), size })
    }

    fn upload(&mut self, id: TextureId, delta: &ImageDelta) -> Win<()> {
        let (size, bytes) = pixels(delta);
        match delta.pos {
            Some([x, y]) => {
                let Some((texture, _)) = self.textures.get(&id) else { return Ok(()) };
                let place = D3D11_BOX { left: x as u32, top: y as u32, front: 0, right: (x + size[0]) as u32, bottom: (y + size[1]) as u32, back: 1 };
                unsafe { self.context.UpdateSubresource(texture, 0, Some(&place), bytes.as_ptr().cast(), size[0] as u32 * 4, 0) };
            }
            None => {
                let new = self.texture(size, bytes)?;
                self.textures.insert(id, new);
            }
        }
        Ok(())
    }

    /// Copy into a buffer that is as large as the largest frame so far.
    fn fill(&self, pool: &mut Option<Pool>, data: &[u8], kind: D3D11_BIND_FLAG) -> Win<()> {
        let need = data.len() as u32;
        if need == 0 {
            return Ok(());
        }
        unsafe {
            if pool.as_ref().is_none_or(|p| p.bytes < need || p.bytes > 1 << 20 && p.bytes / 8 > need) {
                let bytes = need.next_power_of_two().max(1 << 15);
                let about = D3D11_BUFFER_DESC { ByteWidth: bytes, Usage: D3D11_USAGE_DYNAMIC, BindFlags: kind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, ..Default::default() };
                let mut buffer = None;
                self.device.CreateBuffer(&about, None, Some(&mut buffer))?;
                *pool = buffer.map(|buffer| Pool { buffer, bytes });
            }
            let Some(pool) = pool else { return Ok(()) };
            self.write(&pool.buffer, data)
        }
    }

    unsafe fn write(&self, buffer: &ID3D11Buffer, data: &[u8]) -> Win<()> {
        unsafe {
            let mut place = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut place))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), place.pData.cast(), data.len());
            self.context.Unmap(buffer, 0);
            Ok(())
        }
    }

    unsafe fn numbers(&self, rows: &Rows) {
        let data = unsafe { std::slice::from_raw_parts(rows.as_ptr().cast::<u8>(), size_of::<Rows>()) };
        let _ = unsafe { self.write(&self.rows, data) };
    }

    unsafe fn run(&self, program: &Program) {
        unsafe {
            self.context.VSSetShader(&program.vertex, None);
            self.context.PSSetShader(&program.pixel, None);
        }
    }

    unsafe fn draw_into(&self, target: &Target) {
        unsafe {
            self.context.OMSetRenderTargets(Some(&[Some(target.draw.clone())]), None);
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: target.size[0] as f32, Height: target.size[1] as f32, MaxDepth: 1., ..Default::default() }]));
        }
    }

    unsafe fn scissor(&self, clip: Clip) {
        unsafe { self.context.RSSetScissorRects(Some(&[RECT { left: clip[0], top: clip[1], right: clip[2], bottom: clip[3] }])) };
    }

    fn prepare(&mut self, level: usize) -> Win<()> {
        while self.targets.len() <= level {
            let shift = self.targets.len() as u32 + 1;
            let size = self.size.map(|v| (v >> shift).max(1));
            let about = D3D11_TEXTURE2D_DESC { BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, ..describe(size) };
            let mut texture = None;
            unsafe { self.device.CreateTexture2D(&about, None, Some(&mut texture))? };
            let target = self.view(&texture.unwrap(), size)?;
            self.targets.push(target);
        }
        Ok(())
    }

    unsafe fn pass(&self, from: &Target, to: &Target, up: bool, spread: f32) {
        unsafe {
            // A picture cannot be read and written at once, so let go of it first.
            self.context.PSSetShaderResources(0, Some(&[None, None]));
            self.draw_into(to);
            self.context.PSSetShaderResources(0, Some(&[Some(from.read.clone())]));
            let mut rows: Rows = Default::default();
            rows[3] = [0.5 * spread / from.size[0] as f32, 0.5 * spread / from.size[1] as f32, up as u8 as f32, 0.];
            self.numbers(&rows);
            self.context.Draw(3, 0);
        }
    }
}

fn describe(size: [u32; 2]) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size[0],
        Height: size[1],
        MipLevels: 1,
        ArraySize: 1,
        Format: FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    }
}

fn texture(device: &ID3D11Device, size: [usize; 2], rgba: &[u8]) -> Win<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
    let data = D3D11_SUBRESOURCE_DATA { pSysMem: rgba.as_ptr().cast(), SysMemPitch: size[0] as u32 * 4, SysMemSlicePitch: 0 };
    let (mut texture, mut view) = (None, None);
    unsafe {
        device.CreateTexture2D(&describe(size.map(|v| v as u32)), Some(&data), Some(&mut texture))?;
        let texture = texture.unwrap();
        device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        Ok((texture, view.unwrap()))
    }
}

fn raw<T>(data: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}

impl Backend for Renderer {
    fn begin(&mut self, vertices: &[Vertex], indices: &[u32]) {
        let (mut v, mut i) = (self.vertices.take(), self.indices.take());
        let _ = self.fill(&mut v, raw(vertices), D3D11_BIND_VERTEX_BUFFER);
        let _ = self.fill(&mut i, raw(indices), D3D11_BIND_INDEX_BUFFER);
        (self.vertices, self.indices) = (v, i);
        let Some(window) = &self.window else { return };
        unsafe {
            let context = &self.context;
            self.draw_into(window);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.RSSetState(&self.clipped);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.IASetInputLayout(&self.layout);
            let numbers = [Some(self.rows.clone())];
            context.VSSetConstantBuffers(0, Some(&numbers));
            context.PSSetConstantBuffers(0, Some(&numbers));
            if let (Some(v), Some(i)) = (&self.vertices, &self.indices) {
                let (stride, offset) = (size_of::<Vertex>() as u32, 0);
                context.IASetVertexBuffers(0, 1, Some(&Some(v.buffer.clone())), Some(&stride), Some(&offset));
                context.IASetIndexBuffer(&i.buffer, DXGI_FORMAT_R32_UINT, 0);
            }
            let mut rows: Rows = Default::default();
            rows[0] = self.globals;
            self.numbers(&rows);
            context.PSSetShaderResources(2, Some(&[Some(self.backdrops[0].clone()), Some(self.backdrops[1].clone())]));
        }
    }

    fn mesh(&mut self, texture: TextureId, clip: Clip, indices: Range<u32>, first_vertex: u32) {
        let Some((_, view)) = self.textures.get(&texture) else { return };
        unsafe {
            self.run(&self.mesh);
            self.context.PSSetShaderResources(0, Some(&[Some(view.clone())]));
            self.scissor(clip);
            self.context.DrawIndexed(indices.len() as u32, indices.start, first_vertex as i32);
        }
    }

    fn effect(&mut self, rows: &Rows, clip: Clip) {
        unsafe {
            self.run(&self.effect);
            self.context.PSSetShaderResources(1, Some(&[self.targets.first().map(|t| t.read.clone())]));
            self.scissor(clip);
            self.numbers(rows);
            self.context.Draw(6, 0);
        }
    }

    fn capture(&mut self, steps: usize, spread: f32) {
        let steps = steps.min(LEVELS - 1);
        if self.prepare(steps).is_err() {
            return;
        }
        let Some(window) = &self.window else { return };
        unsafe {
            self.context.OMSetBlendState(None, None, u32::MAX);
            self.context.RSSetState(&self.free);
            self.run(&self.blur);
            // Without a spread this is a plain copy at half the size.
            self.pass(window, &self.targets[0], false, 0.);
            for level in 0..steps {
                self.pass(&self.targets[level], &self.targets[level + 1], false, 2. * spread);
            }
            for level in (0..steps).rev() {
                self.pass(&self.targets[level + 1], &self.targets[level], true, spread);
            }
            self.context.PSSetShaderResources(0, Some(&[None, None]));
            self.draw_into(window);
            self.context.OMSetBlendState(&self.blend, None, u32::MAX);
            self.context.RSSetState(&self.clipped);
        }
    }
}
