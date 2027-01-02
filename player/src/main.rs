//! Lunora, a music player for Windows and Linux.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
mod language;
mod app;
mod audio;
mod covers;
mod decode;
mod discord;
mod discovery;
mod dsp;
mod glass;
mod gpu;
mod import;
mod library;
mod local;
mod net;
mod output;
mod platform;
mod player;
mod soundcloud;
mod stream;
mod ui;
mod work;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::ViewportId;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Fullscreen, Icon, Window, WindowAttributes, WindowId};

use app::{App, Hub, Job};
use gpu::{Screen, Shown};
use platform::Command;

/// Reasons to wake the window up.
enum Wake {
    Job,
    Command(Command),
    Access(egui_winit::accesskit_winit::Event),
}

impl From<egui_winit::accesskit_winit::Event> for Wake {
    fn from(event: egui_winit::accesskit_winit::Event) -> Wake {
        Wake::Access(event)
    }
}

struct Running {
    /// Goes before the window it draws on.
    screen: Screen,
    window: Window,
    input: egui_winit::State,
    app: App,
    inbox: mpsc::Receiver<Job>,
    fonts: Vec<(&'static [u8], u32, String)>,
    /// When the next frame is due. Nothing is painted without a reason.
    frame: Option<Instant>,
    tick: Instant,
    lit: Instant,
    /// Since when nobody can see the window.
    hidden: Option<Instant>,
    resting: bool,
    pointer: bool,
    shown: bool,
    place: Option<Place>,
}

struct Lunora {
    folder: PathBuf,
    proxy: EventLoopProxy<Wake>,
    files: Vec<PathBuf>,
    running: Option<Running>,
    failure: Option<String>,
}

impl Lunora {
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let folder = self.folder.clone();
        let opened = library::open(&folder).map_err(|e| trf!("Nie udało się odczytać biblioteki. Plik został na swoim miejscu.\n{e}", "Could not read the library. The file was left in place.\n{e}"))?;
        language::choose(&opened.library.language);
        let attributes = Window::default_attributes()
            .with_title("Lunora")
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1120., 760.))
            .with_min_inner_size(LogicalSize::new(860., 600.))
            .with_window_icon(icon());
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            let attributes = WindowAttributesExtX11::with_name(attributes, "io.github.foidslayer1337.Lunora", "lunora");
            WindowAttributesExtWayland::with_name(attributes, "io.github.foidslayer1337.Lunora", "lunora")
        };
        let place = Place::read(&folder);
        let attributes = place.filter(|p| p.on_a_screen(event_loop)).map_or(attributes.clone(), |p| p.apply(attributes));
        let (window, screen) = Screen::new(event_loop, attributes)?;
        let ctx = egui::Context::default();
        ui::prepare(&ctx, &[]);
        let mut input = egui_winit::State::new(ctx, ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, Some(screen.max_texture_side()));
        input.init_accesskit(event_loop, &window, self.proxy.clone());
        let proxy = self.proxy.clone();
        let (hub, inbox) = Hub::new(move || drop(proxy.send_event(Wake::Job)));
        let mut app = App::new(folder, opened, hub);
        let proxy = self.proxy.clone();
        app.media = Some(platform::Media::new(&window, Arc::new(move |command| drop(proxy.send_event(Wake::Command(command))))));
        app.go_home(false);
        app.load_files(std::mem::take(&mut self.files));
        app.tick();
        let now = Instant::now();
        Ok(Running { window, screen, input, app, inbox, fonts: vec![], frame: Some(now), tick: now, lit: now - Duration::from_secs(9), hidden: None, resting: false, pointer: true, shown: false, place })
    }
}

/// Where the window was when the program closed.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

impl Place {
    fn read(folder: &Path) -> Option<Place> {
        serde_json::from_slice(&std::fs::read(folder.join("window.json")).ok()?).ok()
    }

    /// The monitor may be gone since then. Enough of the title bar has to be within reach.
    fn on_a_screen(&self, event_loop: &ActiveEventLoop) -> bool {
        let (x, y) = (self.x + self.width as i32 / 2, self.y + 20);
        event_loop.available_monitors().any(|m| {
            let (at, size) = (m.position(), m.size());
            (at.x..at.x + size.width as i32).contains(&x) && (at.y..at.y + size.height as i32).contains(&y)
        })
    }

    fn apply(self, attributes: WindowAttributes) -> WindowAttributes {
        let size = PhysicalSize::new(self.width.clamp(400, 8000), self.height.clamp(300, 8000));
        attributes.with_position(PhysicalPosition::new(self.x, self.y)).with_inner_size(size).with_maximized(self.maximized)
    }

