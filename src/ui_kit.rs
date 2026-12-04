//! Modern dark theme and hand-drawn widgets: cards, battery rings, an
//! animated segmented control, iOS-style switches, sliders and the
//! equalizer curve.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Margin, Mesh, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, TextStyle, Theme, Ui, Vec2,
    pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(11, 12, 16);
pub const CARD: Color32 = Color32::from_rgb(22, 24, 31);
pub const CARD_STROKE: Color32 = Color32::from_rgb(36, 39, 49);
pub const CONTROL: Color32 = Color32::from_rgb(33, 36, 46);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(43, 47, 60);
pub const ACCENT: Color32 = Color32::from_rgb(98, 132, 255);
pub const ACCENT_2: Color32 = Color32::from_rgb(168, 112, 255);
pub const TEXT: Color32 = Color32::from_rgb(237, 239, 244);
pub const MUTED: Color32 = Color32::from_rgb(138, 144, 160);
pub const GREEN: Color32 = Color32::from_rgb(52, 209, 120);
pub const ORANGE: Color32 = Color32::from_rgb(255, 176, 46);
pub const RED: Color32 = Color32::from_rgb(255, 82, 92);

/// Uses the system font (SF Pro) and applies the theme.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (key, path) in [("sf", "/System/Library/Fonts/SFNS.ttf"), ("sf-rounded", "/System/Library/Fonts/SFNSRounded.ttf")] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
        }
    }
    if fonts.font_data.contains_key("sf") {
        // SF first; egui's default fonts stay as a fallback (symbols).
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "sf".to_owned());
    }
    if fonts.font_data.contains_key("sf-rounded") {
        fonts.families.insert(
            FontFamily::Name("rounded".into()),
            vec!["sf-rounded".to_owned(), "sf".to_owned()],
        );
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::proportional(22.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;

        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = CONTROL;
        v.faint_bg_color = CONTROL;
        v.override_text_color = Some(TEXT);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(12);
        v.window_stroke = Stroke::new(1.0, CARD_STROKE);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = ACCENT;
        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = CornerRadius::same(10);
            state.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, CARD_STROKE);
        w.inactive.bg_fill = CONTROL;
        w.inactive.weak_bg_fill = CONTROL;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = CONTROL_HOVER;
        w.hovered.weak_bg_fill = CONTROL_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.5));
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.bg_fill = ACCENT;
        w.active.weak_bg_fill = ACCENT;
        w.active.bg_stroke = Stroke::NONE;
        w.open.bg_fill = CONTROL_HOVER;
        w.open.weak_bg_fill = CONTROL_HOVER;
    });
}

pub fn rounded(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("rounded".into()))
}

/// Card with rounded corners.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_STROKE))
        .corner_radius(18)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Small uppercase section label.
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).size(11.0).strong().color(MUTED));
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.5).color(MUTED));
}

pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.16))
        .corner_radius(255)
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, color);
                ui.label(RichText::new(text).size(11.5).strong().color(color));
            });
        });
}

/// Pill button; `primary` uses the accent color.
pub fn pill_button(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let (fill, color) = if primary { (ACCENT, Color32::WHITE) } else { (CONTROL, TEXT) };
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(color))
            .fill(fill)
            .corner_radius(255)
            .min_size(vec2(0.0, 32.0)),
    )
}

/// Selectable chip (EQ presets).
pub fn chip(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let (fill, color, stroke) = if selected {
        (ACCENT.gamma_multiply(0.22), Color32::WHITE, Stroke::new(1.0, ACCENT))
    } else {
        (CONTROL, TEXT, Stroke::NONE)
    };
    ui.add(
        egui::Button::new(RichText::new(text).size(12.5).color(color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(255)
            .min_size(vec2(0.0, 26.0)),
    )
}

/// Circular gradient badge (top of the headphones card).
pub fn gradient_badge(ui: &mut Ui, glyph: &str, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let mut mesh = Mesh::default();
    let c = rect.center();
    let r = size / 2.0;
    let n = 48;
    mesh.colored_vertex(c, ACCENT.lerp_to_gamma(ACCENT_2, 0.5));
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let pt = c + vec2(a.cos(), a.sin()) * r;
        // Diagonal gradient: blue top-left, violet bottom-right.
        let t = ((pt.x - rect.left()) + (pt.y - rect.top())) / (2.0 * size);
        mesh.colored_vertex(pt, ACCENT.lerp_to_gamma(ACCENT_2, t));
    }
    for i in 1..=n as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
    p.text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(size * 0.5), Color32::WHITE);
}

