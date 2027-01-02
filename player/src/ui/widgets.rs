//! Glass controls. Each one is painted by hand on top of egui's input handling.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use egui::epaint::{ColorMode, PathShape, PathStroke, RectShape};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontFamily, FontId, Galley, Id, Key, Painter, Pos2, Rect, Response, Sense, Stroke, TextEdit, TextureHandle, Ui, Vec2, WidgetInfo,
    Role, pos2, vec2,
};

use crate::glass::shade;
use crate::gpu::{Effect, Pane};
use crate::language::tr;
use crate::library::Look;

pub const INK: Color32 = Color32::from_rgb(245, 249, 251);
pub const MUTED: Color32 = Color32::from_rgba_premultiplied(161, 169, 175, 180);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(38, 38, 38, 38);
pub const WARM: Color32 = Color32::from_rgb(255, 176, 145);

/// Colours that follow the settings.
#[derive(Clone, Copy)]
pub struct Skin {
    pub mint: Color32,
    /// Text on a filled button.
    pub deep: Color32,
    /// A switch that is on.
    pub on: Color32,
    /// 0 is clear glass, 1 is frosted.
    pub frost: f32,
}

impl Skin {
    pub fn new(look: &Look) -> Skin {
        let hue = look.accent as f64;
        if look.mono {
            let grey = |v| Color32::from_gray(v);
            return Skin { mint: grey(246), deep: grey(12), on: grey(176), frost: look.glass as f32 / 100. };
        }
        Skin { mint: shade(hue, 1., 0.87), deep: shade(hue, 0.55, 0.1), on: shade(hue, 0.6, 0.6), frost: look.glass as f32 / 100. }
    }
    pub fn of(ctx: &Context) -> Skin {
        ctx.data(|d| d.get_temp(Id::NULL)).unwrap_or(Skin::new(&Look::default()))
    }
    pub fn wear(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::NULL, self));
    }
    /// A floating piece of glass that bends what is under it.
    pub fn lens(&self, radius: f32) -> Pane {
        Pane {
            lens: true,
            radius,
            bend: 1.5,
            tint: [0.03, 0.055, 0.085, 0.16 + 0.46 * self.frost],
            film: 0.035 + 0.075 * self.frost,
            rim: 0.78,
            glow: 0.10,
            shadow: 0.42,
            ..Default::default()
        }
    }
    pub fn blur(&self) -> f32 {
        0.10 + 0.90 * self.frost
    }
    pub fn card(&self, radius: f32) -> Pane {
        Pane { radius, film: 0.045 + 0.05 * self.frost, rim: 0.34, glow: 0.05, ..Default::default() }
    }
}

pub fn rgba(c: Color32, alpha: f32) -> [f32; 4] {
    [c.r() as f32 / 255., c.g() as f32 / 255., c.b() as f32 / 255., alpha]
}

pub fn pane(ui: &Ui, rect: Rect, mut pane: Pane) {
    pane.opacity *= ui.opacity();
    if pane.opacity > 0.004 && ui.is_rect_visible(rect.expand(40.)) {
        ui.painter().add(Effect::Pane(pane).shape(rect));
    }
}

// Motion

/// A value that moves like something with weight. Repaints only until it rests.
pub fn spring(ctx: &Context, id: Id, target: f32, speed: f32, damping: f32) -> (f32, f32) {
    let rest = target.abs().max(1.) * 0.0015;
    let (mut at, mut velocity) = ctx.data(|d| d.get_temp::<(f32, f32)>(id)).unwrap_or((target, 0.));
    if (at - target).abs() > rest || velocity.abs() > rest * speed {
        let dt = ctx.input(|i| i.stable_dt).min(0.034);
        for _ in 0..4 {
            let step = dt / 4.;
            velocity += (speed * speed * (target - at) - 2. * damping * speed * velocity) * step;
            at += velocity * step;
        }
        ctx.request_repaint();
    } else {
        (at, velocity) = (target, 0.);
    }
    ctx.data_mut(|d| d.insert_temp(id, (at, velocity)));
    (at, velocity)
}

