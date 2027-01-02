use std::collections::HashMap;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::ops::Range;

use egui::TextureId;
use egui::epaint::{ClippedPrimitive, Vertex, textures::TexturesDelta};
use glow::HasContext;
use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, Version};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SwapInterval, WindowSurface};
use glutin_winit::{DisplayBuilder, GlWindow};
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::{Window, WindowAttributes};

use super::{Backend, Batch, Clip, Globals, Rows, Shown, pixels, shader_body};

use crate::language::tr;

const LEVELS: usize = 6;

struct Target {
    texture: glow::Texture,
    frame: glow::Framebuffer,
    size: [i32; 2],
}

struct Program {
    id: glow::Program,
    rows: Option<glow::UniformLocation>,
}

struct Renderer {
    gl: glow::Context,
    mesh: Program,
    effect: Program,
    blur: Program,
    vertex_array: glow::VertexArray,
    empty_array: glow::VertexArray,
    vertices: glow::Buffer,
    indices: glow::Buffer,
    textures: HashMap<TextureId, glow::Texture>,
    backdrops: [glow::Texture; 2],
    /// Half of the window, a quarter and so on. The first one holds the finished blur.
    targets: Vec<Target>,
    size: [u32; 2],
    globals: [f32; 4],
}

/// A window with an OpenGL picture in it.
pub struct Screen {
    renderer: Renderer,
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    batch: Batch,
}

const PRELUDE: &str = "
precision highp float;
precision highp int;
#define float2 vec2
#define float3 vec3
#define float4 vec4
#define lerp mix
#define frac fract
#define saturate(x) clamp(x, 0.0, 1.0)
";

const VERTEX: &str = "
uniform vec4 R[8];
layout(location = 0) in vec2 position;
layout(location = 1) in vec2 uv;
layout(location = 2) in vec4 colour;
out vec2 v_uv;
out vec4 v_colour;
void main() {
    v_uv = uv;
    v_colour = colour;
    vec2 at = position * R[0].z / R[0].xy;
    gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}";

const VERTEX_EFFECT: &str = "
uniform vec4 R[8];
void main() {
    vec2 corner = vec2(gl_VertexID == 1 || gl_VertexID > 2 && gl_VertexID != 4 ? 1.0 : -1.0, gl_VertexID == 2 || gl_VertexID > 3 ? 1.0 : -1.0);
    float margin = R[6].z > 0.0 && R[4].x < 1.5 ? 40.0 * R[0].z : 1.0;
    vec2 at = (R[3].xy + corner * (R[3].zw + margin)) / R[0].xy;
    gl_Position = vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}";

const VERTEX_BLUR: &str = "
out vec2 v_uv;
void main() {
    v_uv = vec2(gl_VertexID == 1 ? 2.0 : 0.0, gl_VertexID == 2 ? 2.0 : 0.0);
    gl_Position = vec4(v_uv * 2.0 - 1.0, 0.0, 1.0);
}";

const FRAGMENT: &str = "
uniform vec4 R[8];
uniform sampler2D t_first;
uniform sampler2D t_scene;
uniform sampler2D t_from;
uniform sampler2D t_to;
#define G(i) R[i]
#define P(i) R[3 + i]
#define IMAGE(uv) texture(t_first, uv)
#define SCENE(uv) texture(t_scene, vec2((uv).x, 1.0 - (uv).y))
#define FROM(uv) texture(t_from, uv).rgb
#define TO(uv) texture(t_to, uv).rgb
in vec2 v_uv;
in vec4 v_colour;
layout(location = 0) out vec4 result;
";

