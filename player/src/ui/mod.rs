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