pub fn ease(ctx: &Context, id: Id, on: bool) -> f32 {
    spring(ctx, id, on as u8 as f32, 26., 1.).0.clamp(0., 1.)
}

struct Touch {
    hover: f32,
    press: f32,
}

fn touch(ui: &Ui, response: &Response) -> Touch {
    let ctx = ui.ctx();
    let down = response.is_pointer_button_down_on() && response.enabled();
    Touch {
        hover: ease(ctx, response.id.with("hover"), response.hovered() && response.enabled() || response.has_focus()),
        // Lets go with a small bounce.
        press: spring(ctx, response.id.with("press"), down as u8 as f32, if down { 40. } else { 24. }, if down { 1. } else { 0.42 }).0,
    }
}

fn squish(rect: Rect, press: f32) -> Rect {
    let by = (rect.height() * 0.05).min(3.) * press;
    rect.shrink2(vec2(by, by))
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.5), radius + 1.5, Stroke::new(1.5, Skin::of(ui.ctx()).mint), egui::StrokeKind::Outside);
    }
}

// Text

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Plain,
    Semi,
    Bold,
}

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Plain => FontFamily::Proportional,
        Weight::Semi => FontFamily::Name("semi".into()),
        Weight::Bold => FontFamily::Name("bold".into()),
    };
    FontId::new(size, family)
}

thread_local! {
    /// Letters outside of the Latin alphabets seen so far, and those nobody checked yet.
    static LETTERS: RefCell<(HashSet<char>, Vec<char>)> = RefCell::default();
}

pub fn new_letters() -> Vec<char> {
    LETTERS.with_borrow_mut(|l| std::mem::take(&mut l.1))
}

fn watch(text: &str) {
    for c in text.chars().filter(|c| *c as u32 > 0x24F && !c.is_whitespace()) {
        LETTERS.with_borrow_mut(|(seen, new)| {
            if seen.insert(c) {
                new.push(c);
            }
        });
    }
}

pub fn layout(ctx: &Context, text: &str, font: FontId, colour: Color32, width: f32, rows: usize) -> Arc<Galley> {
    watch(text);
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat { font_id: font, color: colour, ..Default::default() });
    job.wrap = TextWrapping { max_width: width.max(1.), max_rows: rows, break_anywhere: rows == 1, ..Default::default() };
    if rows == 1 {
        job.break_on_newline = false;
    }
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// One line of text, cut with an ellipsis. Returns its size.
pub fn line(ui: &Ui, at: Pos2, align: Align2, text: &str, font: FontId, colour: Color32, width: f32) -> Vec2 {
    let galley = layout(ui.ctx(), text, font, colour, width, 1);
    let rect = align.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, colour);
    rect.size()
}

pub fn words(ui: &mut Ui, text: &str, size: f32, weight: Weight, colour: Color32) -> Response {
    let galley = layout(ui.ctx(), text, font(size, weight), colour, ui.available_width(), usize::MAX);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, colour);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    response
}

pub fn heading(ui: &mut Ui, text: &str) -> Response {
    words(ui, text, 30., Weight::Bold, INK)
}
pub fn title(ui: &mut Ui, text: &str) -> Response {
    words(ui, text, 20., Weight::Semi, INK)
}
pub fn note(ui: &mut Ui, text: &str) -> Response {
    words(ui, text, 12.5, Weight::Plain, MUTED)
}

/// Name a control for screen readers and for the tests.
pub fn name(ui: &Ui, response: &Response, kind: Role, author: &str, text: &str) {
    // Something to press that does not listen to clicks is switched off. Screen readers have to know.
    let enabled = response.enabled() && (kind != Role::Button || response.sense.senses_click());
    response.widget_info(|| WidgetInfo::labeled(kind, enabled, text));
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_author_id(author));
}

