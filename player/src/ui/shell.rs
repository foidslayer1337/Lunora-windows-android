use egui::{Align2, Color32, Context, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, WidgetInfo, Role, pos2, vec2};

use super::pages;
use super::widgets::*;
use crate::app::{App, Dialog, Page};
use crate::gpu::{Effect, Globals, Pane};
use crate::import;
use crate::language::tr;
use crate::library::clock;
use crate::local::artist;

const SIDE: f32 = 240.;

/// What the event loop does after a frame.
#[derive(Default)]
pub struct Frame {
    pub globals: Globals,
    pub full: Option<bool>,
    pub hide_pointer: bool,
    pub pick_files: bool,
}

pub fn draw(app: &mut App, ui: &mut Ui, fade_in: f32) -> Frame {
    let ctx = ui.ctx().clone();
    let mut frame = Frame::default();
    app.accept_pictures(&ctx);
    Skin::new(&app.library.look).wear(&ctx);
    let was_full = app.full;
    keys(app, &ctx);
    drop_files(app, &ctx);

    // Tiling window managers may make the window smaller than it asks for. Then its edge is cut off.
    let whole = ui.max_rect();
    let whole = Rect::from_min_size(whole.min, whole.size().max(vec2(720., 440.)));
    ui.painter().add(Effect::Backdrop.shape(whole));
    let blocked = app.dialog.is_some() || app.menu.is_some();
    if app.cinema {
        cinema(app, ui, whole);
        if app.moved.elapsed().as_secs_f32() < 3. || !app.player.wanted || blocked {
            dock(app, ui, whole, true);
            if app.player.wanted {
                ctx.request_repaint_after_secs(3.05 - app.moved.elapsed().as_secs_f32().min(3.));
            }
        } else {
            frame.hide_pointer = true;
        }
    } else {
        let area = Rect::from_min_max(pos2(whole.left() + SIDE, whole.top()), pos2(whole.right() - 6., whole.bottom()));
        let mut page = ui.new_child(UiBuilder::new().max_rect(area).id_salt("page"));
        // Hover light of the rows may reach a little to the left.
        page.set_clip_rect(area.expand2(vec2(14., 0.)));
        pages::page(app, &mut page);
        let fade = Rect::from_min_max(pos2(whole.left() + SIDE - 14., whole.bottom() - 116.), pos2(whole.right(), whole.bottom()));
        ui.painter().add(Effect::Fade(0.62).shape(fade));
        frame.pick_files = sidebar(app, ui, whole);
        dock(app, ui, whole, false);
    }
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        veil(&ctx, whole, 0.35);
        let skin = Skin::of(&ctx);
        layer(&ctx, "drop", whole, |ui| {
            let card = Rect::from_center_size(whole.center(), vec2(340., 92.));
            pane(ui, card, Pane { capture: Some(skin.blur()), ..skin.lens(30.) });
            line(ui, card.center(), Align2::CENTER_CENTER, tr("Upuść, aby odtworzyć", "Drop to play"), font(20., Weight::Semi), INK, 320.);
        });
    }
    menu(app, &ctx, whole);
    dialog(app, &ctx, whole);
    tips(&ctx, whole, blocked);
    app.load_lengths();
    if app.full != was_full {
        frame.full = Some(app.full);
    }

    let look = &app.library.look;
    let mono = ease(&ctx, Id::unique("mono"), look.mono);
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    // The light glides after the pointer and goes back to its place when the pointer leaves.
    let follow = ease(&ctx, Id::unique("follow"), look.follow && pointer.is_some() && !frame.hide_pointer);
    let goal = pointer.or_else(|| ctx.data(|d| d.get_temp(Id::unique("light")))).unwrap_or(whole.center());
    ctx.data_mut(|d| d.insert_temp(Id::unique("light"), goal));
    let at = |name: &str, v: f32| spring(&ctx, Id::unique(name), v, 34., 1.).0;
    let mut pulse = 0.;
    if app.cinema && app.player.playing() && look.follow {
        let loud = (app.player.snapshot.pulse * 1.6).min(1.);
        pulse = spring(&ctx, Id::unique("pulse"), loud, 9., 0.9).0.clamp(0., 1.2) * 0.75;
        ctx.request_repaint_after_secs(1. / 30.);
    }
    if fade_in < 1. {
        ctx.request_repaint();
    }
    frame.globals = Globals { scale: ctx.pixels_per_point(), mono, pointer: [at("light x", goal.x), at("light y", goal.y)], follow, fresh: fade_in * fade_in * (3. - 2. * fade_in), pulse };
    frame
}

