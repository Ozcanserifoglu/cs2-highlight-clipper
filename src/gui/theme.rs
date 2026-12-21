//! Colours, style and the few custom widgets the app draws itself.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Response, RichText, Sense,
    Stroke, TextStyle, Ui, Vec2,
};

pub use egui_phosphor::regular as icon;

// The palette of csclipper.com: warm dark browns, cream text, orange.

/// Sidebar, the darkest layer.
pub const NAV: Color32 = Color32::from_rgb(0x12, 0x0d, 0x0a);
/// Page background (`--bg` on the site).
pub const BG: Color32 = Color32::from_rgb(0x17, 0x12, 0x0e);
/// Side panels (`--bg2`).
pub const PANEL: Color32 = Color32::from_rgb(0x22, 0x1a, 0x14);
/// Cards (`--card`).
pub const CARD: Color32 = Color32::from_rgb(0x2a, 0x20, 0x19);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x33, 0x27, 0x1e);
/// Borders (`--line`).
pub const LINE: Color32 = Color32::from_rgb(0x3d, 0x2f, 0x24);
/// Text (`--ink`).
pub const TEXT: Color32 = Color32::from_rgb(0xf1, 0xe4, 0xcc);
/// Secondary text (`--soft`).
pub const MUTED: Color32 = Color32::from_rgb(0xb3, 0x9d, 0x80);
/// Orange (`--accent`).
pub const ACCENT: Color32 = Color32::from_rgb(0xef, 0x7a, 0x45);
/// Text on orange.
pub const ON_ACCENT: Color32 = Color32::from_rgb(0xff, 0xf8, 0xef);
pub const GREEN: Color32 = Color32::from_rgb(0x9c, 0xc9, 0x6b);
/// Teal (`--teal`), for the second kind of highlight.
pub const BLUE: Color32 = Color32::from_rgb(0x5f, 0xb7, 0xc3);
pub const RED: Color32 = Color32::from_rgb(0xff, 0x6e, 0x5a);
pub const PURPLE: Color32 = Color32::from_rgb(0xd4, 0x9a, 0xe8);

/// The condensed bold face the site uses for headings and scores.
pub const HEAD: &str = "head";

/// Text in the heading face.
pub fn head(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .family(FontFamily::Name(HEAD.into()))
        .size(size)
}

pub fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let mut add = |name: &str, bytes: Vec<u8>| {
        fonts.font_data.insert(
            name.to_string(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
    };
    add(
        "barlow-latin",
        include_bytes!("../../assets/fonts/BarlowCondensed-Bold-latin.ttf").to_vec(),
    );
    add(
        "barlow-latin-ext",
        include_bytes!("../../assets/fonts/BarlowCondensed-Bold-latin-ext.ttf").to_vec(),
    );
    // The site's body text is the system font; on Windows that is Segoe UI.
    let body = [r"C:\Windows\Fonts\segoeui.ttf"]
        .iter()
        .find_map(|p| std::fs::read(p).ok());
    if let Some(bytes) = body {
        add("segoe", bytes);
    }
    let prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if fonts.font_data.contains_key("segoe") {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    let mut head_family = vec!["barlow-latin".to_string(), "barlow-latin-ext".to_string()];
    head_family.extend(prop);
    fonts
        .families
        .insert(FontFamily::Name(HEAD.into()), head_family);
    fonts
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.scroll.floating = true;
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(26.0, FontFamily::Name(HEAD.into())),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(14.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        );

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = PANEL;
        v.window_fill = CARD;
        v.extreme_bg_color = BG;
        v.faint_bg_color = CARD;
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        let r = CornerRadius::same(10);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.inactive.weak_bg_fill = CARD_HOVER;
        v.widgets.inactive.bg_fill = BG;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x3d, 0x2e, 0x23);
        v.widgets.hovered.bg_fill = BG;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.5);
    });
}

/// Colour for a 0..100 score: orange for the best, cream and teal below.
pub fn score_color(score: f32) -> Color32 {
    if score >= 80.0 {
        ACCENT
    } else if score >= 65.0 {
        Color32::from_rgb(0xf3, 0xa3, 0x7a)
    } else if score >= 50.0 {
        BLUE
    } else {
        MUTED
    }
}