    fn write(window: &Window, normal: Option<Place>, folder: &Path) {
        let place = if window.is_maximized() || window.fullscreen().is_some() { normal.map(|n| Place { maximized: window.is_maximized(), ..n }) } else { Place::of(window).or(normal) };
        if let Some(data) = place.and_then(|p| serde_json::to_vec(&p).ok()) {
            let _ = std::fs::write(folder.join("window.json"), data);
        }
    }

    /// Wayland does not say where a window is.
    fn of(window: &Window) -> Option<Place> {
        let (at, size) = (window.outer_position().ok()?, window.inner_size());
        let usual = window.fullscreen().is_none() && !window.is_maximized() && window.is_minimized() != Some(true) && size.width > 0;
        usual.then_some(Place { x: at.x, y: at.y, width: size.width, height: size.height, maximized: false })
    }
}

fn icon() -> Option<Icon> {
    #[cfg(windows)]
    {
        use winit::platform::windows::IconExtWindows;
        return Icon::from_resource(1, None).ok();
    }
    #[cfg(not(windows))]
    {
    let image = image::load_from_memory(include_bytes!("../assets/mark.png")).ok()?.thumbnail(64, 64).into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
    }
}

impl Running {
    fn visible(&self) -> bool {
        self.hidden.is_none()
    }

    fn soon(&mut self) {
        self.frame = Some(Instant::now());
    }

    fn work(&mut self) {
        let mut any = false;
        while let Ok(job) = self.inbox.try_recv() {
            job(&mut self.app);
            any = true;
        }
        if any {
            self.soon();
        }
    }

    /// Files that were opened in the file manager while the program was running.
    fn take_files(&mut self) {
        let files = platform::handed_over(&self.app.folder);
        self.app.load_files(files);
    }

    fn see(&mut self, visible: bool) {
        if visible {
            if self.hidden.take().is_some() {
                self.resting = false;
                self.soon();
            }
        } else if self.hidden.is_none() {
            self.hidden = Some(Instant::now());
        }
    }

    fn paint(&mut self, event_loop: &ActiveEventLoop) {
        self.frame = None;
        if self.window.inner_size().width == 0 || self.window.is_minimized() == Some(true) {
            return self.see(false);
        }
        self.see(true);
        if let Some(fade) = self.app.relight.take() {
            let ([width, height], rgba) = self.app.backdrop();
            self.screen.set_backdrop([width, height], &rgba);
            if !fade {
                // Sliders show their effect at once, so both pictures are the new one.
                self.screen.set_backdrop([width, height], &rgba);
            }
            self.lit = if fade { Instant::now() } else { Instant::now() - Duration::from_secs(9) };
            // The title bar continues the colour of the upper edge.
            let mut sum = [0u32; 3];
            rgba[..width * 4].chunks_exact(4).for_each(|p| (0..3).for_each(|i| sum[i] += p[i] as u32));
            let mut edge = sum.map(|v| (v / width as u32) as u8);
            if self.app.library.look.mono {
                edge = [(edge[0] as f32 * 0.21 + edge[1] as f32 * 0.72 + edge[2] as f32 * 0.07) as u8; 3];
            }
            platform::caption(&self.window, edge);
        }
        let fresh = (self.lit.elapsed().as_secs_f32() / 0.9).min(1.);
        let input = self.input.take_egui_input(&self.window);
        let ctx = self.input.egui_ctx().clone();
        let mut frame = ui::Frame::default();
        let app = &mut self.app;
        let mut output = ctx.run_ui(input, |ui| frame = ui::draw(app, ui, fresh));
        self.input.handle_platform_output(&self.window, output.platform_output);
        if frame.hide_pointer == self.pointer {
            self.pointer = !frame.hide_pointer;
            self.window.set_cursor_visible(self.pointer);
        }
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        self.screen.textures(&output.textures_delta);
        self.window.pre_present_notify();
        let shown = self.screen.paint(&primitives, &frame.globals);
        self.screen.free(&output.textures_delta);
        output.textures_delta.clear();
        if !self.shown {
            // The first thing anyone sees is a finished picture.
            self.shown = true;
            self.window.set_visible(true);
        }
        let mut wait = output.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        match shown {
            Shown::Yes => {}
            Shown::Hidden => wait = wait.max(Duration::from_millis(300)),
            Shown::Lost => return self.renew(event_loop),
        }
        self.frame = Instant::now().checked_add(wait);
        if let Some(full) = frame.full {
            self.window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        }
        if frame.pick_files {
            let hub = self.app.hub.clone();
            platform::pick_files(&self.window, move |files| {
                hub.post(move |app| match files {
                    Ok(files) => app.load_files(files),
                    Err(e) => app.say(e),
                });
            });
        }
        if ui::missing_glyphs(&ctx, &mut self.fonts) {
            self.soon();
        }
    }