// Icons

pub mod icon {
    pub const PLAY: &str = "M 5,2 L 18,10 L 5,18 Z";
    pub const PAUSE: &str = "M 4,2 H 8 V 18 H 4 Z M 12,2 H 16 V 18 H 12 Z";
    pub const NEXT: &str = "M 3,3 L 13,10 L 3,17 Z M 15,3 H 17 V 17 H 15 Z";
    pub const PREV: &str = "M 17,3 L 7,10 L 17,17 Z M 3,3 H 5 V 17 H 3 Z";
    pub const MORE: &str = "M 2,10 A 1.5,1.5 0 1 1 5,10 A 1.5,1.5 0 1 1 2,10 Z M 9,10 A 1.5,1.5 0 1 1 12,10 A 1.5,1.5 0 1 1 9,10 Z M 16,10 A 1.5,1.5 0 1 1 19,10 A 1.5,1.5 0 1 1 16,10 Z";
    pub const SEARCH: &str = "M 14.5,8 A 6.5,6.5 0 1 1 1.5,8 A 6.5,6.5 0 1 1 14.5,8 M 12.8,12.7 L 19,19";
    pub const LIBRARY: &str = "M 3,3 V 18 M 8,3 V 18 M 12,4 L 17,18";
    pub const PLAYER: &str = "M 2,8 V 12 M 6.5,4 V 16 M 11,1 V 19 M 15.5,5 V 15 M 20,8 V 12";
    pub const FILES: &str = "M 1,16 V 4 Q 1,3 3,3 H 8 L 10,6 H 18 Q 19,6 19,8 V 16 Q 19,18 17,18 H 3 Q 1,18 1,16 Z";
    pub const VOLUME: &str = "M 1,8 H 5 L 10,4 V 16 L 5,12 H 1 Z M 13,7 Q 16,10 13,13 M 16,4 Q 22,10 16,16";
    pub const SILENT: &str = "M 1,8 H 5 L 10,4 V 16 L 5,12 H 1 Z M 14,7 L 20,13 M 20,7 L 14,13";
    pub const DISC: &str = "M19,10 A9,9 0 1 1 1,10 A9,9 0 1 1 19,10 Z M12,10 A2,2 0 1 1 8,10 A2,2 0 1 1 12,10 Z";
    pub const BACK: &str = "M 13,3 L 6,10 L 13,17";
    pub const PLUS: &str = "M 10,2 V 18 M 2,10 H 18";
    pub const FULL: &str = "M 12,2 H 18 V 8 M 18,2 L 11.5,8.5 M 8,18 H 2 V 12 M 2,18 L 8.5,11.5";
    pub const SETTINGS: &str = "M 2,5 H 9 M 15,5 H 18 M 15,5 A 3,3 0 1 1 9,5 A 3,3 0 1 1 15,5 M 2,15 H 5 M 11,15 H 18 M 11,15 A 3,3 0 1 1 5,15 A 3,3 0 1 1 11,15";
    pub const STATS: &str = "M 2,18 V 12 M 8,18 V 3 M 14,18 V 8 M 20,18 V 1";
}

type Outline = Vec<(Vec<Pos2>, bool)>;