/// The score as the site shows it: a big number in the heading face.
pub fn score_badge(ui: &mut Ui, score: f32, size: Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let c = score_color(score);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), BG);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{score:.0}"),
        FontId::new(font * 1.35, FontFamily::Name(HEAD.into())),
        c,
    );
    resp
}

/// The logo mark, drawn from the same shapes as the site's logo: a rounded
/// tile frame cut in two by one diagonal slice, the halves pushed apart like
/// in and out handles, with a play mark kept whole inside.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let px = (size * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
    let id = egui::Id::unique(("cs-clipper-logo", px));
    let tex = match ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        Some(t) => t,
        None => {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [px as usize, px as usize],
                &raster(px, mark_at),
            );
            let t =
                ui.ctx()
                    .load_texture(format!("logo-{px}"), image, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
    resp
}

/// The app icon as window icon pixels (`size` square, RGBA): the mark on a
/// dark rounded tile, so it shows on light and dark taskbars alike.
pub fn logo_pixels(size: u32) -> Vec<u8> {
    raster(size, |x, y| {
        if !in_rounded_rect(x, y, 0.0, 0.0, 100.0, 100.0, 22.0) {
            return None;
        }
        Some(mark_at((x - 14.0) / 0.72, (y - 14.0) / 0.72).unwrap_or(CARD))
    })
}

/// Colour of the mark at a point on a 100 by 100 grid, if the point is on it.
fn mark_at(x: f32, y: f32) -> Option<Color32> {
    // Play mark: (40, 31), (40, 69), (71, 50).
    if x >= 40.0 && (y - 50.0).abs() <= 19.0 * (71.0 - x) / 31.0 {
        return Some(ACCENT);
    }
    let frame = |x: f32, y: f32| {
        in_rounded_rect(x, y, 4.0, 4.0, 96.0, 96.0, 22.0)
            && !in_rounded_rect(x, y, 17.0, 17.0, 83.0, 83.0, 10.0)
    };
    // The slice runs up and to the right at 24 degrees through (50, 52) and
    // is 7 wide. The upper half slides 4.5 along it, the lower half 3 back.
    let (sin, cos) = 24f32.to_radians().sin_cos();
    let side = |x: f32, y: f32| (x - 50.0) * sin + (y - 52.0) * cos;
    let (ux, uy) = (x - cos * 4.5, y + sin * 4.5);
    let (lx, ly) = (x + cos * 3.0, y - sin * 3.0);
    if (side(ux, uy) < -3.5 && frame(ux, uy)) || (side(lx, ly) > 3.5 && frame(lx, ly)) {
        Some(TEXT)
    } else {
        None
    }
}

fn in_rounded_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if x < x0 || x > x1 || y < y0 || y > y1 {
        return false;
    }
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// Draws a shape given on a 100 grid into `size` square RGBA pixels, with
/// 4 by 4 samples a pixel so the edges come out smooth.
fn raster(size: u32, at: impl Fn(f32, f32) -> Option<Color32>) -> Vec<u8> {
    const N: u32 = 4;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let k = 100.0 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut hits) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..N {
                for sx in 0..N {
                    let fx = (x as f32 + (sx as f32 + 0.5) / N as f32) * k;
                    let fy = (y as f32 + (sy as f32 + 0.5) / N as f32) * k;
                    if let Some(c) = at(fx, fy) {
                        r += c.r() as u32;
                        g += c.g() as u32;
                        b += c.b() as u32;
                        hits += 1;
                    }
                }
            }
            let Some(r) = r.checked_div(hits) else {
                continue;
            };
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[
                r as u8,
                (g / hits) as u8,
                (b / hits) as u8,
                (hits * 255 / (N * N)) as u8,
            ]);
        }
    }
    px
}

/// Small round pill with a tag name, as on the site. One widget, so a
/// wrapping row moves it to the next line whole.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    let (fill, ink) = if color == MUTED {
        (PANEL, TEXT)
    } else {
        (color.gamma_multiply(0.22), color)
    };
    let font = TextStyle::Small.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let pad = Vec2::new(8.0, 3.0);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + pad * 2.0, Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(99), fill);
    p.galley(rect.min + pad, galley, ink);
}

/// Badge colour for each highlight kind.
pub fn kind_color(kind: cs2_clipper::detect::HighlightKind) -> Color32 {
    use cs2_clipper::detect::HighlightKind as K;
    match kind {
        K::Clutch => PURPLE,
        K::MultiKill => ACCENT,
        K::Peek => GREEN,
        K::Kill => MUTED,
    }
}

