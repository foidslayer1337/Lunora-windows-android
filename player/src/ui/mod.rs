//! What is on the screen.
mod pages;
mod shell;
mod widgets;

use egui::{Context, FontData, FontDefinitions, FontFamily, FontId, TextStyle, Visuals};

use crate::platform;
pub use shell::{Frame, draw};

/// Fonts and the style of the few stock widgets.
pub fn prepare(ctx: &Context, extra: &[(&'static [u8], u32, String)]) {
    let main = platform::main_font();
    let mut fonts = FontDefinitions::empty();
    for (family, weight) in [("plain", 400.), ("semi", 600.), ("bold", 700.)] {
        let mut data = FontData::from_static(main);
        // Letters for small sizes. Segoe has another drawing for large ones.
        data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", if family == "bold" { 28. } else { 14. })]);
        fonts.font_data.insert(family.into(), std::sync::Arc::new(data));
        let list = std::iter::once(family.to_owned()).chain(extra.iter().map(|e| e.2.clone())).collect();
        fonts.families.insert(if family == "plain" { FontFamily::Proportional } else { FontFamily::Name(family.into()) }, list);
    }
    for (data, index, name) in extra {
        fonts.font_data.insert(name.clone(), std::sync::Arc::new(FontData::from_blob(std::sync::Arc::new(*data), *index)));
    }
    fonts.families.insert(FontFamily::Monospace, fonts.families[&FontFamily::Proportional].clone());
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        o.sync_window_theme = false;
    });
    ctx.all_styles_mut(|style| {
        style.visuals = Visuals::dark();
        style.visuals.override_text_color = Some(widgets::INK);
        style.visuals.panel_fill = egui::Color32::TRANSPARENT;
        style.visuals.extreme_bg_color = egui::Color32::TRANSPARENT;
        style.visuals.text_cursor.stroke.width = 1.5;
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = egui::vec2(8., 0.);
        for text in [TextStyle::Body, TextStyle::Button] {
            style.text_styles.insert(text, FontId::proportional(14.));
        }
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 7.;
        style.spacing.scroll.floating_width = 4.;
        style.spacing.scroll.bar_inner_margin = 2.;
        style.spacing.scroll.bar_outer_margin = 2.;
        style.spacing.scroll.floating_allocated_width = 0.;
        style.spacing.scroll.foreground_color = true;
        style.spacing.scroll.dormant_handle_opacity = 0.0;
        style.spacing.scroll.active_handle_opacity = 0.35;
        style.spacing.scroll.interact_handle_opacity = 0.55;
        style.spacing.scroll.dormant_background_opacity = 0.;
        style.spacing.scroll.active_background_opacity = 0.;
        style.spacing.scroll.interact_background_opacity = 0.;
        style.spacing.scroll.fade.strength = 0.;
    });
}

/// Find fonts for letters the main one lacks, such as Japanese titles. True when some were added.
pub fn missing_glyphs(ctx: &Context, fonts: &mut Vec<(&'static [u8], u32, String)>) -> bool {
    let mut added = false;
    for c in widgets::new_letters() {
        if ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(14.), c)) {
            continue;
        }
        if let Some(font) = platform::extra_font(c).filter(|f| fonts.len() < 6 && fonts.iter().all(|k| k.2 != f.2)) {
            fonts.push(font);
            added = true;
        }
    }
    if added {
        prepare(ctx, fonts);
    }
    added
}