/// Read the small part of the SVG path language that the icons use. Coordinates are absolute.
fn outline(path: &str) -> (Outline, Rect) {
    let mut numbers = String::new();
    let mut parts: Vec<(char, Vec<f32>)> = vec![];
    for c in path.chars().chain([' ']) {
        if c.is_ascii_digit() || c == '.' || c == '-' {
            numbers.push(c);
            continue;
        }
        if let (Ok(n), Some(part)) = (numbers.parse(), parts.last_mut()) {
            part.1.push(n);
        }
        numbers.clear();
        if c.is_ascii_alphabetic() {
            parts.push((c, vec![]));
        }
    }
    let mut out: Outline = vec![];
    let mut at = Pos2::ZERO;
    for (kind, n) in parts {
        if kind == 'M' {
            at = pos2(n[0], n[1]);
            out.push((vec![at], false));
            continue;
        }
        let Some((points, closed)) = out.last_mut() else { continue };
        match kind {
            'L' => points.push(pos2(n[0], n[1])),
            'H' => points.push(pos2(n[0], at.y)),
            'V' => points.push(pos2(at.x, n[0])),
            'Q' => {
                let (c, to) = (pos2(n[0], n[1]), pos2(n[2], n[3]));
                for i in 1..=8 {
                    let t = i as f32 / 8.;
                    points.push(at.lerp(c, t).lerp(c.lerp(to, t), t));
                }
            }
            // Every arc in the icons is half of a circle.
            'A' => {
                let to = pos2(n[5], n[6]);
                let centre = at.lerp(to, 0.5);
                let from = at - centre;
                for i in 1..=20 {
                    let (sin, cos) = (i as f32 / 20. * std::f32::consts::PI).sin_cos();
                    points.push(centre + vec2(from.x * cos - from.y * sin, from.x * sin + from.y * cos));
                }
            }
            'Z' => *closed = true,
            _ => {}
        }
        at = points.last().copied().unwrap_or(at);
    }
    let bounds = out.iter().flat_map(|p| &p.0).fold(Rect::NOTHING, |mut r, p| {
        r.extend_with(*p);
        r
    });
    (out, bounds)
}

thread_local! {
    static OUTLINES: RefCell<HashMap<&'static str, Rc<(Outline, Rect)>>> = RefCell::default();
}

/// Paint an icon that fits a square of this size. `stroke` 0 fills it.
pub fn glyph(painter: &Painter, centre: Pos2, size: f32, path: &'static str, stroke: f32, colour: Color32) {
    if colour.a() == 0 || size < 0.5 {
        return;
    }
    let icon = OUTLINES.with_borrow_mut(|all| all.entry(path).or_insert_with(|| Rc::new(outline(path))).clone());
    let scale = size / icon.1.width().max(icon.1.height());
    for (points, closed) in &icon.0 {
        let mut points: Vec<Pos2> = points.iter().map(|p| centre + (*p - icon.1.center()) * scale).collect();
        if stroke == 0. {
            painter.add(PathShape::convex_polygon(points, colour, Stroke::NONE));
        } else {
            let line = PathStroke::new(stroke, colour);
            if *closed {
                if points.first().zip(points.last()).is_some_and(|(a, b)| a.distance(*b) < 0.1) {
                    points.pop();
                }
                painter.add(PathShape::closed_line(points, line));
            } else {
                // Round ends. A colour with some transparency would show the overlap.
                if colour.a() == 255 {
                    for end in [points[0], points[points.len() - 1]] {
                        painter.circle_filled(end, stroke / 2., colour);
                    }
                }
                painter.add(PathShape::line(points, line));
            }
        }
    }
}

// Pictures

/// A cover with round corners, or the disc while there is none.
pub fn picture(ui: &Ui, rect: Rect, radius: f32, texture: Option<&TextureHandle>, empty: f32) {
    let painter = ui.painter();
    if let Some(texture) = texture {
        let whole = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
        painter.add(RectShape::filled(rect, CornerRadius::same(radius.min(255.) as u8), Color32::WHITE).with_texture(texture.id(), whole));
    } else {
        painter.rect_filled(rect, radius, Color32::from_white_alpha(13));
        glyph(painter, rect.center(), rect.width() * empty, icon::DISC, 1.5, MUTED);
    }
}

// Buttons

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Plain,
    Primary,
    Quiet,
}

pub struct Button<'a> {
    text: &'a str,
    kind: Kind,
    id: &'a str,
    enabled: bool,
    height: f32,
    lead: Option<&'static str>,
}

pub fn button<'a>(text: &'a str, id: &'a str) -> Button<'a> {
    Button { text, kind: Kind::Plain, id, enabled: true, height: 36., lead: None }
}