fn keys(app: &mut App, ctx: &Context) {
    if ctx.input(|i| i.pointer.delta().length() > 1. || i.pointer.any_down()) {
        app.moved = std::time::Instant::now();
    }
    let press = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
    if app.dialog.is_some() || app.menu.is_some() {
        if press(Modifiers::NONE, Key::Escape) {
            (app.menu, app.dialog) = (None, None);
        }
        return;
    }
    if press(Modifiers::COMMAND, Key::F) {
        (app.cinema, app.full) = (false, app.full && !app.cinema);
        app.go(Page::Search);
        app.focus_query = true;
    }
    if press(Modifiers::NONE, Key::F11) {
        if app.cinema { set_cinema(app, false) } else { app.full = !app.full }
    }
    if app.full && press(Modifiers::NONE, Key::Escape) {
        if app.cinema { set_cinema(app, false) } else { app.full = false }
    }
    if ctx.text_edit_focused() {
        return;
    }
    if press(Modifiers::NONE, Key::F) {
        set_cinema(app, !app.cinema);
    }
    // A focused button takes the space bar for itself.
    if ctx.memory(|m| m.focused()).is_none() && app.player.current.is_some() && press(Modifiers::NONE, Key::Space) {
        app.toggle();
    }
}

fn set_cinema(app: &mut App, on: bool) {
    (app.cinema, app.full, app.moved) = (on, on, std::time::Instant::now());
}

fn drop_files(app: &mut App, ctx: &Context) {
    let files: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
    app.load_files(files);
}

fn mark(ctx: &Context) -> egui::TextureHandle {
    let id = Id::unique("mark");
    ctx.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let image = image::load_from_memory(include_bytes!("../../assets/mark.png")).map(|i| i.thumbnail(128, 128).into_rgba8()).unwrap_or_default();
        let image = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
        let texture = ctx.load_texture("mark", image, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    })
}

fn sidebar(app: &mut App, ui: &mut Ui, whole: Rect) -> bool {
    let skin = Skin::of(ui.ctx());
    let side = Rect::from_min_max(whole.min + vec2(12., 12.), pos2(whole.left() + SIDE - 16., whole.bottom() - 12.));
    // The first glass of the frame takes the picture all others look through.
    pane(ui, side, Pane { capture: Some(skin.blur()), shadow: 0.25, ..skin.lens(28.) });
    ui.interact(side, Id::unique("side"), Sense::click_and_drag());
    let logo = Rect::from_min_size(side.min + vec2(18., 17.), vec2(36., 36.));
    picture(ui, logo, 0., Some(&mark(ui.ctx())), 0.);
    line(ui, pos2(logo.right() + 11., logo.center().y), Align2::LEFT_CENTER, "Lunora", font(21., Weight::Bold), INK, 120.);

    let tabs = [
        (Page::Search, "SearchTab", tr("Szukaj", "Search"), icon::SEARCH),
        (Page::Library, "LibraryTab", tr("Biblioteka", "Library"), icon::LIBRARY),
        (Page::Player, "PlayerTab", tr("Odtwarzacz", "Player"), icon::PLAYER),
        (Page::Stats, "StatsTab", tr("Statystyki", "Stats"), icon::STATS),
        (Page::Settings, "SettingsTab", tr("Ustawienia", "Settings"), icon::SETTINGS),
    ];
    let place = |at: f32| Rect::from_min_size(pos2(side.left() + 11., side.top() + 76. + at * 48.), vec2(side.width() - 22., 44.));
    let active = tabs.iter().position(|t| t.0 == app.page).unwrap_or(0) as f32;
    // A drop of glass flows to the chosen page. The faster it moves, the longer it gets.
    let (at, speed) = spring(ui.ctx(), Id::unique("tab"), active, 19., 0.74);
    let stretch = (speed.abs() * 1.3).min(17.);
    let drop = place(at).expand2(vec2(-stretch * 0.22, stretch));
    pane(ui, drop, Pane { radius: 22., film: 0.09, tint: rgba(skin.mint, 0.09), rim: 0.72, glow: 0.12, ..Default::default() });
    for (n, (page, id, text, icon)) in tabs.into_iter().enumerate() {
        if nav(ui, place(n as f32), id, text, icon, app.page == page) {
            app.open_tab(page);
        }
    }
    let files = Rect::from_min_size(pos2(side.left() + 11., side.bottom() - 55.), vec2(side.width() - 22., 44.));
    nav(ui, files, "FilesNav", tr("Pliki audio", "Audio files"), icon::FILES, false)
}

