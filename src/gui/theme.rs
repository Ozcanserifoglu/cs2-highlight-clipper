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
/// The logo's darker orange.
pub const BRAND: Color32 = Color32::from_rgb(0xb4, 0x4a, 0x1f);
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

/// The logo mark: an orange rounded square with a white crosshair.
pub fn logo(ui: &mut Ui, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let k = size / 32.0;
    p.rect_filled(rect, CornerRadius::same((8.0 * k) as u8), BRAND);
    let c = rect.center();
    let stroke = Stroke::new(3.0 * k, ON_ACCENT);
    for (a, b) in [
        ((0.0, -10.0), (0.0, -4.0)),
        ((0.0, 4.0), (0.0, 10.0)),
        ((-10.0, 0.0), (-4.0, 0.0)),
        ((4.0, 0.0), (10.0, 0.0)),
    ] {
        p.line_segment(
            [c + Vec2::new(a.0, a.1) * k, c + Vec2::new(b.0, b.1) * k],
            stroke,
        );
    }
    for (x, y) in [
        (0.0, -10.0),
        (0.0, 10.0),
        (-10.0, 0.0),
        (10.0, 0.0),
        (0.0, -4.0),
        (0.0, 4.0),
        (-4.0, 0.0),
        (4.0, 0.0),
    ] {
        p.circle_filled(c + Vec2::new(x, y) * k, 1.5 * k, ON_ACCENT);
    }
    p.circle_filled(c, 2.2 * k, ON_ACCENT);
    resp
}

/// The logo as window icon pixels (`size` square, RGBA).
pub fn logo_pixels(size: u32) -> Vec<u8> {
    let mut px = vec![0u8; (size * size * 4) as usize];
    let k = size as f32 / 32.0;
    let inside = |x: f32, y: f32| {
        // Rounded square with radius 8 on a 32 grid.
        let r = 8.0;
        let cx = x.clamp(r, 32.0 - r);
        let cy = y.clamp(r, 32.0 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let cross = |x: f32, y: f32| {
        let (dx, dy) = (x - 16.0, y - 16.0);
        let arm = |a: f32, b: f32| a.abs() <= 1.5 && (4.0..=10.0).contains(&b.abs());
        let cap = |px: f32, py: f32| (dx - px).powi(2) + (dy - py).powi(2) <= 2.25;
        arm(dx, dy)
            || arm(dy, dx)
            || [
                (0.0, 4.0),
                (0.0, 10.0),
                (0.0, -4.0),
                (0.0, -10.0),
                (4.0, 0.0),
                (10.0, 0.0),
                (-4.0, 0.0),
                (-10.0, 0.0),
            ]
            .iter()
            .any(|&(a, b)| cap(a, b))
            || dx * dx + dy * dy <= 2.2 * 2.2
    };
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = ((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
            let i = ((y * size + x) * 4) as usize;
            let c = if !inside(fx, fy) {
                continue;
            } else if cross(fx, fy) {
                ON_ACCENT
            } else {
                BRAND
            };
            px[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), 255]);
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