pub fn battery_color(level: u8, threshold: u8) -> Color32 {
    if level <= threshold {
        RED
    } else if level <= 40 {
        ORANGE
    } else {
        GREEN
    }
}

fn arc_points(center: Pos2, radius: f32, start: f32, sweep: f32) -> Vec<Pos2> {
    let steps = ((sweep.abs() / std::f32::consts::TAU) * 96.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = start + sweep * i as f32 / steps as f32;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect()
}

/// Animated battery ring with the percentage in the middle.
pub fn battery_ring(ui: &mut Ui, label: &str, level: Option<u8>, threshold: u8, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size + 22.0), Sense::hover());
    let p = ui.painter();
    let center = pos2(rect.center().x, rect.top() + size / 2.0);
    let width = 7.0;
    let radius = size / 2.0 - width;
    p.circle_stroke(center, radius, Stroke::new(width, CONTROL));

    let id = ui.scope_id().with(("ring", label));
    let target = level.map_or(0.0, |l| l as f32 / 100.0);
    let frac = ui.ctx().animate_value_with_time(id, target, 0.6);
    if let Some(l) = level {
        let color = battery_color(l, threshold);
        if frac > 0.005 {
            let start = -std::f32::consts::FRAC_PI_2;
            let pts = arc_points(center, radius, start, frac * std::f32::consts::TAU);
            // Rounded caps.
            p.circle_filled(pts[0], width / 2.0, color);
            p.circle_filled(*pts.last().unwrap(), width / 2.0, color);
            p.add(Shape::line(pts, Stroke::new(width, color)));
        }
        p.text(center, Align2::CENTER_CENTER, format!("{l}%"), rounded(17.0), TEXT);
    } else {
        p.text(center, Align2::CENTER_CENTER, "—", rounded(17.0), MUTED);
    }
    p.text(
        pos2(center.x, rect.bottom() - 8.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.5),
        MUTED,
    );
}

/// Segmented control with a sliding highlight. Returns the clicked option.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    id_salt: &str,
    options: &[(T, &str)],
    selected: Option<T>,
    enabled: bool,
    accent: Color32,
) -> Option<T> {
    let height = 36.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 12, CONTROL);
    let n = options.len().max(1) as f32;
    let seg_w = (rect.width() - 6.0) / n;
    let sel_index = selected.and_then(|s| options.iter().position(|(v, _)| *v == s));

    if let Some(i) = sel_index {
        let x = ui.ctx().animate_value_with_time(ui.scope_id().with((id_salt, "x")), i as f32, 0.2);
        let r = Rect::from_min_size(pos2(rect.left() + 3.0 + x * seg_w, rect.top() + 3.0), vec2(seg_w, height - 6.0));
        let fill = if enabled { accent } else { CONTROL_HOVER };
        p.rect_filled(r, 9, fill);
    }

    let mut clicked = None;
    for (i, (value, label)) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 3.0 + i as f32 * seg_w, rect.top() + 3.0), vec2(seg_w, height - 6.0));
        let resp = ui.interact(r, ui.scope_id().with((id_salt, i)), if enabled { Sense::click() } else { Sense::hover() });
        let is_sel = sel_index == Some(i);
        if enabled && resp.hovered() && !is_sel {
            p.rect_filled(r, 9, CONTROL_HOVER);
        }
        let color = if !enabled {
            MUTED.gamma_multiply(0.7)
        } else if is_sel {
            Color32::WHITE
        } else {
            TEXT
        };
        p.text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(12.5), color);
        if resp.clicked() {
            clicked = Some(*value);
        }
    }
    clicked
}