fn nav(ui: &mut Ui, rect: Rect, id: &str, text: &str, icon: &'static str, active: bool) -> bool {
    let response = ui.interact(rect, Id::unique(("nav", id)), Sense::click());
    name(ui, &response, Role::Button, id, text);
    let hover = ease(ui.ctx(), response.id.with("hover"), response.hovered() || response.has_focus());
    let press = spring(ui.ctx(), response.id.with("press"), response.is_pointer_button_down_on() as u8 as f32, 30., 0.5).0;
    if hover > 0.01 && !active {
        pane(ui, rect.shrink(press * 1.5), Pane { radius: 22., film: 0.05, rim: 0.25, glow: 0.12, opacity: hover, ..Default::default() });
    }
    let on = ease(ui.ctx(), response.id.with("on"), active);
    let ink = MUTED.lerp_to_gamma(INK, on.max(hover * 0.7));
    let centre = pos2(rect.left() + 25., rect.center().y);
    glyph(ui.painter(), centre, 18. * (1. - 0.08 * press), icon, 1.7, ink.lerp_to_gamma(Skin::of(ui.ctx()).mint, on));
    line(ui, pos2(rect.left() + 48., rect.center().y), Align2::LEFT_CENTER, text, font(14.5, if active { Weight::Semi } else { Weight::Plain }), ink, rect.width() - 54.);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn dock(app: &mut App, ui: &mut Ui, whole: Rect, cinema: bool) {
    let skin = Skin::of(ui.ctx());
    let space = if cinema { whole.shrink2(vec2(24., 28.)) } else { Rect::from_min_max(pos2(whole.left() + SIDE, whole.top()), whole.max - vec2(16., 14.)) };
    let width = space.width().min(if cinema { 860. } else { 1000. });
    let rect = Rect::from_min_size(pos2(space.center().x - width / 2., space.bottom() - 74.), vec2(width, 74.));
    toast(app, ui, rect, cinema);
    pane(ui, rect, Pane { capture: cinema.then(|| skin.blur()), ..skin.lens(37.) });
    ui.interact(rect, Id::unique("dock"), Sense::click_and_drag());
    let y = rect.center().y;
    let round = |x: f32, size: f32| Rect::from_center_size(pos2(x, y), vec2(size, size));

    let left = rect.left() + 33.;
    let ready = app.player.current.is_some();
    if icon_button(ui, round(left, 36.), IconButton { icon: icon::PREV, id: "Prev", text: tr("Poprzedni utwór", "Previous song"), size: 15., stroke: 0., enabled: app.player.can_prev() }).clicked() {
        app.player.skip(-1);
    }
    let wanted = app.player.wanted;
    if play_button(ui, round(left + 48., 50.), wanted, ready).clicked() {
        app.toggle();
    }
    if icon_button(ui, round(left + 96., 36.), IconButton { icon: icon::NEXT, id: "Next", text: tr("Następny utwór", "Next song"), size: 15., stroke: 0., enabled: app.player.can_next() }).clicked() {
        app.player.skip(1);
    }

    let art = round(left + 150., 50.);
    let cover = ui.interact(art, Id::unique("mini cover"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    name(ui, &cover, Role::Button, "MiniArt", tr("Otwórz odtwarzacz", "Open player"));
    let image = app.player.current.as_ref().map(|s| s.image.clone()).unwrap_or_default();
    picture(ui, art, 13., app.covers.get(&image, 190), 0.38);
    pane(ui, art, Pane { radius: 13., film: 0., rim: 0.4, glow: 0., ..Default::default() });
    let mut open = cover.clicked();

    // From the right: full screen, volume, mute.
    let mut right = rect.right() - 32.;
    if icon_button(ui, round(right, 36.), IconButton { icon: icon::FULL, id: "Cinema", text: if cinema { tr("Zamknij pełny ekran", "Close full screen") } else { tr("Pełny ekran", "Full screen") }, size: 15., stroke: 1.7, enabled: true }).clicked() {
        set_cinema(app, !cinema);
    }
    right -= 24.;
    let bar = Rect::from_min_max(pos2(right - 104., y - 18.), pos2(right, y + 18.));
    let volume = slider(ui, bar, app.library.volume as f32 / 100., 0.02, Track::Level, "Volume", tr("Głośność", "Volume"), true);
    if let Some(to) = volume.to {
        app.set_volume((to * 100.).round() as i32);
    }
    // The wheel over the slider is quicker than dragging.
    if volume.response.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta().y);
        if wheel != 0. {
            let held = ui.data(|d| d.get_temp::<f32>(Id::unique("wheel"))).unwrap_or(0.) + wheel / 12.;
            app.set_volume(app.library.volume + held.trunc() as i32);
            ui.data_mut(|d| d.insert_temp(Id::unique("wheel"), held.fract()));
        }
    }
    if volume.done {
        app.save();
    }
    let loud = app.library.volume > 0;
    right = bar.left() - 14.;
    let speaker = IconButton { icon: if loud { icon::VOLUME } else { icon::SILENT }, id: "Mute", text: if loud { tr("Wycisz", "Mute") } else { tr("Włącz dźwięk", "Unmute") }, size: 17., stroke: 1.6, enabled: true };
    if icon_button(ui, round(right, 36.), speaker).clicked() {
        let to = if loud { 0 } else { app.audible };
        app.set_volume(to);
        app.save();
    }
    right -= 28.;

    let left = art.right() + 14.;
    let (duration, position) = (app.player.duration(), app.player.snapshot.position_ms);
    let seekable = app.player.seekable();
    let time = |at: i64| format!("{} / {}", clock(at), clock(duration));
    // Wide enough for the longest text of this track, so the bar never jumps.
    let clock_width = layout(ui.ctx(), &time(duration), font(12.5, Weight::Plain), MUTED, 200., 1).size().x.ceil() + 6.;
    let seek = Rect::from_min_max(pos2(left - 11., y + 2.), pos2(right - clock_width, y + 26.));
    let hold = Id::unique("seeking");
    let held = ui.data(|d| d.get_temp::<f32>(hold));
    let shown = held.unwrap_or(if duration > 0 { position as f32 / duration as f32 } else { 0. });
    let slid = slider(ui, seek, shown, if duration > 0 { 5000. / duration as f32 } else { 0. }, Track::Level, "Seek", tr("Pozycja utworu", "Song position"), seekable);
    match slid.to {
        Some(to) if slid.done => {
            ui.data_mut(|d| d.remove_temp::<f32>(hold));
            app.player.seek((to as f64 * duration as f64) as i64);
        }
        Some(to) => {
            ui.data_mut(|d| d.insert_temp(hold, to));
        }
        None => {
            if held.is_some() {
                ui.data_mut(|d| d.remove_temp::<f32>(hold));
            }
        }
    }
    let at = slid.to.map_or(position, |t| (t as f64 * duration as f64) as i64);
    let text = time(at);
    let area = Rect::from_min_max(pos2(right - clock_width, y + 4.), pos2(right, y + 24.));
    let label = ui.interact(area, Id::unique("clock"), Sense::hover());
    name(ui, &label, Role::Label, "Clock", &text);
    line(ui, area.right_center(), Align2::RIGHT_CENTER, &text, font(12.5, Weight::Plain), MUTED, clock_width);

    let titles = Rect::from_min_max(pos2(left, y - 25.), pos2(right, y + 2.));
    let response = ui.interact(titles, Id::unique("titles"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let (title, artist) = app.player.current.as_ref().map_or((tr("Wybierz utwór", "Choose a song").into(), String::new()), |s| (s.name.clone(), artist(&s.artist).to_owned()));
    name(ui, &response, Role::Button, "MiniTitle", &title);
    // Dragging the title sideways changes the track, as on a phone.
    let pull = if response.dragged() { response.total_drag_delta().unwrap_or(Vec2::ZERO).x } else { 0. };
    let shift = spring(ui.ctx(), response.id.with("pull"), pull.clamp(-60., 60.) * 0.5, 40., 0.7).0;
    let change = ease(ui.ctx(), response.id.with(&title), true);
    let mut child = ui.new_child(UiBuilder::new().max_rect(titles));
    child.multiply_opacity((1. - shift.abs() / 60.) * change);
    child.set_clip_rect(titles.expand2(vec2(2., 4.)));
    let size = line(&child, titles.left_center() + vec2(shift, 0.), Align2::LEFT_CENTER, &title, font(14.5, Weight::Semi), INK, titles.width() * if artist.is_empty() { 1. } else { 0.66 });
    line(&child, titles.left_center() + vec2(shift + size.x + 10., 0.5), Align2::LEFT_CENTER, &artist, font(13., Weight::Plain), MUTED, titles.width() - size.x - 12.);
    if response.drag_stopped() {
        let far = response.total_drag_delta().unwrap_or(Vec2::ZERO).x;
        if far.abs() > 40. {
            app.player.skip(if far < 0. { 1 } else { -1 });
        }
    }
    open |= response.clicked();
    if open {
        if cinema {
            set_cinema(app, false);
        }
        app.go(Page::Player);
    }
}

fn toast(app: &mut App, ui: &mut Ui, dock: Rect, cinema: bool) {
    let importing = app.import.is_some();
    let age = app.toast_since.elapsed().as_secs_f32();
    let stays = importing || app.toast.ends_with('…');
    let on = !app.toast.is_empty() && (stays || age < 9.);
    if on && !stays {
        ui.ctx().request_repaint_after_secs((9.05 - age).max(0.05));
    }
    let shown = spring(ui.ctx(), Id::unique("toast"), on as u8 as f32, 20., 0.75).0;
    // The words stay while the glass leaves.
    let id = Id::unique("toast text");
    if on {
        ui.data_mut(|d| d.insert_temp(id, app.toast.clone()));
    }
    if shown < 0.01 {
        return;
    }
    let text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    let skin = Skin::of(ui.ctx());
    let stop = button(tr("Zatrzymaj import", "Stop import"), "CancelImport").height(30.);
    let extra = if importing { stop.width(ui) + 10. } else { 0. };
    let galley = layout(ui.ctx(), &text, font(13.5, Weight::Plain), INK, (dock.width() - 60. - extra).max(100.), 2);
    let size = galley.size() + vec2(40. + extra, 20.);
    let rect = Rect::from_center_size(pos2(dock.center().x, dock.top() - 12. - size.y / 2. + (1. - shown) * 26.), size);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("toast"));
    child.multiply_opacity(shown.clamp(0., 1.));
    pane(&child, rect, Pane { capture: cinema.then(|| skin.blur()), ..skin.lens(20.) });
    let label = child.interact(rect, Id::unique("Status"), Sense::click());
    name(&child, &label, Role::Label, "Status", &text);
    child.painter().galley(pos2(rect.left() + 20., rect.center().y - galley.size().y / 2.), galley, INK);
    if importing {
        let place = Rect::from_min_size(pos2(rect.right() - extra - 2., rect.center().y - 15.), vec2(extra - 8., 30.));
        if stop.at(&mut child, place).clicked() {
            app.stop_import();
        }
    } else if label.clicked() {
        app.say("");
    }
}

fn cinema(app: &mut App, ui: &mut Ui, whole: Rect) {
    let area = Rect::from_min_max(whole.min + vec2(40., 20.), whole.max - vec2(40., 128.));
    ui.interact(whole, Id::unique("cinema"), Sense::click()).double_clicked().then(|| set_cinema(app, false));
    let side = (whole.height() * 0.5).clamp(200., 660.);
    let beat = 1. + 0.012 * spring(ui.ctx(), Id::unique("beat"), (app.player.snapshot.pulse * 1.6).min(1.), 11., 0.8).0 * (app.library.look.follow && app.player.playing()) as u8 as f32;
    let rest = spring(ui.ctx(), Id::unique("rest"), if app.player.wanted { 1. } else { 0.93 }, 14., 0.7).0;
    let poster = Rect::from_center_size(pos2(area.center().x, area.center().y - 48.), Vec2::splat(side * beat * rest));
    let song = app.player.current.as_ref();
    let (title, artist, image) = song.map_or((tr("Wybierz utwór", "Choose a song").into(), String::new(), String::new()), |s| (s.name.clone(), artist(&s.artist).to_owned(), s.image.clone()));
    pane(ui, poster, Pane { radius: 34., film: 0.03, rim: 0., shadow: 0.55, glow: 0., ..Default::default() });
    let edge = if side * ui.ctx().pixels_per_point() > 640. { 900 } else { 620 };
    let sharp = app.covers.get(&image, edge).cloned();
    let picture_now = sharp.or_else(|| app.covers.get(&image, 190).cloned());
    picture(ui, poster, 34., picture_now.as_ref(), 0.3);
    pane(ui, poster, Pane { radius: 34., film: 0., rim: 0.55, glow: 0.10, ..Default::default() });
    let y = area.center().y - 48. + side / 2. + 30.;
    let size = line(ui, pos2(area.center().x, y), Align2::CENTER_TOP, &title, font(38., Weight::Bold), INK, area.width());
    let label = ui.interact(Rect::from_center_size(pos2(area.center().x, y + size.y / 2.), size), Id::unique("cinema title"), Sense::hover());
    name(ui, &label, Role::Label, "CinemaTitle", &title);
    line(ui, pos2(area.center().x, y + size.y + 5.), Align2::CENTER_TOP, &artist, font(19., Weight::Plain), MUTED, area.width());
}

// Above everything

fn layer<R>(ctx: &Context, name: &str, whole: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Area::new(Id::unique(name)).order(Order::Foreground).fixed_pos(whole.min).constrain(false).show(ctx, |ui| {
        ui.set_clip_rect(whole);
        ui.expand_to_include_rect(whole);
        add(ui)
    })
    .inner
}

fn veil(ctx: &Context, whole: Rect, strength: f32) {
    layer(ctx, "veil", whole, |ui| ui.painter().rect_filled(whole, 0., Color32::from_black_alpha((strength * 255.) as u8)));
}

fn menu(app: &mut App, ctx: &Context, whole: Rect) {
    let Some(menu) = app.menu.take() else { return };
    let skin = Skin::of(ctx);
    let mut chosen = None;
    let mut keep = true;
    layer(ctx, "menu", whole, |ui| {
        let behind = ui.interact(whole, Id::unique("menu behind"), Sense::click());
        let texts: Vec<_> = menu.items.iter().map(|i| layout(ctx, &i.text, font(14., Weight::Plain), INK, 260., 1)).collect();
        let width = texts.iter().map(|t| t.size().x).fold(150f32, f32::max) + 40.;
        let full = menu.items.len() as f32 * 36. + 14.;
        let size = vec2(width, full.min(whole.height() - 40.));
        let min = pos2(menu.at.x.min(whole.right() - size.x - 10.).max(10.), if menu.at.y + size.y + 10. > whole.bottom() { (menu.at.y - size.y - 8.).max(10.) } else { menu.at.y });
        // It grows out of the point where it was asked for.
        let age = (menu.since.elapsed().as_secs_f32() / 0.18).min(1.);
        if age < 1. {
            ctx.request_repaint();
        }
        let open = 1. - (1. - age).powi(3);
        let from = pos2(menu.at.x.clamp(min.x, min.x + size.x), if min.y < menu.at.y { min.y + size.y } else { min.y });
        let rect = Rect::from_min_size(from + (min - from) * (0.75 + 0.25 * open), size * (0.75 + 0.25 * open));
        ui.multiply_opacity(open);
        pane(ui, rect, Pane { capture: Some(skin.blur().max(0.45)), tint: [0.03, 0.055, 0.085, 0.42 + 0.3 * skin.frost], ..skin.lens(24.) });
        ui.interact(rect, Id::unique("menu body"), Sense::click());
        let mut list = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(min + vec2(0., 7.), size - vec2(0., 14.))));
        egui::ScrollArea::vertical().id_salt(menu.since).auto_shrink(false).show(&mut list, |ui| {
            for (n, (item, text)) in menu.items.iter().zip(texts).enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
                let rect = rect.shrink2(vec2(7., 1.));
                let enabled = item.act.is_some();
                let response = ui.interact(rect, ui.scope_id().with(("item", n)), if enabled { Sense::click() } else { Sense::hover() });
                response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &item.text));
                ui.ctx().accesskit_node_builder(response.id, |node| node.set_role(egui::accesskit::Role::MenuItem));
                if n == 0 && ctx.memory(|m| m.focused()).is_none() && menu.since.elapsed().as_millis() < 60 {
                    response.request_focus();
                }
                let hover = ease(ctx, response.id.with("hover"), enabled && (response.hovered() || response.has_focus()));
                if hover > 0.01 {
                    pane(ui, rect, Pane { radius: 17., film: 0.13, rim: 0.4, glow: 0.12, opacity: hover, ..Default::default() });
                }
                ui.painter().galley_with_override_text_color(pos2(rect.left() + 13., rect.center().y - text.size().y / 2.), text, if enabled { INK } else { MUTED.gamma_multiply(0.5) });
                if response.clicked() {
                    chosen = Some(n);
                }
            }
        });
        // The click that opened the menu must not close it.
        if (behind.clicked() || behind.secondary_clicked()) && menu.since.elapsed().as_millis() > 80 {
            keep = false;
        }
    });
    if let Some(n) = chosen {
        let at = menu.at;
        let act = menu.items.into_iter().nth(n).and_then(|i| i.act);
        // The list of playlists opens where this menu was.
        app.menu = Some(crate::app::Menu { at, items: vec![], since: std::time::Instant::now() });
        let before = app.menu.as_ref().map(|m| m.since);
        if let Some(act) = act {
            app.act(act);
        }
        if app.menu.as_ref().map(|m| m.since) == before {
            app.menu = None;
        }
        ctx.request_repaint();
    } else if keep {
        app.menu = Some(menu);
    }
}