pub fn tag_color(tag: &str) -> Color32 {
    match tag {
        "wide swing" | "peek" | "counter-strafe" => GREEN,
        "one-tap" | "headshot" | "fast reaction" => ACCENT,
        "pre-aim" | "flick" => BLUE,
        _ => MUTED,
    }
}

/// Section title in small caps style.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(head(text.to_uppercase(), 17.0).color(MUTED));
}

/// Labelled 0..1 bar used for the score breakdown.
pub fn meter(ui: &mut Ui, label: &str, value: f32, weight: f32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [72.0, 18.0],
            egui::Label::new(RichText::new(label).color(MUTED)),
        );
        let width = (ui.available_width() - 90.0).max(60.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), LINE);
        let mut fill = rect;
        fill.set_width(rect.width() * value.clamp(0.0, 1.0));
        p.rect_filled(fill, CornerRadius::same(4), score_color(value * 100.0));
        ui.label(RichText::new(format!("{:.0}", value * 100.0)).strong());
        ui.label(
            RichText::new(format!("×{:.0}%", weight * 100.0))
                .small()
                .color(MUTED),
        );
    });
}

pub fn card_frame(selected: bool, hovered: bool) -> Frame {
    Frame::new()
        .fill(if hovered || selected {
            CARD_HOVER
        } else {
            CARD
        })
        .stroke(Stroke::new(
            1.0,
            if selected {
                ACCENT.gamma_multiply(0.8)
            } else {
                LINE
            },
        ))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(12))
}

/// Big filled button for the one main action on a screen.
pub fn primary(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    let text: egui::WidgetText = text.into();
    egui::Button::new(text.color(ON_ACCENT).strong())
        .fill(ACCENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(0.0, 36.0))
}

/// One entry of the sidebar: icon, label, and an accent bar when selected.
pub fn nav_item(ui: &mut Ui, glyph: &str, label: &str, selected: bool) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let label_text = label.to_string();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label_text)
    });
    let p = ui.painter();
    if selected || resp.hovered() {
        p.rect_filled(
            rect,
            CornerRadius::same(8),
            if selected { CARD_HOVER } else { CARD },
        );
    }
    if selected {
        let bar = egui::Rect::from_min_size(
            rect.left_top() + Vec2::new(0.0, 9.0),
            Vec2::new(3.0, rect.height() - 18.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), ACCENT);
    }
    let color = if selected { TEXT } else { MUTED };
    p.text(
        rect.left_center() + Vec2::new(16.0, 0.0),
        egui::Align2::LEFT_CENTER,
        glyph,
        FontId::proportional(18.0),
        if selected { ACCENT } else { MUTED },
    );
    p.text(
        rect.left_center() + Vec2::new(44.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.5),
        color,
    );
    resp
}

/// Title and a muted line under it, at the top of a screen.
pub fn header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.vertical(|ui| {
        ui.label(head(title, 34.0));
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).color(MUTED));
        }
    });
}

/// Rounded card with a border, the building block of the screens.
pub fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(14))
}

/// Round numbered step marker, or a check mark when done.
pub fn step_dot(ui: &mut Ui, n: usize, done: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    let p = ui.painter();
    let c = if done { GREEN } else { MUTED };
    p.circle_filled(rect.center(), 11.0, c.gamma_multiply(0.18));
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if done {
            icon::CHECK.to_string()
        } else {
            n.to_string()
        },
        FontId::proportional(12.0),
        c,
    );
}

#[cfg(test)]
mod logo_tests {
    use super::*;

    #[test]
    fn mark_has_both_colours_and_a_cut() {
        assert_eq!(mark_at(50.0, 50.0), Some(ACCENT));
        assert_eq!(mark_at(50.0, 10.0), Some(TEXT));
        assert_eq!(mark_at(50.0, 90.0), Some(TEXT));
        assert_eq!(mark_at(2.0, 2.0), None);
        // The slice crosses the left side of the frame near y = 74.
        assert_eq!(mark_at(10.0, 73.0), None);
    }

    #[test]
    fn icon_pixels_fill_a_rounded_tile() {
        let px = logo_pixels(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        assert_eq!(px[3], 0, "corner stays clear");
        let mid = ((32 * 64 + 32) * 4) as usize;
        assert_eq!(px[mid + 3], 255);
    }
}