/// iOS-style on/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(46.0, 27.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.16);
    let p = ui.painter();
    let fill = CONTROL_HOVER.lerp_to_gamma(ACCENT, t);
    p.rect_filled(rect, 255, fill);
    let r = rect.height() / 2.0 - 3.0;
    let x = egui::lerp((rect.left() + 3.0 + r)..=(rect.right() - 3.0 - r), t);
    p.circle_filled(pos2(x, rect.center().y + 0.5), r, Color32::from_black_alpha(60));
    p.circle_filled(pos2(x, rect.center().y), r, Color32::WHITE);
    resp
}

/// Horizontal slider with a thick track and a white knob.
pub fn hslider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, width: f32, step: f32) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let knob_r = 9.0;
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 2.0 * knob_r, 6.0));
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        let mut v = lo + t * (hi - lo);
        if step > 0.0 {
            v = (v / step).round() * step;
        }
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let x = track.left() + t * track.width();
    let p = ui.painter();
    p.rect_filled(track, 255, CONTROL_HOVER);
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.max.y)), 255, ACCENT);
    let r = if resp.hovered() || resp.dragged() { knob_r + 1.0 } else { knob_r };
    p.circle_filled(pos2(x, rect.center().y + 1.0), r, Color32::from_black_alpha(70));
    p.circle_filled(pos2(x, rect.center().y), r, Color32::WHITE);
    resp
}

/// Vertical EQ band slider: fills from the 0 dB line.
pub fn eq_band_slider(ui: &mut Ui, value: &mut f32, range: f32, height: f32, enabled: bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(28.0, height), Sense::click_and_drag());
    let knob_r = 8.0;
    let track = Rect::from_center_size(rect.center(), vec2(4.0, height - 2.0 * knob_r));
    let to_y = |v: f32| track.bottom() - (v + range) / (2.0 * range) * track.height();
    if resp.double_clicked() {
        *value = 0.0;
        resp.mark_changed();
    } else if let Some(pos) = resp.interact_pointer_pos()
        && resp.dragged()
    {
        let t = ((track.bottom() - pos.y) / track.height()).clamp(0.0, 1.0);
        let v = ((-range + t * 2.0 * range) * 2.0).round() / 2.0;
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    let accent = if enabled { ACCENT } else { MUTED };
    let p = ui.painter();
    p.rect_filled(track, 255, CONTROL_HOVER);
    let (y0, yv) = (to_y(0.0), to_y(*value));
    p.rect_filled(Rect::from_min_max(pos2(track.left(), y0.min(yv)), pos2(track.right(), y0.max(yv))), 255, accent);
    let r = if resp.hovered() || resp.dragged() { knob_r + 1.0 } else { knob_r };
    p.circle_filled(pos2(rect.center().x, yv + 1.0), r, Color32::from_black_alpha(70));
    p.circle_filled(pos2(rect.center().x, yv), r, Color32::WHITE);
    p.circle_filled(pos2(rect.center().x, yv), 2.5, accent);
    resp
}

/// Draws the response curve of `gains` in `rect`, with a c1 → c2 gradient.
fn paint_response(p: &egui::Painter, rect: Rect, gains: &[f32; crate::eq::BANDS], c1: Color32, c2: Color32, width: f32, max_db: f32) {
    let to_y = |db: f32| rect.center().y - (db / max_db).clamp(-1.0, 1.0) * (rect.height() / 2.0);
    let n = ((rect.width() / 3.0) as usize).clamp(24, 160);
    let (f_lo, f_hi) = (20f32.ln(), 20_000f32.ln());
    let freqs: Vec<f32> = (0..n).map(|i| (f_lo + (f_hi - f_lo) * i as f32 / (n - 1) as f32).exp()).collect();
    let dbs = crate::eq::response_db(gains, &freqs);
    let x_of = |i: usize| rect.left() + rect.width() * i as f32 / (n - 1) as f32;
    let pts: Vec<Pos2> = dbs.iter().enumerate().map(|(i, &d)| pos2(x_of(i), to_y(d))).collect();
    let y0 = to_y(0.0);

    let mut fill = Mesh::default();
    let mut line = Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        let c = c1.lerp_to_gamma(c2, i as f32 / (n - 1) as f32);
        fill.colored_vertex(*pt, c.gamma_multiply(0.35));
        fill.colored_vertex(pos2(pt.x, y0), c.gamma_multiply(0.0));
        // Gradient line: a thin strip of triangles.
        line.colored_vertex(*pt + vec2(0.0, -width / 2.0), c);
        line.colored_vertex(*pt + vec2(0.0, width / 2.0), c);
    }
    for i in 0..(n as u32 - 1) {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        fill.add_triangle(a, b, c);
        fill.add_triangle(b, d, c);
        line.add_triangle(a, b, c);
        line.add_triangle(b, d, c);
    }
    p.add(Shape::mesh(fill));
    p.add(Shape::mesh(line));
}

