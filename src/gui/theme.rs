//! Colours, style and the few custom widgets the app draws itself.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Response, RichText, Sense,
    Stroke, TextStyle, Ui, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(0x10, 0x12, 0x16);
pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x19, 0x1e);
pub const CARD: Color32 = Color32::from_rgb(0x1c, 0x20, 0x26);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x22, 0x27, 0x2e);
pub const LINE: Color32 = Color32::from_rgb(0x2b, 0x31, 0x3a);
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
pub const MUTED: Color32 = Color32::from_rgb(0x8d, 0x95, 0xa3);
pub const ACCENT: Color32 = Color32::from_rgb(0xff, 0x9f, 0x43);
pub const GREEN: Color32 = Color32::from_rgb(0x5f, 0xd3, 0x8d);
pub const BLUE: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
pub const RED: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
pub const PURPLE: Color32 = Color32::from_rgb(0xc0, 0x8c, 0xff);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(20.0, FontFamily::Proportional),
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
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.faint_bg_color = CARD;
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.28);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        let r = CornerRadius::same(6);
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
        v.widgets.inactive.bg_fill = CARD_HOVER;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x4a, 0x52, 0x5e));
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2c, 0x32, 0x3b);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.5);
    });
}

/// Colour for a 0..100 score.
pub fn score_color(score: f32) -> Color32 {
    if score >= 85.0 {
        ACCENT
    } else if score >= 70.0 {
        GREEN
    } else if score >= 55.0 {
        BLUE
    } else {
        MUTED
    }
}

/// Rounded block with the score in it.
pub fn score_badge(ui: &mut Ui, score: f32, size: Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let c = score_color(score);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), c.gamma_multiply(0.16));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, c.gamma_multiply(0.55)),
        egui::StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{score:.0}"),
        FontId::new(font, FontFamily::Proportional),
        c,
    );
    resp
}

/// Small pill with a tag name.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.14))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(color));
        });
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
    ui.add_space(6.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .small()
            .strong()
            .color(MUTED),
    );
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
        .stroke(Stroke::new(1.0, if selected { ACCENT } else { LINE }))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
}