impl Screen {
    pub fn new(event_loop: &ActiveEventLoop, attributes: WindowAttributes) -> Result<(Window, Screen), String> {
        let fail = |e: &dyn std::fmt::Display| trf!("Nie można uruchomić grafiki: {e}", "Could not start the graphics: {e}");
        let template = ConfigTemplateBuilder::new().with_depth_size(0).with_stencil_size(0);
        let (window, config) = DisplayBuilder::new()
            .with_window_attributes(Some(attributes))
            .build(event_loop, template, |configs| {
                configs.min_by_key(|c| (c.num_samples(), !c.hardware_accelerated(), c.srgb_capable(), c.alpha_size())).expect("OpenGL config")
            })
            .map_err(|e| fail(&e))?;
        let window = window.ok_or(tr("Nie można otworzyć okna.", "Could not open the window."))?;
        let display = config.display();
        let handle = window.window_handle().map_err(|e| fail(&e))?.as_raw();
        let versions = [ContextApi::OpenGl(Some(Version::new(3, 3))), ContextApi::Gles(Some(Version::new(3, 0)))];
        let context = versions
            .into_iter()
            .find_map(|api| unsafe { display.create_context(&config, &ContextAttributesBuilder::new().with_context_api(api).build(Some(handle))).ok() })
            .ok_or(tr("Karta graficzna nie obsługuje OpenGL 3.3.", "The graphics card does not support OpenGL 3.3."))?;
        let surface = unsafe {
            let attributes = window.build_surface_attributes(Default::default()).map_err(|e| fail(&e))?;
            display.create_window_surface(&config, &attributes).map_err(|e| fail(&e))?
        };
        let context = context.make_current(&surface).map_err(|e| fail(&e))?;
        let _ = surface.set_swap_interval(&context, SwapInterval::Wait(NonZeroU32::MIN));
        let gl = unsafe { glow::Context::from_loader_function(|name| display.get_proc_address(&CString::new(name).unwrap_or_default())) };
        let renderer = unsafe { Renderer::new(gl)? };
        let size = window.inner_size();
        let mut screen = Screen { renderer, surface, context, batch: Batch::default() };
        screen.resize([size.width, size.height]);
        Ok((window, screen))
    }

    pub fn max_texture_side(&self) -> usize {
        unsafe { self.renderer.gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) as usize }
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        if size[0] > 0 && size[1] > 0 && size != self.renderer.size {
            self.surface.resize(&self.context, NonZeroU32::new(size[0]).unwrap(), NonZeroU32::new(size[1]).unwrap());
            self.renderer.size = size;
            unsafe { self.renderer.drop_targets() };
        }
    }

    pub fn textures(&mut self, delta: &TexturesDelta) {
        for (id, images) in &delta.set {
            for image in images {
                unsafe { self.renderer.upload(*id, image) };
            }
        }
    }

    pub fn free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            if let Some(texture) = self.renderer.textures.remove(id) {
                unsafe { self.renderer.gl.delete_texture(texture) };
            }
        }
    }

    /// The new picture behind the glass. The previous one stays for the transition.
    pub fn set_backdrop(&mut self, size: [usize; 2], rgba: &[u8]) {
        self.renderer.backdrops.swap(0, 1);
        unsafe { self.renderer.fill(self.renderer.backdrops[1], size, rgba) };
    }

    pub fn paint(&mut self, primitives: &[ClippedPrimitive], globals: &Globals) -> Shown {
        self.renderer.globals = [self.renderer.size[0] as f32, self.renderer.size[1] as f32, globals.scale, globals.mono];
        let size = self.renderer.size;
        self.batch.draw(&mut self.renderer, primitives, globals, size);
        if self.surface.swap_buffers(&self.context).is_ok() { Shown::Yes } else { Shown::Lost }
    }

    /// A hidden window does not need its working pictures.
    pub fn rest(&mut self) {
        unsafe { self.renderer.drop_targets() };
    }

}