impl Button<'_> {
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub fn primary(self, on: bool) -> Self {
        if on { self.kind(Kind::Primary) } else { self }
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
    pub fn lead(mut self, icon: &'static str) -> Self {
        self.lead = Some(icon);
        self
    }
    fn ink(&self, ui: &Ui) -> Color32 {
        let ink = if self.kind == Kind::Primary { Skin::of(ui.ctx()).deep } else { INK };
        if self.enabled { ink } else { ink.gamma_multiply(0.45) }
    }
    pub fn width(&self, ui: &Ui) -> f32 {
        let text = layout(ui.ctx(), self.text, font(14., Weight::Semi), INK, 230., 1).size().x;
        text + self.height * 0.92 + if self.lead.is_some() { 19. } else { 0. }
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(self.width(ui), self.height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.at(ui, rect)
    }
    pub fn at(self, ui: &mut Ui, rect: Rect) -> Response {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with(("button", self.id, self.text)), sense);
        name(ui, &response, Role::Button, self.id, self.text);
        let feel = touch(ui, &response);
        let shape = squish(rect, feel.press);
        let radius = shape.height() / 2.;
        let skin = Skin::of(ui.ctx());
        let glass = match self.kind {
            Kind::Plain => Pane { radius, film: 0.085 + 0.07 * feel.hover + 0.06 * feel.press, rim: 0.42 + 0.25 * feel.hover, glow: 0.05 + 0.13 * feel.hover, ..Default::default() },
            Kind::Primary => Pane { radius, film: 0.02, tint: rgba(skin.mint, 0.84 + 0.1 * feel.hover), rim: 0.9, glow: 0.28 * feel.hover, ..Default::default() },
            Kind::Quiet => Pane { radius, film: 0.10 * feel.hover, rim: 0.4 * feel.hover, glow: 0.1 * feel.hover, ..Default::default() },
        };
        pane(ui, shape, Pane { opacity: if self.enabled { 1. } else { 0.5 }, ..glass });
        let ink = self.ink(ui);
        let galley = layout(ui.ctx(), self.text, font(14., Weight::Semi), ink, 230., 1);
        let lead = if self.lead.is_some() { 19. } else { 0. };
        let start = shape.center().x - (galley.size().x + lead) / 2.;
        if let Some(icon) = self.lead {
            glyph(ui.painter(), pos2(start + 6., shape.center().y), 11., icon, 1.7, ink);
        }
        ui.painter().galley(pos2(start + lead, shape.center().y - galley.size().y / 2.), galley, ink);
        focus_ring(ui, &response, shape, radius);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

pub struct IconButton<'a> {
    pub icon: &'static str,
    pub id: &'a str,
    pub text: &'a str,
    pub size: f32,
    pub stroke: f32,
    pub enabled: bool,
}

/// A round button with an icon.
pub fn icon_button(ui: &mut Ui, rect: Rect, look: IconButton) -> Response {
    let sense = if look.enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(("icon", look.id)), sense);
    name(ui, &response, Role::Button, look.id, look.text);
    let feel = touch(ui, &response);
    let shape = squish(rect, feel.press * 1.6);
    let radius = shape.height() / 2.;
    pane(ui, shape, Pane { radius, film: 0.11 * feel.hover + 0.07 * feel.press, rim: 0.5 * feel.hover, glow: 0.16 * feel.hover, ..Default::default() });
    let ink = if look.enabled { INK } else { INK.gamma_multiply(0.32) };
    glyph(ui.painter(), shape.center(), look.size * (1. - 0.08 * feel.press), look.icon, look.stroke, ink);
    focus_ring(ui, &response, shape, radius);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    tip(ui, &response, look.text);
    response
}