fn dialog(app: &mut App, ctx: &Context, whole: Rect) {
    let Some(mut dialog) = app.dialog.take() else { return };
    let age = (app.dialog_since.elapsed().as_secs_f32() / 0.22).min(1.);
    if age < 1. {
        ctx.request_repaint();
    }
    let open = 1. - (1. - age).powi(3);
    let skin = Skin::of(ctx);
    let mut close = false;
    let mut confirmed = false;
    layer(ctx, "dialog", whole, |ui| {
        ui.painter().rect_filled(whole, 0., Color32::from_black_alpha((95. * open) as u8));
        close = ui.interact(whole, Id::unique("dialog behind"), Sense::click()).clicked() && age >= 1.;
        ui.multiply_opacity(open);
        let height = match &dialog {
            Dialog::Prompt { .. } => 186.,
            Dialog::Import { .. } => 330.,
            Dialog::Remove { .. } => 184.,
        };
        let width = if matches!(dialog, Dialog::Import { .. }) { 540. } else { 430. };
        let card = Rect::from_center_size(whole.center() + vec2(0., (1. - open) * 16. - 20.), vec2(width, height));
        pane(ui, card, Pane { capture: Some(skin.blur().max(0.5)), tint: [0.03, 0.055, 0.085, 0.40 + 0.3 * skin.frost], ..skin.lens(32.) });
        ui.interact(card, Id::unique("dialog body"), Sense::click_and_drag());
        let mut child = ui.new_child(UiBuilder::new().max_rect(card.shrink2(vec2(24., 22.))));
        let ui = &mut child;
        let fresh = age < 0.5;
        let enter = |ui: &Ui, field: &egui::Response| field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let row = Rect::from_min_max(pos2(card.left() + 24., card.bottom() - 60.), pos2(card.right() - 24., card.bottom() - 22.));
        let mut buttons = |ui: &mut Ui, text: &str, id: &str, enabled: bool| {
            let ok = button(text, id).kind(Kind::Primary).height(38.).enabled(enabled);
            let w = ok.width(ui);
            let at = Rect::from_min_size(pos2(row.right() - w, row.top()), vec2(w, 38.));
            confirmed |= ok.at(ui, at).clicked();
            let cancel = button(tr("Anuluj", "Cancel"), "Cancel").height(38.);
            let w = cancel.width(ui);
            close |= cancel.at(ui, Rect::from_min_size(pos2(at.left() - w - 8., row.top()), vec2(w, 38.))).clicked();
        };
        match &mut dialog {
            Dialog::Prompt { title: text, hint, text: value, .. } => {
                title(ui, text);
                ui.add_space(12.);
                let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 42.));
                let input = field(ui, place, value, Field { id: "PromptText", label: hint, hint, limit: 500, lead: None });
                if fresh && !input.has_focus() {
                    input.request_focus();
                    let mut state = egui::TextEdit::load_state(ctx, input.id).unwrap_or_default();
                    let end = egui::text::CCursor::new(value.chars().count());
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                    state.store(ctx, input.id);
                }
                buttons(ui, tr("Zatwierdź", "OK"), "Confirm", !value.trim().is_empty());
                confirmed |= enter(ui, &input) && !value.trim().is_empty();
            }
            Dialog::Remove { name, .. } => {
                title(ui, tr("Usunąć playlistę?", "Delete playlist?"));
                ui.add_space(8.);
                words(ui, &trf!("„{name}” zniknie z biblioteki. Pliki na dysku zostają.", "“{name}” will disappear from the library. Files on the disk stay."), 14., Weight::Plain, MUTED);
                buttons(ui, tr("Usuń", "Delete"), "ConfirmRemove", true);
            }
            Dialog::Import { link } => {
                words(ui, tr("Importuj playlistę", "Import playlist"), 24., Weight::Semi, INK);
                ui.add_space(4.);
                words(ui, tr("Wklej link do publicznej playlisty. Lunora rozpozna serwis.", "Paste a link to a public playlist. Lunora will detect the service."), 14., Weight::Plain, MUTED);
                ui.add_space(14.);
                let mut x = ui.cursor().left();
                let y = ui.cursor().top();
                let key = import::playlist_key(link);
                let provider = key.as_deref().map_or("", import::provider);
                for (service, colour) in [
                    ("Spotify", Color32::from_rgb(104, 224, 152)),
                    ("Apple Music", Color32::from_rgb(255, 128, 149)),
                    ("YouTube Music", Color32::from_rgb(255, 104, 93)),
                    ("SoundCloud", Color32::from_rgb(255, 171, 99)),
                ] {
                    let text = layout(ctx, service, font(12.5, Weight::Semi), INK, 200., 1);
                    let chip = Rect::from_min_size(pos2(x, y), vec2(text.size().x + 34., 30.));
                    let on = !provider.is_empty() && (provider == service || provider == "YouTube" && service == "YouTube Music");
                    pane(ui, chip, Pane { radius: 15., film: if on { 0.2 } else { 0.07 }, rim: if on { 0.8 } else { 0.35 }, ..Default::default() });
                    ui.painter().circle_filled(pos2(chip.left() + 15., chip.center().y), 3.6, colour);
                    ui.painter().galley(pos2(chip.left() + 24., chip.center().y - text.size().y / 2.), text, INK);
                    x = chip.right() + 7.;
                }
                ui.add_space(44.);
                let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 42.));
                let input = field(ui, place, link, Field { id: "Link", label: tr("Link do playlisty", "Playlist link"), hint: "https://…", limit: 2048, lead: None });
                if fresh && !input.has_focus() {
                    input.request_focus();
                }
                ui.add_space(52.);
                let empty = link.trim().is_empty();
                let found = if empty { tr("Link do playlisty", "Playlist link") } else if key.is_none() { tr("Nie rozpoznano linku. Skopiuj link do całej playlisty.", "Link not recognized. Copy the link to the whole playlist.") } else { provider };
                words(ui, found, 13.5, Weight::Semi, if key.is_none() && !empty { WARM } else { skin.mint });
                ui.add_space(5.);
                note(
                    ui,
                    if provider == "SoundCloud" {
                        tr("Dodamy dostępne nagrania z tej listy z zachowaniem ich kolejności.", "The available recordings are added in their original order.")
                    } else {
                        tr("Lunora wyszuka odpowiedniki na SoundCloud. Publiczny podgląd może być niepełny. Brakujące utwory możesz dopasować ponownie.", "Lunora looks for matches on SoundCloud. The public preview may be incomplete. You can retry missing songs later.")
                    },
                );
                buttons(ui, tr("Importuj", "Import"), "ConfirmImport", key.is_some());
                confirmed |= enter(ui, &input) && key.is_some();
            }
        }
    });
    if confirmed {
        ctx.request_repaint();
        match dialog {
            Dialog::Prompt { text, then, .. } => app.answer(text, then),
            Dialog::Import { link } => {
                if let Some(key) = import::playlist_key(&link) {
                    app.import_list(key, false);
                }
            }
            Dialog::Remove { uid, .. } => app.remove_list(uid),
        }
    } else if !close {
        app.dialog = Some(dialog);
    }
}