/// Textures that live outside of the cover cache.
#[cfg(windows)]
pub fn forget_pictures(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<egui::TextureHandle>(egui::Id::unique("mark")));
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
    use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    use crate::app::{App, Hub};
    use crate::library;

    /// Repeatable, so that a failure can be found again.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % sides
        }
    }

    fn read(shape: &egui::Shape, texts: &mut std::collections::BTreeSet<String>) {
        match shape {
            egui::Shape::Text(text) => drop(texts.insert(text.galley.text().to_owned())),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, texts)),
            _ => {}
        }
    }

    /// Presses everything in random order. A panic in the interface would close the program.
    fn play_with_it(seed: u64) {
        unsafe { std::env::set_var("LUNORA_SILENT", "1") };
        let folder = std::env::temp_dir().join(format!("lunora-ui-{}-{seed}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut opened = library::open(&folder).unwrap();
        for (n, length) in [0, 1, 40].into_iter().enumerate() {
            let songs = (0..length).map(|i| library::Song { name: format!("Song {i}"), artist: "Kto".into(), file_path: format!("/nie/ma/{n}-{i}.mp3"), duration_ms: i * 1000, ..Default::default() });
            let missing = vec![library::Missing { key: "yt:a#0".into(), name: "x".into(), ..Default::default() }];
            opened.library.playlists.push(library::Playlist { name: format!("List {n}"), songs: songs.collect(), missing, ..Default::default() });
        }
        let (hub, inbox) = Hub::new(|| {});
        let mut app = App::new(folder.clone(), opened, hub);
        let ctx = Context::default();
        super::prepare(&ctx, &[]);
        ctx.enable_accesskit();
        let mut dice = Dice(seed);
        let (mut events, mut time) = (vec![], 0.);
        let mut size = vec2(1120., 760.);
        let mut texts = std::collections::BTreeSet::new();
        let (mut pressed, mut seen) = (0, std::collections::BTreeSet::new());
        for _ in 0..2500 {
            while let Ok(job) = inbox.try_recv() {
                job(&mut app);
            }
            app.tick();
            time += 0.05;
            let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)), time: Some(time), focused: true, events: std::mem::take(&mut events), ..Default::default() };
            let english = crate::language::english();
            let mut output = ctx.run_ui(input, |ui| drop(super::draw(&mut app, ui, 1.)));
            // A press can change the language in the middle of a frame.
            let settled = english && crate::language::english();
            for shape in output.shapes.iter().filter(|_| settled) {
                read(&shape.shape, &mut texts);
            }
            ctx.tessellate(std::mem::take(&mut output.shapes), 1.);
            output.textures_delta.clear();
            let nodes = output.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default();
            if settled {
                texts.extend(nodes.iter().filter_map(|(_, n)| n.label()).map(str::to_owned));
            }
            // Dialogs of the system and the network stay out of this.
            let avoid = ["FilesNav", "RunSearch", "FeedRefresh", "ConfirmImport", "RetryMissing", "ShareDiscord"];
            let usable: Vec<_> = nodes.iter().filter(|(_, n)| !n.is_disabled() && !n.author_id().is_some_and(|id| avoid.contains(&id))).collect();
            let ask = |action, id, data| Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node: id, data });
            match dice.roll(10) {
                0..=5 => {
                    let buttons: Vec<_> = usable.iter().filter(|(_, n)| n.supports_action(Action::Click)).collect();
                    if !buttons.is_empty() {
                        let (id, node) = buttons[dice.roll(buttons.len())];
                        seen.extend(node.author_id().map(str::to_owned));
                        events.push(ask(Action::Click, *id, None));
                        pressed += 1;
                    }
                }
                6 => {
                    let sliders: Vec<_> = usable.iter().filter(|(_, n)| n.supports_action(Action::SetValue)).collect();
                    if !sliders.is_empty() {
                        events.push(ask(Action::SetValue, sliders[dice.roll(sliders.len())].0, Some(ActionData::NumericValue(dice.roll(130) as f64 - 10.))));
                    }
                }
                7 => {
                    let keys = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Escape, Key::F, Key::F11, Key::Space, Key::Tab, Key::Delete];
                    let key = keys[dice.roll(keys.len())];
                    events.extend([true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }));
                }
                8 => {
                    let at = pos2(dice.roll(size.x as usize) as f32, dice.roll(size.y as usize) as f32);
                    let button = [PointerButton::Primary, PointerButton::Secondary][dice.roll(2)];
                    events.push(Event::PointerMoved(at));
                    // The search field and the file button do not take part.
                    if at.y > 190. && !(at.x < 240. && at.y > size.y - 110.) {
                        events.extend([true, false].map(|pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE }));
                    }
                }
                _ => size = [vec2(1120., 760.), vec2(860., 600.), vec2(2560., 1440.), vec2(300., 200.)][dice.roll(4)],
            }
        }
        // The sound thread has a language of its own in tests, and its only message here is about the missing files.
        let fine = ["Język · Language", "Plik został przeniesiony lub usunięty."];
        let polish: Vec<_> = texts.iter().filter(|t| !fine.contains(&t.as_str()) && (crate::language::only_polish(t) || t.contains(|c| "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ„".contains(c)))).collect();
        assert!(texts.len() > 40 && polish.is_empty(), "{} English texts, Polish among them: {polish:?}", texts.len());
        assert!(pressed > 1000 && seen.len() > 30, "{pressed} presses of {seen:?}");
        app.close();
        std::thread::sleep(Duration::from_millis(50));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_language_is_kept_and_leaves_the_library_alone() {
        unsafe { std::env::set_var("LUNORA_SILENT", "1") };
        let folder = std::env::temp_dir().join(format!("lunora-language-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut opened = library::open(&folder).unwrap();
        assert_eq!(opened.library.language, "", "the system decides at first");
        opened.library.playlists.push(library::Playlist { name: "Płasko".into(), ..Default::default() });
        let (hub, _inbox) = Hub::new(|| {});
        let mut app = App::new(folder.clone(), opened, hub);
        app.set_language("en");
        assert_eq!(crate::language::tr("Ustawienia", "Settings"), "Settings");
        app.close();
        // Waits for the last write to the disk.
        drop(app);
        let opened = library::open(&folder).unwrap();
        assert_eq!((opened.library.language.as_str(), opened.library.playlists[0].name.as_str()), ("en", "Płasko"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_breaks_in_random_use_1() {
        play_with_it(1);
    }
    #[test]
    fn nothing_breaks_in_random_use_2() {
        play_with_it(2);
    }
    #[test]
    fn nothing_breaks_in_random_use_3() {
        play_with_it(3);
    }
}
