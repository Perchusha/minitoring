//! Controls in the look of the mock-ups.
use eframe::egui::*;

pub const BG: Color32 = Color32::from_rgb(0x15, 0x1B, 0x20);
pub const FIELD: Color32 = Color32::from_rgb(0x20, 0x28, 0x2F);
pub const PANEL: Color32 = Color32::from_rgb(0x1B, 0x22, 0x28);
pub const HOVER: Color32 = Color32::from_rgb(0x2A, 0x34, 0x3C);
pub const EDGE: Color32 = Color32::from_rgb(0x46, 0x52, 0x5C);
pub const LINE: Color32 = Color32::from_rgb(0x2C, 0x36, 0x3E);
pub const TEXT: Color32 = Color32::from_rgb(0xEE, 0xF2, 0xF4);
pub const MUTED: Color32 = Color32::from_rgb(0xA9, 0xB4, 0xBC);
pub const MINT: Color32 = Color32::from_rgb(0x8F, 0xF0, 0xD4);
pub const DARK: Color32 = Color32::from_rgb(0x0F, 0x15, 0x19);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xC2, 0x7A);

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(bold(15.0)).color(TEXT));
    ui.add_space(2.0);
}

fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(radius + 2), Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
    }
}

pub fn button(ui: &mut Ui, size: Vec2, text: &str, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let fill = if selected {
        MINT
    } else if r.hovered() {
        HOVER
    } else {
        FIELD
    };
    ui.painter().rect(rect, CornerRadius::same(7), fill, Stroke::new(1.0, if selected { MINT } else { EDGE }), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font(14.0), if selected { DARK } else { TEXT });
    focus_ring(ui, &r, 7);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, text));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row of equal buttons, one of them chosen. Returns the new choice.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, all: &[T], current: T, name: fn(T) -> &'static str) -> Option<T> {
    let gap = 6.0;
    let w = (ui.available_width() - gap * (all.len() - 1) as f32) / all.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        all.iter().copied().filter(|&v| button(ui, vec2(w, 36.0), name(v), v == current).clicked()).last()
    })
    .inner
}

/// Page names in a row, the current one underlined. Returns the page that was clicked.
pub fn tabs<T: Copy + PartialEq>(ui: &mut Ui, all: &[(T, &str)], current: T) -> Option<T> {
    let mut picked = None;
    let line = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for &(id, name) in all {
            let on = id == current;
            let g = ui.painter().layout_no_wrap(name.to_string(), if on { bold(14.0) } else { font(14.0) }, if on { TEXT } else { MUTED });
            let (rect, r) = ui.allocate_exact_size(vec2(g.size().x, 34.0), Sense::click());
            ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, TEXT);
            if on {
                ui.painter().rect_filled(Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max), CornerRadius::ZERO, MINT);
            }
            focus_ring(ui, &r, 4);
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                picked = Some(id);
            }
        }
    });
    let full = line.response.rect;
    ui.painter().hline(full.left()..=full.left() + ui.available_width(), full.bottom() - 0.5, Stroke::new(1.0, LINE));
    picked
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> bool {
    let (rect, mut r) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let k = ui.ctx().animate_bool_with_time(r.id, *on, 0.1);
    ui.painter().rect_filled(rect, CornerRadius::same(12), if *on { MINT } else { EDGE });
    let x = lerp(rect.left() + 12.0..=rect.right() - 12.0, k);
    ui.painter().circle_filled(pos2(x, rect.center().y), 9.0, if *on { DARK } else { TEXT });
    focus_ring(ui, &r, 12);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
    let changed = r.changed();
    r.on_hover_cursor(CursorIcon::PointingHand);
    changed
}
/// Text on the left, switch on the right.
pub fn switch_row(ui: &mut Ui, text: &str, on: &mut bool) -> bool {
    row(ui, 34.0, text, |ui| switch(ui, on, text))
}
pub fn row<R>(ui: &mut Ui, h: f32, text: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(text).font(font(14.0)).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), right).inner
    })
    .inner
}

/// A name with a tick box on the right; the whole row can be clicked.
pub fn check_row(ui: &mut Ui, name: &str, on: &mut bool) -> bool {
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, LINE));
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, font(14.0), TEXT);
    let b = Rect::from_center_size(pos2(rect.right() - 9.0, rect.center().y), Vec2::splat(18.0));
    let fill = if *on {
        MINT
    } else if r.hovered() {
        HOVER
    } else {
        FIELD
    };
    ui.painter().rect(b, CornerRadius::same(4), fill, Stroke::new(1.0, if *on { MINT } else { EDGE }), StrokeKind::Inside);
    if *on {
        let p = |x: f32, y: f32| b.min + vec2(x, y);
        ui.painter().add(Shape::line(vec![p(4.5, 9.5), p(7.8, 12.8), p(13.8, 5.8)], Stroke::new(2.0, DARK)));
    }
    if r.has_focus() {
        ui.painter().rect_stroke(b.expand(3.0), CornerRadius::same(6), Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
    let changed = r.changed();
    r.on_hover_cursor(CursorIcon::PointingHand);
    changed
}
/// A button without a frame, greyed out when there is nothing for it to do.
pub fn text_button(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(13.0), if enabled { MINT } else { EDGE });
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 4.0, 28.0), if enabled { Sense::click() } else { Sense::hover() });
    if r.hovered() && enabled {
        ui.painter().hline(rect.left() + 2.0..=rect.right() - 2.0, rect.center().y + 8.0, Stroke::new(1.0, MINT));
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, TEXT);
    focus_ring(ui, &r, 4);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand).clicked()
    } else {
        false
    }
}

/// A key drawn like a keycap.
pub fn keycap(ui: &mut Ui, text: &str, active: bool) {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(13.0), if active { MINT } else { TEXT });
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::hover());
    let edge = if active { MINT } else { EDGE };
    ui.painter().rect_filled(rect, CornerRadius::same(6), edge);
    let face = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(1.0, 3.0));
    ui.painter().rect_filled(face, CornerRadius::same(5), BG);
    ui.painter().galley(face.center() - g.size() / 2.0, g, TEXT);
}

pub fn slider(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, step: f64, name: &str, unit: &str) -> bool {
    row(ui, 34.0, name, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(48.0, 20.0), Sense::hover());
        ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, format!("{value}{unit}"), font(14.0), TEXT);
        ui.spacing_mut().slider_width = 190.0;
        ui.add(Slider::new(value, range).step_by(step).show_value(false).trailing_fill(true)).changed()
    })
}