impl Renderer {
    unsafe fn new(gl: glow::Context) -> Result<Renderer, String> {
        unsafe {
            let header = if gl.version().is_embedded { "#version 300 es\n" } else { "#version 330\n" };
            let body = shader_body();
            let program = |vertex: &str, main: &str| -> Result<Program, String> {
                let id = gl.create_program()?;
                let shared = format!("{header}{PRELUDE}");
                for (kind, source) in [(glow::VERTEX_SHADER, format!("{shared}{vertex}")), (glow::FRAGMENT_SHADER, format!("{shared}{FRAGMENT}{body}{main}"))] {
                    let shader = gl.create_shader(kind)?;
                    gl.shader_source(shader, &source);
                    gl.compile_shader(shader);
                    if !gl.get_shader_compile_status(shader) {
                        return Err(gl.get_shader_info_log(shader));
                    }
                    gl.attach_shader(id, shader);
                    gl.delete_shader(shader);
                }
                gl.link_program(id);
                if !gl.get_program_link_status(id) {
                    return Err(gl.get_program_info_log(id));
                }
                gl.use_program(Some(id));
                for (unit, name) in ["t_first", "t_scene", "t_from", "t_to"].into_iter().enumerate() {
                    gl.uniform_1_i32(gl.get_uniform_location(id, name).as_ref(), unit as i32);
                }
                Ok(Program { id, rows: gl.get_uniform_location(id, "R") })
            };
            let effect_vertex = format!("out vec2 v_uv;\nout vec4 v_colour;{VERTEX_EFFECT}").replace("void main() {", "void main() {\n    v_uv = vec2(0.0);\n    v_colour = vec4(0.0);");
            let blur_vertex = VERTEX_BLUR.replace("out vec2 v_uv;", "out vec2 v_uv;\nout vec4 v_colour;").replace("void main() {", "void main() {\n    v_colour = vec4(0.0);");
            let mesh = program(VERTEX, "void main() { vec4 c = IMAGE(v_uv) * v_colour; result = vec4(finish(c.rgb), c.a); }")?;
            let effect = program(&effect_vertex, "void main() { result = effect(vec2(gl_FragCoord.x, R[0].y - gl_FragCoord.y)); }")?;
            let blur = program(&blur_vertex, "void main() { result = blur(v_uv); }")?;
            let (vertex_array, empty_array) = (gl.create_vertex_array()?, gl.create_vertex_array()?);
            let (vertices, indices) = (gl.create_buffer()?, gl.create_buffer()?);
            gl.bind_vertex_array(Some(vertex_array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            let stride = size_of::<Vertex>() as i32;
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
            gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, stride, 16);
            (0..3).for_each(|i| gl.enable_vertex_attrib_array(i));
            gl.bind_vertex_array(None);
            let backdrops = [gl.create_texture()?, gl.create_texture()?];
            let renderer = Renderer {
                gl,
                mesh,
                effect,
                blur,
                vertex_array,
                empty_array,
                vertices,
                indices,
                textures: HashMap::new(),
                backdrops,
                targets: vec![],
                size: [0, 0],
                globals: [1.; 4],
            };
            backdrops.iter().for_each(|b| renderer.fill(*b, [1, 1], &[9, 14, 21, 255]));
            Ok(renderer)
        }
    }

    unsafe fn fill(&self, texture: glow::Texture, size: [usize; 2], rgba: &[u8]) {
        unsafe {
            let gl = &self.gl;
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            self.smooth();
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let data = glow::PixelUnpackData::Slice(Some(rgba));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0] as i32, size[1] as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, data);
        }
    }

    unsafe fn smooth(&self) {
        unsafe {
            for (key, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                self.gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
            }
        }
    }

    unsafe fn upload(&mut self, id: TextureId, delta: &egui::epaint::ImageDelta) {
        unsafe {
            let (size, bytes) = pixels(delta);
            match delta.pos {
                Some([x, y]) => {
                    let Some(texture) = self.textures.get(&id) else { return };
                    self.gl.active_texture(glow::TEXTURE0);
                    self.gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
                    self.gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                    let data = glow::PixelUnpackData::Slice(Some(bytes));
                    self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x as i32, y as i32, size[0] as i32, size[1] as i32, glow::RGBA, glow::UNSIGNED_BYTE, data);
                }
                None => {
                    let texture = match self.textures.get(&id) {
                        Some(texture) => *texture,
                        None => {
                            let Ok(texture) = self.gl.create_texture() else { return };
                            self.textures.insert(id, texture);
                            texture
                        }
                    };
                    self.fill(texture, size, bytes);
                }
            }
        }
    }

    unsafe fn drop_targets(&mut self) {
        for target in self.targets.drain(..) {
            unsafe {
                self.gl.delete_framebuffer(target.frame);
                self.gl.delete_texture(target.texture);
            }
        }
    }

    unsafe fn target(&mut self, level: usize) -> [i32; 2] {
        unsafe {
            while self.targets.len() <= level {
                let shift = self.targets.len() as u32 + 1;
                let size = self.size.map(|v| (v >> shift).max(1) as i32);
                let (Ok(texture), Ok(frame)) = (self.gl.create_texture(), self.gl.create_framebuffer()) else { break };
                self.gl.active_texture(glow::TEXTURE0);
                self.gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                self.smooth();
                let none = glow::PixelUnpackData::Slice(None);
                self.gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0], size[1], 0, glow::RGBA, glow::UNSIGNED_BYTE, none);
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
                self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
                self.targets.push(Target { texture, frame, size });
            }
            self.targets.get(level).map_or([1, 1], |t| t.size)
        }
    }

    unsafe fn pass(&mut self, from: usize, to: usize, up: bool, spread: f32) {
        unsafe {
            let (source, goal) = (self.target(from), self.target(to));
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.targets[to].frame));
            self.gl.viewport(0, 0, goal[0], goal[1]);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(self.targets[from].texture));
            let mut rows: Rows = Default::default();
            rows[3] = [0.5 * spread / source[0] as f32, 0.5 * spread / source[1] as f32, up as u8 as f32, 0.];
            self.gl.uniform_4_f32_slice(self.blur.rows.as_ref(), rows.as_flattened());
            self.gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    unsafe fn scissor(&self, clip: Clip) {
        unsafe { self.gl.scissor(clip[0], self.size[1] as i32 - clip[3], clip[2] - clip[0], clip[3] - clip[1]) }
    }
}