/// Large equalizer curve with a reference grid.
pub fn eq_curve(ui: &mut Ui, gains: &[f32; crate::eq::BANDS], height: f32, enabled: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 12, BG);
    let inner = rect.shrink2(vec2(8.0, 6.0));
    let max_db = 15.0;
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        let y = inner.center().y - db / max_db * inner.height() / 2.0;
        let c = if db == 0.0 { CARD_STROKE } else { CARD_STROKE.gamma_multiply(0.6) };
        p.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], Stroke::new(1.0, c));
    }
    let (c1, c2) = if enabled { (ACCENT, ACCENT_2) } else { (MUTED, MUTED) };
    paint_response(p, inner, gains, c1, c2, 2.5, max_db);
}

/// Colors for each genre (index into `eq::GENRES`).
pub fn genre_colors(index: usize) -> (Color32, Color32) {
    match index {
        0 => (Color32::from_rgb(255, 64, 64), Color32::from_rgb(255, 150, 40)),  // Metal: fire
        1 => (Color32::from_rgb(255, 170, 50), Color32::from_rgb(240, 84, 110)), // Rock: amber
        _ => (Color32::from_rgb(40, 214, 255), Color32::from_rgb(214, 80, 255)), // Electronic: neon
    }
}

/// Gradient banner with the genre's name and description.
pub fn gradient_banner(ui: &mut Ui, title: &str, subtitle: &str, c1: Color32, c2: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let p = ui.painter();
    let (a, b) = (c1.gamma_multiply(0.85), c2.gamma_multiply(0.85));
    let r = 14.0;
    p.rect_filled(rect, r as u8, b);
    p.rect_filled(
        Rect::from_min_max(rect.min, pos2(rect.center().x, rect.bottom())),
        CornerRadius { nw: r as u8, sw: r as u8, ne: 0, se: 0 },
        a,
    );
    let mut mesh = Mesh::default();
    let g = Rect::from_min_max(pos2(rect.left() + r, rect.top()), pos2(rect.right() - r, rect.bottom()));
    mesh.colored_vertex(g.left_top(), a);
    mesh.colored_vertex(g.right_top(), b);
    mesh.colored_vertex(g.right_bottom(), b);
    mesh.colored_vertex(g.left_bottom(), a);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
    p.text(pos2(rect.left() + 16.0, rect.top() + 22.0), Align2::LEFT_CENTER, title, rounded(21.0), Color32::WHITE);
    p.text(
        pos2(rect.left() + 16.0, rect.top() + 45.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(12.0),
        Color32::from_white_alpha(225),
    );
}

/// Preset tile: name, subtitle and a mini curve.
pub fn preset_tile(ui: &mut Ui, preset: &crate::eq::GenrePreset, c1: Color32, c2: Color32, selected: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 96.0), Sense::click());
    let p = ui.painter();
    let t = ui.ctx().animate_bool_with_time(resp.id, selected, 0.18);
    let base = if resp.hovered() { CONTROL_HOVER } else { CONTROL };
    p.rect_filled(rect, 14, base.lerp_to_gamma(c1.gamma_multiply(0.22), t));
    if t > 0.0 {
        p.rect_stroke(rect, 14, Stroke::new(1.5, c1.gamma_multiply(t)), egui::StrokeKind::Inside);
    }
    p.text(pos2(rect.left() + 12.0, rect.top() + 18.0), Align2::LEFT_CENTER, preset.name, rounded(14.0), TEXT);
    p.text(
        pos2(rect.left() + 12.0, rect.top() + 36.0),
        Align2::LEFT_CENTER,
        preset.subtitle,
        FontId::proportional(10.5),
        MUTED,
    );
    if selected {
        let c = pos2(rect.right() - 16.0, rect.top() + 18.0);
        p.circle_filled(c, 8.0, c1);
        p.text(c, Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::WHITE);
    }
    let curve = Rect::from_min_max(pos2(rect.left() + 12.0, rect.top() + 52.0), pos2(rect.right() - 12.0, rect.bottom() - 10.0));
    let (a, b) = if selected || resp.hovered() { (c1, c2) } else { (c1.gamma_multiply(0.7), c2.gamma_multiply(0.7)) };
    paint_response(p, curve, &preset.gains, a, b, 2.0, 10.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Box with the expert's explanation.
pub fn tip_box(ui: &mut Ui, title: &str, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.35)))
        .corner_radius(14)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(title.to_uppercase()).size(10.5).strong().color(color));
            ui.label(RichText::new(text).size(12.5).color(TEXT));
        });
}

