//! Controls in the look of the mock-ups: dark, neutral surfaces, and colour only on what is switched on.
use eframe::egui::*;

pub const BG: Color32 = Color32::from_rgb(0x0E, 0x0F, 0x12);
pub const PANEL: Color32 = Color32::from_rgb(0x14, 0x15, 0x1A);
pub const CARD: Color32 = Color32::from_rgb(0x1A, 0x1B, 0x21);
pub const FIELD: Color32 = Color32::from_rgb(0x2A, 0x2C, 0x34);
/// The chosen one of several, and a button under the pointer.
pub const CHOSEN: Color32 = Color32::from_rgb(0x30, 0x32, 0x3B);
pub const HOVER: Color32 = Color32::from_rgb(0x34, 0x37, 0x42);
pub const EDGE: Color32 = Color32::from_rgb(0x3A, 0x3D, 0x47);
pub const LINE: Color32 = Color32::from_rgb(0x27, 0x29, 0x31);
/// The face of a keycap and the tile of the logo.
pub const KEY: Color32 = Color32::from_rgb(0x1D, 0x1F, 0x26);
pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF3, 0xF5);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0xA6, 0xB0);
pub const MINT: Color32 = Color32::from_rgb(0x8F, 0xF0, 0xD4);
pub const DARK: Color32 = Color32::from_rgb(0x0F, 0x15, 0x14);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xC2, 0x7A);
/// The colours the overlay writes CPU and GPU in.
pub const CPU: Color32 = Color32::from_rgb(0x7B, 0xA0, 0xF8);
pub const GPU: Color32 = Color32::from_rgb(0x62, 0xAF, 0xCB);
const CLOSE: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);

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
/// A title with something small at the right edge of its line.
pub fn title_with<R>(ui: &mut Ui, s: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(s).font(bold(15.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), right).inner
        })
        .inner;
    ui.add_space(2.0);
    r
}
pub fn muted(ui: &mut Ui, s: &str, size: f32) {
    ui.label(RichText::new(s).font(font(size)).color(MUTED));
}
/// A surface that holds things which belong together.
pub fn card() -> Frame {
    Frame::new().fill(CARD).stroke(Stroke::new(1.0, LINE)).corner_radius(12)
}

fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(radius + 2), Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
    }
}

/// A button that does something. `main`: the one thing the window is waiting for.
pub fn button(ui: &mut Ui, size: Vec2, text: &str, main: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let fill = if main {
        MINT
    } else if r.hovered() {
        HOVER
    } else {
        FIELD
    };
    let radius = if size.y > 34.0 { 8 } else { 6 };
    ui.painter().rect_filled(rect, CornerRadius::same(radius), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, bold(13.5), if main { DARK } else { TEXT });
    focus_ring(ui, &r, radius);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Several choices in one frame, as wide as the room there is. Returns the new choice.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, all: &[T], current: T, name: impl Fn(T) -> &'static str) -> Option<T> {
    segments(ui, vec2(ui.available_width(), 42.0), all, current, name)
}
/// The same in a given size. The chosen one is lighter, not coloured: colour is for what is switched on.
pub fn segments<T: Copy + PartialEq>(ui: &mut Ui, size: Vec2, all: &[T], current: T, name: impl Fn(T) -> &'static str) -> Option<T> {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(10), CARD, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let (inner, gap) = (rect.shrink(5.0), 4.0);
    let each = vec2((inner.width() - gap * (all.len() - 1) as f32) / all.len() as f32, inner.height());
    let mut inside = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)));
    inside.spacing_mut().item_spacing.x = gap;
    let mut picked = None;
    for &v in all {
        let (on, text) = (v == current, name(v));
        let (r, response) = inside.allocate_exact_size(each, Sense::click());
        if on || response.hovered() {
            inside.painter().rect_filled(r, CornerRadius::same(7), if on { CHOSEN } else { FIELD });
        }
        inside.painter().text(r.center(), Align2::CENTER_CENTER, text, bold(13.5), if on { TEXT } else { MUTED });
        focus_ring(&inside, &response, 7);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            picked = Some(v);
        }
    }
    picked
}