impl Backend for Renderer {
    fn begin(&mut self, vertices: &[Vertex], indices: &[u32]) {
        unsafe {
            let gl = &self.gl;
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, self.size[0] as i32, self.size[1] as i32);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            if !gl.version().is_embedded {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.enable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, std::slice::from_raw_parts(vertices.as_ptr().cast(), size_of_val(vertices)), glow::STREAM_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, std::slice::from_raw_parts(indices.as_ptr().cast(), size_of_val(indices)), glow::STREAM_DRAW);
            gl.use_program(Some(self.mesh.id));
            let mut rows: Rows = Default::default();
            rows[0] = self.globals;
            gl.uniform_4_f32_slice(self.mesh.rows.as_ref(), rows.as_flattened());
        }
    }

    fn mesh(&mut self, texture: TextureId, clip: Clip, indices: Range<u32>, first_vertex: u32) {
        let Some(texture) = self.textures.get(&texture) else { return };
        unsafe {
            let gl = &self.gl;
            gl.use_program(Some(self.mesh.id));
            gl.bind_vertex_array(Some(self.vertex_array));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
            self.scissor(clip);
            // OpenGL ES 3.0 has no base vertex, so the attributes move instead.
            let (stride, start) = (size_of::<Vertex>() as i32, first_vertex as i32 * size_of::<Vertex>() as i32);
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, start);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, start + 8);
            gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, stride, start + 16);
            gl.draw_elements(glow::TRIANGLES, indices.len() as i32, glow::UNSIGNED_INT, indices.start as i32 * 4);
        }
    }

    fn effect(&mut self, rows: &Rows, clip: Clip) {
        unsafe {
            let gl = &self.gl;
            gl.use_program(Some(self.effect.id));
            gl.bind_vertex_array(Some(self.empty_array));
            for (unit, texture) in [self.targets.first().map(|t| t.texture), Some(self.backdrops[0]), Some(self.backdrops[1])].into_iter().enumerate() {
                gl.active_texture(glow::TEXTURE1 + unit as u32);
                gl.bind_texture(glow::TEXTURE_2D, texture);
            }
            self.scissor(clip);
            gl.uniform_4_f32_slice(self.effect.rows.as_ref(), rows.as_flattened());
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
        }
    }

    fn capture(&mut self, steps: usize, spread: f32) {
        let steps = steps.min(LEVELS - 1);
        unsafe {
            self.target(steps);
            let half = self.target(0);
            let gl = &self.gl;
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            // The scene shader input must not be bound while it is written.
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.targets[0].frame));
            gl.blit_framebuffer(0, 0, self.size[0] as i32, self.size[1] as i32, 0, 0, half[0], half[1], glow::COLOR_BUFFER_BIT, glow::LINEAR);
            gl.use_program(Some(self.blur.id));
            gl.bind_vertex_array(Some(self.empty_array));
            for level in 0..steps {
                self.pass(level, level + 1, false, 2. * spread);
            }
            for level in (0..steps).rev() {
                self.pass(level + 1, level, true, spread);
            }
            let gl = &self.gl;
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, self.size[0] as i32, self.size[1] as i32);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
        }
    }
}