/// The large play button. The icon changes with a small turn of size.
pub fn play_button(ui: &mut Ui, rect: Rect, playing: bool, enabled: bool) -> Response {
    let text = if playing { tr("Wstrzymaj", "Pause") } else { tr("Odtwórz", "Play") };
    let response = ui.interact(rect, ui.scope_id().with("Toggle"), if enabled { Sense::click() } else { Sense::hover() });
    name(ui, &response, Role::Button, "Toggle", text);
    let feel = touch(ui, &response);
    let shape = squish(rect, feel.press * 1.3);
    let skin = Skin::of(ui.ctx());
    let glass = Pane { radius: shape.height() / 2., film: 0.03, tint: rgba(skin.mint, 0.86 + 0.08 * feel.hover), rim: 1., glow: 0.3 * feel.hover, opacity: if enabled { 1. } else { 0.4 }, ..Default::default() };
    pane(ui, shape, glass);
    let turn = ease(ui.ctx(), response.id.with("turn"), playing);
    let shift = if playing { 0. } else { 1.2 };
    let centre = shape.center() + vec2(shift, 0.);
    glyph(ui.painter(), centre, 17. * (0.4 + 0.6 * turn), icon::PAUSE, 0., skin.deep.gamma_multiply(turn));
    glyph(ui.painter(), centre, 17. * (1. - 0.6 * turn), icon::PLAY, 0., skin.deep.gamma_multiply(1. - turn));
    focus_ring(ui, &response, shape, shape.height() / 2.);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    tip(ui, &response, text);
    response
}

pub fn tip(ui: &Ui, response: &Response, text: &str) {
    if response.hovered() && !text.is_empty() {
        // Shown by the shell on its own glass once the pointer rests.
        let tip = Tip { text: text.to_owned(), rect: response.rect, pass: ui.ctx().cumulative_pass_nr() };
        ui.ctx().data_mut(|d| d.insert_temp(Id::unique("tip"), tip));
    }
}

#[derive(Clone)]
pub struct Tip {
    pub text: String,
    pub rect: Rect,
    pub pass: u64,
}

// Switches and sliders

/// A thumb that turns into a drop of glass while it is held.
fn thumb(ui: &Ui, id: Id, centre: Pos2, rest: Vec2, held: bool) {
    let hold = spring(ui.ctx(), id.with("hold"), held as u8 as f32, 24., 0.55).0;
    let grow = 1. + 0.52 * hold;
    // Fast moves stretch the drop.
    let trail = id.with("drag");
    let speed = if hold > 0.01 {
        spring(ui.ctx(), trail, centre.x, 60., 1.).1
    } else {
        // Progress moves the thumb all the time. That is no reason to paint more frames.
        ui.data_mut(|d| d.insert_temp(trail, (centre.x, 0f32)));
        0.
    };
    let stretch = (speed.abs() * 0.0004).min(0.3) * hold.max(0.);
    let size = vec2(rest.x * grow * (1. + stretch), rest.y * grow * (1. - 0.4 * stretch));
    let rect = Rect::from_center_size(centre, size);
    let solid = (1. - hold * 1.25).clamp(0., 1.);
    if hold > 0.02 {
        let glass = Pane { lens: true, radius: size.y / 2., bend: 0.5, magnify: 0.12, film: 0.05, rim: 1., glow: 0.1, shadow: 0.3 * hold.clamp(0., 1.), opacity: hold.clamp(0., 1.), capture: Some(0.), ..Default::default() };
        pane(ui, rect, glass);
    }
    if solid > 0.01 {
        pane(ui, rect, Pane { radius: size.y / 2., tint: [0.96, 0.98, 1., 0.97], film: 0., rim: 0.5, shadow: 0.22, opacity: solid, glow: 0., ..Default::default() });
    }
}