/// Page names in a row, the current one underlined. Returns the page that was clicked.
pub fn tabs<T: Copy + PartialEq>(ui: &mut Ui, all: &[(T, &str)], current: T) -> Option<T> {
    let mut picked = None;
    let line = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        for &(id, name) in all {
            let on = id == current;
            let g = ui.painter().layout_no_wrap(name.to_string(), bold(14.0), if on { TEXT } else { MUTED });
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
/// A short name with what it means under it, and a switch on the right.
pub fn switch_row(ui: &mut Ui, text: &str, note: &str, on: &mut bool) -> bool {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 48.0), Layout::right_to_left(Align::Center), |ui| {
        let changed = switch(ui, on, text);
        ui.add_space(8.0);
        two_lines(ui, text, note);
        changed
    })
    .inner
}
/// A name with a smaller, grey line under it. Both are cut short where the room ends.
pub fn two_lines(ui: &mut Ui, name: &str, detail: &str) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(((ui.available_height() - 38.0) / 2.0).max(0.0));
        ui.add(Label::new(RichText::new(name).font(font(14.0)).color(TEXT)).truncate());
        ui.add(Label::new(RichText::new(detail).font(font(12.0)).color(MUTED)).truncate());
    });
}
pub fn row<R>(ui: &mut Ui, h: f32, text: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(text).font(font(14.0)).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), right).inner
    })
    .inner
}

/// The name of a group of readings, in the colour the overlay writes it in.
pub fn group(ui: &mut Ui, name: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(rect.left_bottom() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM, name.to_uppercase(), bold(11.0), color);
}
/// A line that says why something is missing.
pub fn warning(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font(12.0)).color(WARN));
}

/// A name with a tick box on the right; the whole row can be clicked. `note`: why the overlay has nothing
/// to show for it on this computer.
pub fn check_row(ui: &mut Ui, name: &str, note: Option<&str>, on: &mut bool) -> bool {
    let width = ui.available_width();
    let note = note.map(|n| ui.painter().layout(n.to_string(), font(12.0), WARN, width - 26.0));
    let h = 30.0 + note.as_ref().map_or(0.0, |n| n.size().y + 2.0);
    let (rect, mut r) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, LINE));
    ui.painter().text(rect.left_top() + vec2(0.0, 15.0), Align2::LEFT_CENTER, name, font(14.0), TEXT);
    if let Some(n) = note {
        ui.painter().galley(rect.left_top() + vec2(0.0, 25.0), n, WARN);
    }
    let b = Rect::from_center_size(pos2(rect.right() - 9.0, rect.top() + 15.0), Vec2::splat(18.0));
    if *on {
        ui.painter().rect_filled(b, CornerRadius::same(5), MINT);
        let p = |x: f32, y: f32| b.min + vec2(x, y);
        ui.painter().add(Shape::line(vec![p(4.5, 9.5), p(7.8, 12.8), p(13.8, 5.8)], Stroke::new(2.0, DARK)));
    } else {
        let fill = if r.hovered() { FIELD } else { Color32::from_rgb(0x22, 0x24, 0x2B) };
        ui.painter().rect(b, CornerRadius::same(5), fill, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(b.expand(3.0), CornerRadius::same(7), Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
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
/// Words inside a line of text that lead somewhere. As tall as the text around them, so both stand on one line.
pub fn link(ui: &mut Ui, text: &str, size: f32) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(size), MINT);
    let (rect, r) = ui.allocate_exact_size(g.size(), Sense::click());
    if r.hovered() {
        ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, MINT));
    }
    ui.painter().galley(rect.min, g, TEXT);
    focus_ring(ui, &r, 3);
    r.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
