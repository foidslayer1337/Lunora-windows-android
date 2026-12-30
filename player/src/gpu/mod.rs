//! Drawing. The interface comes from egui as triangles, the glass is drawn by one shader on top of a blurred copy
//! of everything painted before it.
use std::ops::Range;

use egui::epaint::{ClippedPrimitive, ImageDelta, Primitive, Vertex};
use egui::{Rect, TextureId};

#[cfg(windows)]
mod dx;
#[cfg(windows)]
pub use dx::Screen;
#[cfg(not(windows))]
mod gl;
#[cfg(not(windows))]
pub use gl::Screen;

/// A piece of glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// A lens bends what is behind it. A film only adds light and is cheaper.
    pub lens: bool,
    pub radius: f32,
    pub bend: f32,
    pub magnify: f32,
    pub tint: [f32; 4],
    pub film: f32,
    pub rim: f32,
    pub glow: f32,
    pub shadow: f32,
    pub opacity: f32,
    /// Copy and blur the picture painted so far before drawing. 0 is sharp, 1 is the strongest blur.
    pub capture: Option<f32>,
}

impl Default for Pane {
    fn default() -> Self {
        Pane {
            lens: false,
            radius: 24.,
            bend: 1.,
            magnify: 0.,
            tint: [0.; 4],
            film: 0.07,
            rim: 0.45,
            glow: 0.05,
            shadow: 0.,
            opacity: 1.,
            capture: None,
        }
    }
}

/// What a paint callback of this program can hold.
pub enum Effect {
    Backdrop,
    /// Backdrop that covers the content more and more towards the lower edge.
    Fade(f32),
    Pane(Pane),
}

impl Effect {
    pub fn shape(self, rect: Rect) -> egui::Shape {
        egui::Shape::Callback(egui::epaint::PaintCallback { rect, callback: std::sync::Arc::new(self) })
    }
}

#[derive(Clone, Copy, Default)]
pub struct Globals {
    pub scale: f32,
    pub mono: f32,
    /// Points.
    pub pointer: [f32; 2],
    pub follow: f32,
    /// Share of the new backdrop while it fades in.
    pub fresh: f32,
    pub pulse: f32,
}

/// What became of a picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shown {
    Yes,
    /// Nobody can see the window now. Only Windows tells.
    #[cfg_attr(not(windows), allow(dead_code))]
    Hidden,
    /// The graphics card was reset. The screen has to be made again.
    Lost,
}

/// Each backend gives the shared file its own way to reach the numbers.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn shader_body() -> String {
    let body = include_str!("../../shaders/glass.fx").to_owned();
    (0..5).fold(body, |s, i| s.replace(&format!("G[{i}]"), &format!("G({i})")).replace(&format!("P[{i}]"), &format!("P({i})")))
}

/// Rows of numbers for the shader, see glass.fx.
pub(crate) type Rows = [[f32; 4]; 8];

/// Pixels: left, top, right, bottom.
pub(crate) type Clip = [i32; 4];

pub(crate) trait Backend {
    fn begin(&mut self, vertices: &[Vertex], indices: &[u32]);
    fn mesh(&mut self, texture: TextureId, clip: Clip, indices: Range<u32>, first_vertex: u32);
    fn effect(&mut self, rows: &Rows, clip: Clip);
    /// Blur in this many halvings, each `spread` wide.
    fn capture(&mut self, steps: usize, spread: f32);
}

#[derive(Default)]
pub(crate) struct Batch {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Batch {
    /// Turn egui primitives into calls for the graphics card.
    pub fn draw(&mut self, gpu: &mut impl Backend, primitives: &[ClippedPrimitive], globals: &Globals, size: [u32; 2]) {
        self.vertices.clear();
        self.indices.clear();
        for item in primitives {
            if let Primitive::Mesh(mesh) = &item.primitive {
                self.vertices.extend_from_slice(&mesh.vertices);
                self.indices.extend_from_slice(&mesh.indices);
            }
        }
        gpu.begin(&self.vertices, &self.indices);
        // A single large frame, like a long menu, should not keep its memory.
        if self.vertices.capacity() > 65536 && self.vertices.len() < 16384 {
            self.vertices.shrink_to(16384);
            self.indices.shrink_to(32768);
        }
        let scale = globals.scale;
        let screen = [size[0] as f32, size[1] as f32];
        let mut rows: Rows = Default::default();
        rows[0] = [screen[0], screen[1], scale, globals.mono];
        rows[1] = [globals.pointer[0] * scale, globals.pointer[1] * scale, globals.follow, 0.];
        rows[2] = [globals.fresh, globals.pulse, 0., 0.];
        let (mut vertex, mut index) = (0, 0);
        for item in primitives {
            let edge = |v: f32, limit: u32| (v * scale).round().clamp(0., limit as f32) as i32;
            let r = item.clip_rect;
            let clip = [edge(r.min.x, size[0]), edge(r.min.y, size[1]), edge(r.max.x, size[0]), edge(r.max.y, size[1])];
            let visible = clip[0] < clip[2] && clip[1] < clip[3];
            match &item.primitive {
                Primitive::Mesh(mesh) => {
                    let count = mesh.indices.len() as u32;
                    if visible && count > 0 {
                        gpu.mesh(mesh.texture_id, clip, index..index + count, vertex);
                    }
                    index += count;
                    vertex += mesh.vertices.len() as u32;
                }
                Primitive::Callback(call) if visible => {
                    let Some(effect) = call.callback.downcast_ref::<Effect>() else { continue };
                    let (centre, half) = (call.rect.center() * scale, call.rect.size() * scale / 2.);
                    rows[3] = [centre.x, centre.y, half.x, half.y];
                    match effect {
                        Effect::Backdrop => rows[4] = [2., 0., 0., 0.],
                        Effect::Fade(strength) => {
                            rows[4] = [3., 0., 0., 0.];
                            rows[6] = [0., 0., 0., *strength];
                        }
                        Effect::Pane(pane) => {
                            if let Some(blur) = pane.capture.filter(|_| pane.lens) {
                                // Every halving doubles the reach, the spread covers what is between.
                                let reach = blur.clamp(0., 1.) * 3.6 + (scale.max(1.)).log2() * blur.min(1.);
                                let steps = reach.ceil() as usize;
                                gpu.capture(steps, if steps == 0 { 0. } else { 0.55 + 0.65 * (reach - (steps - 1) as f32) });
                            }
                            let radius = (pane.radius * scale).min(half.x).min(half.y);
                            rows[4] = [if pane.lens { 0. } else { 1. }, radius, pane.bend, 0.];
                            rows[5] = pane.tint;
                            rows[6] = [pane.film, pane.rim, pane.shadow, pane.opacity];
                            rows[7] = [pane.glow, pane.magnify, 0., 0.];
                        }
                    }
                    // The shadow reaches past the shape. The clip still limits it.
                    if let Effect::Pane(pane) = effect
                        && pane.opacity <= 0.
                    {
                        continue;
                    }
                    gpu.effect(&rows, clip);
                }
                _ => {}
            }
        }
    }
}

/// Copy the part of the picture into tightly packed bytes.
pub(crate) fn pixels(delta: &ImageDelta) -> ([usize; 2], &[u8]) {
    let egui::ImageData::Color(image) = &delta.image;
    let pixels = image.pixels();
    let bytes = unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), size_of_val(pixels)) };
    (image.resolution(), bytes)
}