/// Pill button with a custom color.
pub fn pill_button_color(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(Color32::WHITE))
            .fill(color)
            .corner_radius(255)
            .min_size(vec2(0.0, 32.0)),
    )
}

/// Full-width selectable row with a check circle (Share Audio outputs).
pub fn select_row(ui: &mut Ui, title: &str, subtitle: &str, selected: bool, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let p = ui.painter();
    let t = ui.ctx().animate_bool_with_time(resp.id, selected, 0.15);
    let base = if resp.hovered() { CONTROL_HOVER } else { CONTROL };
    p.rect_filled(rect, 12, base.lerp_to_gamma(color.gamma_multiply(0.18), t));
    if t > 0.0 {
        p.rect_stroke(rect, 12, Stroke::new(1.0, color.gamma_multiply(t)), egui::StrokeKind::Inside);
    }
    p.text(pos2(rect.left() + 14.0, rect.top() + 16.0), Align2::LEFT_CENTER, title, FontId::proportional(13.5), TEXT);
    p.text(pos2(rect.left() + 14.0, rect.top() + 32.0), Align2::LEFT_CENTER, subtitle, FontId::proportional(10.5), MUTED);
    let c = pos2(rect.right() - 20.0, rect.center().y);
    if selected {
        p.circle_filled(c, 9.0, color);
        p.text(c, Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::WHITE);
    } else {
        p.circle_stroke(c, 8.5, Stroke::new(1.5, MUTED.gamma_multiply(0.7)));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Row with a title/subtitle on the left and custom controls on the right.
pub fn device_row(ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(CONTROL)
        .corner_radius(12)
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(title).size(13.5).color(TEXT));
                    ui.label(RichText::new(subtitle).size(10.5).color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
            });
        });
}

/// Label on the left, value on the right.
pub fn info_row(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).font(rounded(13.5)).color(color));
        });
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Detected as done.
    Done,
    /// Detected as not done yet.
    Missing,
    /// Can't be detected; the user does it.
    Manual,
}

/// Checklist line of the firmware update assistant.
pub fn check_row(ui: &mut Ui, state: Check, title: &str, detail: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
        let p = ui.painter();
        let c = r.center();
        match state {
            Check::Done => {
                p.circle_filled(c, 9.0, GREEN);
                p.text(c, Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::WHITE);
            }
            Check::Missing => {
                p.circle_stroke(c, 8.5, Stroke::new(1.5, ORANGE));
                p.text(c, Align2::CENTER_CENTER, "!", FontId::proportional(11.0), ORANGE);
            }
            Check::Manual => {
                p.circle_stroke(c, 8.5, Stroke::new(1.5, MUTED));
            }
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).size(13.0).color(TEXT));
            if !detail.is_empty() {
                ui.label(RichText::new(detail).size(11.0).color(MUTED));
            }
        });
    });
}

/// Small text button (links).
pub fn link(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ACCENT)).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