fn tips(ctx: &Context, whole: Rect, blocked: bool) {
    let Some(tip) = ctx.data(|d| d.get_temp::<Tip>(Id::unique("tip"))) else { return };
    let since = Id::unique("tip since");
    let now = ctx.input(|i| i.time);
    if tip.pass != ctx.cumulative_pass_nr() || blocked || ctx.input(|i| i.pointer.any_down()) {
        ctx.data_mut(|d| d.insert_temp(since, now));
        return;
    }
    let rest = now - ctx.data(|d| d.get_temp::<f64>(since)).unwrap_or(now);
    if rest < 0.55 {
        ctx.request_repaint_after_secs(0.56 - rest as f32);
        return;
    }
    let shown = ((rest - 0.55) / 0.12).min(1.) as f32;
    if shown < 1. {
        ctx.request_repaint();
    }
    let skin = Skin::of(ctx);
    layer(ctx, "tips", whole, |ui| {
        ui.multiply_opacity(shown);
        let text = layout(ctx, &tip.text, font(12.5, Weight::Plain), INK, 300., 1);
        let size = text.size() + vec2(24., 13.);
        let above = tip.rect.top() - size.y - 8.;
        let y = if above > 8. { above } else { tip.rect.bottom() + 8. };
        let min: Pos2 = pos2((tip.rect.center().x - size.x / 2.).clamp(8., (whole.right() - size.x - 8.).max(8.)), y);
        let rect = Rect::from_min_size(min, size);
        pane(ui, rect, Pane { capture: Some(0.5), tint: [0.03, 0.055, 0.085, 0.6], shadow: 0.25, glow: 0., ..skin.lens(size.y / 2.) });
        ui.painter().galley(rect.min + vec2(12., 6.5), text, INK);
    });
}