pub fn switch(ui: &mut Ui, on: bool, id: &str, text: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(48., 28.), Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(("switch", id)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, on, text));
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_author_id(id));
    let at = spring(ui.ctx(), response.id.with("at"), on as u8 as f32, 20., 0.72).0;
    let skin = Skin::of(ui.ctx());
    pane(ui, rect, Pane { radius: 14., film: 0.13 * (1. - at.clamp(0., 1.)), tint: rgba(skin.on, 0.85 * at.clamp(0., 1.)), rim: 0.5, ..Default::default() });
    let centre = pos2(rect.left() + 15. + at * 18., rect.center().y);
    thumb(ui, response.id, centre, vec2(25., 21.), response.is_pointer_button_down_on());
    focus_ring(ui, &response, rect, 14.);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Track {
    Level,
    Hue,
}

pub struct Slid {
    pub response: Response,
    /// The new position while the user moves it.
    pub to: Option<f32>,
    /// The user let go.
    pub done: bool,
}

/// `value` and the result go from 0 to 1.
pub fn slider(ui: &mut Ui, rect: Rect, value: f32, step: f32, track: Track, id: &str, text: &str, enabled: bool) -> Slid {
    let response = ui.interact(rect, ui.scope_id().with(("slider", id)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let inner = rect.shrink2(vec2(11., 0.));
    let mut to = None;
    let mut done = response.drag_stopped() || response.clicked();
    if enabled
        && (response.is_pointer_button_down_on() || response.dragged() || done)
        && let Some(at) = response.interact_pointer_pos()
    {
        to = Some(((at.x - inner.left()) / inner.width()).clamp(0., 1.));
    }
    if response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let moved = ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
        if moved != 0. {
            (to, done) = (Some((value + moved * step).clamp(0., 1.)), true);
        }
    }
    // Screen readers and tests set the value directly.
    ui.input(|i| {
        for request in i.accesskit_action_requests(response.id, egui::accesskit::Action::SetValue) {
            if let Some(egui::accesskit::ActionData::NumericValue(v)) = request.data {
                (to, done) = (Some((v as f32 / 100.).clamp(0., 1.)), true);
            }
        }
    });
    let shown = to.unwrap_or(value).clamp(0., 1.);
    response.widget_info(|| WidgetInfo::slider(enabled, (shown * 100.) as f64, text));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_author_id(id);
        node.set_min_numeric_value(0.);
        node.set_max_numeric_value(100.);
        node.add_action(egui::accesskit::Action::SetValue);
    });
    let hover = ease(ui.ctx(), response.id.with("hover"), enabled && (response.hovered() || response.dragged()));
    let height = if track == Track::Hue { 9. } else { 5. + 1.5 * hover };
    let bar = Rect::from_center_size(inner.center(), vec2(inner.width() + height, height));
    let skin = Skin::of(ui.ctx());
    let dim = if enabled { 1. } else { 0.4 };
    let x = inner.left() + inner.width() * shown;
    match track {
        Track::Hue => {
            let steps = 48;
            let mut mesh = egui::Mesh::default();
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let colour = shade(t as f64 * 360., 0.75, 0.66).gamma_multiply(ui.opacity() * dim);
                let at = inner.left() + inner.width() * t;
                mesh.colored_vertex(pos2(at, bar.top()), colour);
                mesh.colored_vertex(pos2(at, bar.bottom()), colour);
                if i > 0 {
                    let n = i * 2;
                    mesh.add_triangle(n - 2, n - 1, n);
                    mesh.add_triangle(n - 1, n, n + 1);
                }
            }
            for (at, hue) in [(inner.left(), 0.), (inner.right(), 360.)].into_iter().filter(|_| enabled) {
                ui.painter().circle_filled(pos2(at, bar.center().y), height / 2., shade(hue, 0.75, 0.66).gamma_multiply(dim));
            }
            ui.painter().add(mesh);
        }
        Track::Level => {
            ui.painter().rect_filled(bar, height / 2., Color32::from_white_alpha((34. * dim) as u8));
            let filled = Rect::from_min_max(bar.min, pos2(x, bar.bottom()));
            if filled.width() > height {
                ui.painter().rect_filled(filled, height / 2., skin.mint.gamma_multiply(0.92 * dim));
            }
        }
    }
    if enabled {
        let size = if track == Track::Hue { vec2(26., 19.) } else { vec2(19. + 3. * hover, 13. + 2. * hover) };
        thumb(ui, response.id, pos2(x, inner.center().y), size, response.is_pointer_button_down_on() || response.dragged());
    }
    focus_ring(ui, &response, rect.shrink2(vec2(0., (rect.height() - 26.).max(0.) / 2.)), 13.);
    Slid { response: response.on_hover_cursor(CursorIcon::PointingHand), to, done }
}