/// A small button with only an outline, for something to the side of the main work.
pub fn pill(ui: &mut Ui, text: &str) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(12.5), TEXT);
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 24.0), Sense::click());
    let fill = if r.hovered() { FIELD } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, CornerRadius::same(12), fill, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, TEXT);
    focus_ring(ui, &r, 12);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn paint_keycap(ui: &Ui, rect: Rect, g: std::sync::Arc<Galley>, edge: Color32, face: Color32, depth: f32) {
    ui.painter().rect_filled(rect, CornerRadius::same(6), edge);
    let inner = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(1.0, depth));
    ui.painter().rect_filled(inner, CornerRadius::same(5), face);
    ui.painter().galley(inner.center() - g.size() / 2.0, g, TEXT);
}
/// A key drawn like a keycap.
pub fn keycap(ui: &mut Ui, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(12.5), TEXT);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 26.0), Sense::hover());
    paint_keycap(ui, rect, g, EDGE, KEY, 3.0);
}
/// A smaller, quieter keycap next to what the key does. `does`: said when the pointer rests on it.
pub fn key_hint(ui: &mut Ui, text: &str, does: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(12.0), MUTED);
    let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 24.0), Sense::hover());
    paint_keycap(ui, rect, g, EDGE, KEY, 2.0);
    r.on_hover_text(does);
}
/// A keycap that is pressed to give the key another meaning. `active`: it is waiting for the new key.
pub fn key_button(ui: &mut Ui, text: &str, active: bool, does: &str) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), bold(13.0), if active { MINT } else { TEXT });
    let (rect, r) = ui.allocate_exact_size(vec2((g.size().x + 20.0).max(40.0), 28.0), Sense::click());
    let edge = if active {
        MINT
    } else if r.hovered() {
        MUTED
    } else {
        EDGE
    };
    paint_keycap(ui, rect, g, edge, if r.hovered() && !active { HOVER } else { FIELD }, 3.0);
    focus_ring(ui, &r, 6);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{text}. {does}")));
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A slider in the look of the other controls, with a mark at `default`. A double click goes back to it.
pub fn slider(ui: &mut Ui, value: &mut u32, range: std::ops::RangeInclusive<u32>, step: u32, default: u32, name: &str, unit: &str) -> bool {
    row(ui, 36.0, name, |ui| {
        let (min, max) = (*range.start(), *range.end());
        let old = *value;
        let (text, _) = ui.allocate_exact_size(vec2(44.0, 20.0), Sense::hover());
        let (rect, mut r) = ui.allocate_exact_size(vec2(200.0, 24.0), Sense::click_and_drag());
        // the knob stays inside the widget at both ends
        let rail = Rect::from_center_size(rect.center(), vec2(rect.width() - 18.0, 6.0));
        let x_of = |v: u32| lerp(rail.x_range(), v.clamp(min, max).saturating_sub(min) as f32 / (max - min) as f32);
        let near = |v: f32| ((v - min as f32) / step as f32).round().max(0.0) as u32 * step + min;
        if r.double_clicked() {
            *value = default;
        } else if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on()) {
            *value = near(min as f32 + ((p.x - rail.left()) / rail.width()).clamp(0.0, 1.0) * (max - min) as f32).min(max);
        }
        if r.clicked() || r.drag_started() {
            r.request_focus();
        }
        if r.has_focus() {
            // the arrows move the knob, not the focus
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() }));
            let (less, more) = ui.input(|i| (i.num_presses(Key::ArrowLeft), i.num_presses(Key::ArrowRight)));
            *value = (*value + more as u32 * step).min(max).saturating_sub(less as u32 * step).max(min);
        }
        ui.painter().rect_filled(rail, CornerRadius::same(3), CHOSEN);
        ui.painter().rect_filled(Rect::from_min_max(rail.min, pos2(x_of(*value), rail.bottom())), CornerRadius::same(3), MINT);
        ui.painter().vline(x_of(default), rail.top() - 4.0..=rail.bottom() + 4.0, Stroke::new(2.0, MUTED));
        let knob = pos2(x_of(*value), rail.center().y);
        // a ring in the colour of the panel sets the knob off from the rail
        ui.painter().circle_filled(knob, 9.0, PANEL);
        ui.painter().circle_filled(knob, 6.0, Color32::WHITE);
        if r.has_focus() {
            ui.painter().circle_stroke(knob, 10.5, Stroke::new(1.5, Color32::WHITE));
        }
        ui.painter().text(text.right_center(), Align2::RIGHT_CENTER, format!("{value}{unit}"), font(14.0), TEXT);
        if *value != old {
            r.mark_changed();
        }
        r.widget_info(|| WidgetInfo::slider(true, *value as f64, name));
        let changed = r.changed();
        r.on_hover_cursor(CursorIcon::PointingHand);
        changed
    })
}