    /// The graphics driver was updated or crashed. Everything on the card has to be sent again.
    fn renew(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        {
            let _ = event_loop;
            match Screen::on(&self.window) {
                Ok(screen) => {
                    self.screen = screen;
                    self.app.covers.clear();
                    self.app.relight = Some(false);
                    ui::forget_pictures(self.input.egui_ctx());
                    ui::prepare(self.input.egui_ctx(), &self.fonts);
                    self.soon();
                }
                // The card may need a moment to come back.
                Err(_) => self.frame = Some(Instant::now() + Duration::from_secs(1)),
            }
        }
        #[cfg(not(windows))]
        event_loop.exit();
    }

    /// Work that does not depend on the window: progress, statistics, the next track.
    fn beat(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if self.app.next_tick().is_some() && now >= self.tick {
            let before = self.app.visible_state();
            self.app.tick();
            self.tick = now + Duration::from_millis(500);
            if self.visible() && self.app.visible_state() != before {
                self.soon();
            }
        }
        let mut next = self.app.next_tick().map(|_| self.tick);
        if let Some(since) = self.hidden.filter(|_| !self.resting) {
            let rest = since + Duration::from_secs(8);
            if now >= rest {
                self.resting = true;
                self.screen.rest();
                self.app.covers.clear();
                platform::trim();
            } else {
                next = Some(next.map_or(rest, |n| n.min(rest)));
            }
        }
        next
    }
}

impl ApplicationHandler<Wake> for Lunora {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match self.start(event_loop) {
            Ok(mut running) => {
                running.paint(event_loop);
                self.running = Some(running);
            }
            Err(e) => {
                self.failure = Some(e);
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        let Some(running) = &mut self.running else { return };
        match event {
            Wake::Job => running.work(),
            Wake::Command(Command::Quit) => event_loop.exit(),
            Wake::Command(Command::Raise) => {
                running.window.set_minimized(false);
                running.window.focus_window();
                running.take_files();
            }
            Wake::Command(command) => {
                running.app.command(command);
                running.soon();
            }
            Wake::Access(event) => {
                use egui_winit::accesskit_winit::WindowEvent as Access;
                match event.window_event {
                    Access::InitialTreeRequested => running.input.egui_ctx().enable_accesskit(),
                    Access::ActionRequested(request) => running.input.on_accesskit_action_request(request),
                    Access::AccessibilityDeactivated => running.input.egui_ctx().disable_accesskit(),
                }
                running.soon();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else { return };
        match event {
            WindowEvent::CloseRequested => return event_loop.exit(),
            WindowEvent::RedrawRequested => return running.paint(event_loop),
            WindowEvent::Resized(size) => {
                running.see(size.width > 0 && size.height > 0);
                running.screen.resize([size.width, size.height]);
            }
            WindowEvent::Occluded(hidden) => running.see(!hidden),
            // Also sent before a maximised or full screen size is reported, so ask the window.
            WindowEvent::Moved(_) => running.place = Place::of(&running.window).or(running.place),
            WindowEvent::Focused(true) => running.take_files(),
            _ => {}
        }
        if running.input.on_window_event(&running.window, &event).repaint {
            running.soon();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(running) = &mut self.running else { return };
        let mut next = running.beat();
        if let Some(frame) = running.frame.filter(|_| running.visible()) {
            if frame <= Instant::now() {
                running.window.request_redraw();
            } else {
                next = Some(next.map_or(frame, |n| n.min(frame)));
            }
        }
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(mut running) = self.running.take() {
            Place::write(&running.window, running.place, &running.app.folder);
            running.window.set_visible(false);
            // Waits for the last write to the disk.
            running.app.close();
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("Lunora {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let files = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.exists()).map(|p| std::path::absolute(&p).unwrap_or(p)).collect::<Vec<_>>();
    language::choose("");
    let folder = platform::data_folder();
    if !platform::first(&folder, &files) {
        return;
    }
    let log = folder.join("crash.txt");
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::write(&log, format!("Lunora {} {}\n{info}\n", env!("CARGO_PKG_VERSION"), platform::stamp()));
        usual(info);
    }));
    let event_loop = match EventLoop::<Wake>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(e) => return platform::alert(&trf!("Nie można otworzyć okna: {e}", "Could not open the window: {e}")),
    };
    let mut lunora = Lunora { folder, proxy: event_loop.create_proxy(), files, running: None, failure: None };
    let result = event_loop.run_app(&mut lunora);
    if let Some(text) = lunora.failure.or(result.err().map(|e| e.to_string())) {
        platform::alert(&text);
        std::process::exit(1);
    }
}