// Text fields

pub struct Field<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub hint: &'a str,
    pub limit: usize,
    pub lead: Option<&'static str>,
}

pub fn field(ui: &mut Ui, rect: Rect, value: &mut String, look: Field) -> Response {
    watch(value);
    let id = Id::unique(("field", look.id));
    let focused = ui.memory(|m| m.has_focus(id));
    let on = ease(ui.ctx(), id.with("on"), focused);
    let radius = rect.height() / 2.;
    pane(ui, rect, Pane { radius, tint: [0., 0.02, 0.04, 0.20], film: 0.05 + 0.03 * on, rim: 0.32 + 0.4 * on, glow: 0.07, ..Default::default() });
    let mut inner = rect.shrink2(vec2(17., 4.));
    if let Some(icon) = look.lead {
        glyph(ui.painter(), pos2(rect.left() + 24., rect.center().y), 15., icon, 1.6, MUTED);
        inner.min.x += 25.;
    }
    let text = TextEdit::singleline(value)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(font(14., Weight::Plain))
        .text_color(INK)
        .align(Align2::LEFT_CENTER)
        .char_limit(look.limit)
        .desired_width(inner.width())
        .min_size(inner.size());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    let response = child.add(text);
    if value.is_empty() {
        line(ui, inner.left_center(), Align2::LEFT_CENTER, look.hint, font(14., Weight::Plain), MUTED.gamma_multiply(0.85), inner.width());
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_author_id(look.id);
        node.set_label(look.label);
    });
    if on > 0.02 {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.2, Skin::of(ui.ctx()).mint.gamma_multiply(0.55 * on)), egui::StrokeKind::Inside);
    }
    response
}

// Panels

/// A card of film glass around whatever `add` puts in.
pub fn panel<R>(ui: &mut Ui, padding: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let place = ui.painter().add(egui::Shape::Noop);
    let outer = ui.available_rect_before_wrap();
    let inner = outer.shrink2(vec2(padding, padding));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_width(inner.width());
    let result = add(&mut child);
    let rect = Rect::from_min_max(outer.min, pos2(outer.right(), child.min_rect().bottom() + padding));
    ui.allocate_rect(rect, Sense::hover());
    let mut glass = Skin::of(ui.ctx()).card(26.);
    glass.opacity = ui.opacity();
    ui.painter().set(place, Effect::Pane(glass).shape(rect));
    result
}

pub fn gradient_stroke(points: Vec<Pos2>, width: f32, colour: Color32) -> PathShape {
    let mut line = PathShape::line(points, Stroke::new(width, colour));
    line.stroke.color = ColorMode::Solid(colour);
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_read() {
        let (play, bounds) = outline(icon::PLAY);
        assert_eq!((play.len(), play[0].0.len(), play[0].1), (1, 3, true));
        assert_eq!(bounds, Rect::from_min_max(pos2(5., 2.), pos2(18., 18.)));
        let (disc, bounds) = outline(icon::DISC);
        assert_eq!(disc.len(), 2);
        assert!((bounds.width() - 18.).abs() < 0.01 && (bounds.height() - 18.).abs() < 0.3, "{bounds:?}");
        for icon in [icon::PAUSE, icon::NEXT, icon::PREV, icon::MORE, icon::SEARCH, icon::VOLUME, icon::SETTINGS, icon::FILES] {
            assert!(outline(icon).1.is_finite());
        }
    }
}