/// The name of a part of a list, with how many lines it has.
pub fn section(ui: &mut Ui, name: &str, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let at = rect.left_bottom() - vec2(0.0, 5.0);
    let end = ui.painter().text(at, Align2::LEFT_BOTTOM, name.to_uppercase(), bold(11.0), MUTED).right();
    ui.painter().text(pos2(end + 8.0, at.y), Align2::LEFT_BOTTOM, count.to_string(), bold(11.0), MUTED);
}
/// A small word next to a switch. `own`: it is the person's own choice, so it stands out.
pub fn tag(ui: &mut Ui, text: &str, own: bool) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(12.0), if own { MINT } else { MUTED });
    let pad = if own { 8.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 2.0 * pad, 20.0), Sense::hover());
    if own {
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, MINT), StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, TEXT);
}
/// The picture of a program, or the first letter of its name where it has none.
pub fn icon(ui: &mut Ui, picture: Option<&TextureHandle>, name: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(9), FIELD);
    match picture {
        Some(t) => Image::from_texture(load::SizedTexture::from_handle(t)).paint_at(ui, rect.shrink(4.0)),
        None => {
            let letter: String = name.chars().next().into_iter().flat_map(char::to_uppercase).collect();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, bold(14.0), MUTED);
        }
    }
}

/// The icon of the program, in the title bar.
pub fn logo(ui: &mut Ui, picture: &TextureHandle) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
    Image::from_texture(load::SizedTexture::from_handle(picture)).paint_at(ui, rect);
}
/// The same picture the window has as its icon, ready to be drawn.
pub fn logo_picture(ctx: &Context) -> TextureHandle {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/minitoring-64.png")).unwrap_or_default();
    // one clear pixel, should the picture ever fail to be read
    let image = match (icon.width as usize, icon.height as usize) {
        (0, _) | (_, 0) => ColorImage::filled([1, 1], Color32::TRANSPARENT),
        (w, h) => ColorImage::from_rgba_unmultiplied([w, h], &icon.rgba),
    };
    ctx.load_texture("logo", image, TextureOptions::LINEAR)
}
/// What a button of the title bar does to the window.
#[derive(Clone, Copy, PartialEq)]
pub enum WindowButton {
    Minimize,
    Close,
}
/// A button of the title bar, as tall as the bar. The window draws them itself: it has no frame from the system.
pub fn window_button(ui: &mut Ui, kind: WindowButton, name: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(44.0, ui.available_height()), Sense::click());
    let close = kind == WindowButton::Close;
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, if close { CLOSE } else { FIELD });
    }
    let (c, stroke) = (rect.center(), Stroke::new(1.2, if r.hovered() { Color32::WHITE } else { Color32::from_rgb(0xC9, 0xCC, 0xD4) }));
    if close {
        ui.painter().line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], stroke);
        ui.painter().line_segment([c + vec2(4.5, -4.5), c + vec2(-4.5, 4.5)], stroke);
    } else {
        ui.painter().line_segment([c + vec2(-5.0, 0.5), c + vec2(5.0, 0.5)], stroke);
    }
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    r.on_hover_text(name).clicked()
}
