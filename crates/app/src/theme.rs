//! How the interface looks, all of it. Nothing else in the program names a
//! colour, a size or a font.

use egui::{Color32, CornerRadius, FontId, Margin, Stroke, TextStyle, Visuals};

pub const ACCENT: Color32 = Color32::from_rgb(242, 184, 75);
pub const GOOD: Color32 = Color32::from_rgb(120, 200, 120);
pub const BAD: Color32 = Color32::from_rgb(236, 110, 92);
pub const QUIET: Color32 = Color32::from_rgb(160, 176, 186);
/// Behind a model that is being built
pub const STUDIO: Color32 = Color32::from_rgb(52, 62, 72);
/// Structure blocks, about as they are in materials.ron
pub const BLOCK: Color32 = Color32::from_rgb(226, 140, 232);
/// Behind words over a picture
pub const SHADE: Color32 = Color32::from_rgba_premultiplied(10, 15, 19, 190);
/// Over the voxels a click would change
pub const TOUCHED: Color32 = Color32::from_rgba_premultiplied(97, 74, 30, 90);
const PANEL: Color32 = Color32::from_rgba_premultiplied(20, 30, 38, 236);
const RAISED: Color32 = Color32::from_rgb(44, 60, 72);
const HOVERED: Color32 = Color32::from_rgb(60, 80, 95);
const TEXT: Color32 = Color32::from_rgb(232, 238, 240);

/// A colour for the world rather than the interface, in linear light.
pub fn light(c: Color32) -> [f32; 3] {
    let c = egui::Rgba::from(c);
    [c.r(), c.g(), c.b()]
}

pub fn apply(context: &egui::Context) {
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        let mut v = Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, RAISED);
        v.window_corner_radius = CornerRadius::same(8);
        v.selection.bg_fill = Color32::from_rgb(150, 105, 24);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        let round = CornerRadius::same(5);
        for (w, fill) in [
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVERED),
            (&mut v.widgets.active, HOVERED),
            (&mut v.widgets.open, RAISED),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.corner_radius = round;
            w.bg_stroke = Stroke::NONE;
        }
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
        style.visuals = v;
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.slider_width = 160.0;
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(18.0));
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
    });
}
