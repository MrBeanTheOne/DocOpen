//! Small widgets shared by the whole window, so they look and behave the same everywhere.
use crate::theme::{self, Palette, icon, icons};
use egui::containers::menu::{self, MenuButton, MenuConfig};
use egui::*;
use std::ops::RangeInclusive;

pub fn icon_button(c: char) -> Button<'static> {
    Button::new(icon(c)).frame_when_inactive(false).min_size(vec2(32.0, 28.0))
}

/// Gives a widget a readable name for screen readers.
pub fn name(r: &Response, label: &str) -> Response {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    r.clone()
}

/// Corner colours: top left, top right, bottom left, bottom right.
pub fn gradient(ui: &Ui, rect: Rect, c: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (p, c) in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()].into_iter().zip(c) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
}

/// The one button a dialog expects to be pressed.
pub fn primary_button(ui: &mut Ui, text: &str, accent: Color32) -> bool {
    ui.add(Button::new(RichText::new(text).color(theme::on_accent(accent))).fill(accent)).clicked()
}

/// A number to drag along a rail, or to type in the box behind it. The rail is `slider_width` wide; with `log`, small
/// numbers get more of it.
pub fn slider(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f32>, log: bool, unit: &str, pal: &Palette, accent: Color32) -> Response {
    ui.scope(|ui| {
        // egui has one colour for the rail and the resting knob, so it does the work unseen and both are drawn here.
        let w = &mut ui.visuals_mut().widgets;
        for w in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active] {
            w.bg_fill = Color32::TRANSPARENT;
            w.fg_stroke.width = 0.0; // the number only takes the colour
        }
        let (width, end) = (ui.spacing().slider_width, ui.spacing().interact_size.y / 2.5); // egui stops the knob this far from the ends
        let r = ui.add(Slider::new(value, range.clone()).logarithmic(log).step_by(1.0).max_decimals(0).suffix(unit));

        let place = |v: f32| if log { v.ln() } else { v };
        let along = remap_clamp(place(*value), place(*range.start())..=place(*range.end()), end..=width - end);
        let knob = r.rect.left_center() + vec2(along, 0.0);
        let rail = Rect::from_center_size(r.rect.left_center() + vec2(width / 2.0, 0.0), vec2(width - end, 4.0));
        ui.painter().rect_filled(rail, 2.0, pal.press);
        ui.painter().rect_filled(rail.with_max_x(knob.x), 2.0, accent);
        let edge = if r.hovered() || r.has_focus() { Stroke::new(1.5, pal.text) } else { Stroke::NONE };
        ui.painter().circle(knob, 8.0, accent, edge);
        r
    })
    .inner
}

const SWITCH: Vec2 = vec2(36.0, 20.0);

/// Something that is on or off, with its name behind it.
pub fn switch(ui: &mut Ui, on: &mut bool, text: &str, pal: &Palette, accent: Color32) {
    let label = ui.painter().layout_no_wrap(text.into(), TextStyle::Body.resolve(ui.style()), pal.text);
    let (rect, r) = ui.allocate_exact_size(vec2(SWITCH.x + 8.0 + label.size().x, 28.0), Sense::click());
    flip(ui, &r, Align2::LEFT_CENTER.align_size_within_rect(SWITCH, rect), on, text, pal, accent);
    ui.painter().galley(pos2(rect.left() + SWITCH.x + 8.0, rect.center().y - label.size().y / 2.0), label, pal.text);
}

/// The same as a line in a list of settings: name and explanation left, switch right.
pub fn switch_row(ui: &mut Ui, on: &mut bool, text: &str, hint: &str, pal: &Palette, accent: Color32) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), if hint.is_empty() { 32.0 } else { 46.0 }), Sense::click());
    flip(ui, &r, Align2::RIGHT_CENTER.align_size_within_rect(SWITCH, rect), on, text, pal, accent);
    let font = TextStyle::Body.resolve(ui.style());
    if hint.is_empty() {
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, text, font, pal.text);
    } else {
        ui.painter().text(rect.left_center() - vec2(0.0, 1.0), Align2::LEFT_BOTTOM, text, font, pal.text);
        ui.painter().text(rect.left_center() + vec2(0.0, 2.0), Align2::LEFT_TOP, hint, FontId::proportional(12.0), pal.faint);
    }
}

fn flip(ui: &Ui, r: &Response, place: Rect, on: &mut bool, text: &str, pal: &Palette, accent: Color32) {
    if r.clicked() {
        *on ^= true;
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, text));
    let along = ui.ctx().animate_bool_responsive(r.id, *on);
    let hot = r.hovered() || r.has_focus();
    let edge = if *on { accent } else if hot { pal.text } else { pal.faint };
    ui.painter().rect(place, 10.0, if *on { accent } else { Color32::TRANSPARENT }, Stroke::new(1.0, edge), StrokeKind::Inside);
    let knob = pos2(egui::lerp(place.left() + 10.0..=place.right() - 10.0, along), place.center().y);
    let color = if *on { theme::on_accent(accent) } else if hot { pal.text } else { pal.muted };
    ui.painter().circle_filled(knob, if hot { 7.0 } else { 6.0 }, color);
}

/// A few options side by side in one strip, one of them on. Returns a newly picked one.
pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, now: T, options: &[(T, &str)], pal: &Palette, accent: Color32) -> Option<T> {
    let mut picked = None;
    Frame::new().fill(pal.button).corner_radius(7).inner_margin(2).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 26.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for &(value, label) in options {
                let on = value == now;
                let text = ui.painter().layout_no_wrap(label.into(), FontId::proportional(13.0), Color32::PLACEHOLDER);
                let (rect, r) = ui.allocate_exact_size(vec2(text.size().x + 20.0, 26.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
                let hot = r.hovered() || r.has_focus();
                if on || hot {
                    ui.painter().rect_filled(rect, 5.0, if on { accent } else { pal.press });
                }
                let color = if on { theme::on_accent(accent) } else if hot { pal.text } else { pal.muted };
                ui.painter().galley(rect.center() - text.size() / 2.0, text, color);
                if r.clicked() && !on {
                    picked = Some(value);
                }
            }
        });
    });
    picked
}

// --- menus ---

/// Rows as wide as the menu, with room around the text and no gaps between them.
pub fn menu_style(s: &mut Style) {
    menu::menu_style(s);
    s.spacing.button_padding = vec2(10.0, 4.0);
    s.spacing.item_spacing.y = 0.0;
    s.spacing.interact_size.y = 30.0;
    s.spacing.icon_spacing = 10.0;
}

pub fn menu_config() -> MenuConfig {
    MenuConfig::new().style(menu_style)
}

/// A button that opens a menu.
pub fn menu_button(button: Button<'_>) -> MenuButton<'_> {
    MenuButton::from_button(button).config(menu_config())
}

/// The menu of a right click.
pub fn context_menu(r: &Response, add: impl FnOnce(&mut Ui)) {
    Popup::context_menu(r).style(menu_style).show(add);
}

/// What a menu row looks like: icon, text, keys. A space for an icon keeps the text in line.
pub fn row<'a>(ui: &Ui, glyph: char, text: &'a str, keys: &'a str) -> Button<'a> {
    let glyph = match glyph {
        ' ' => icon(icons::CHECK).color(Color32::TRANSPARENT),
        _ => icon(glyph).color(ui.visuals().weak_text_color()),
    };
    Button::new((glyph, text)).gap(10.0).shortcut_text(keys)
}

/// One command of a menu. True when it was picked.
pub fn item(ui: &mut Ui, glyph: char, text: &str, keys: &str) -> bool {
    let r = ui.add(row(ui, glyph, text, keys));
    let hit = name(&r, text).clicked();
    if hit {
        ui.close();
    }
    hit
}

/// Something in a menu that is on or off. True when it was picked.
pub fn check_item(ui: &mut Ui, on: bool, text: &str, keys: &str) -> bool {
    let color = if on { ui.visuals().text_color() } else { Color32::TRANSPARENT };
    let r = ui.add(Button::new((icon(icons::CHECK).color(color), text)).gap(10.0).shortcut_text(keys));
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, text));
    if r.clicked() {
        ui.close();
    }
    r.clicked()
}

/// The line between groups of a menu, with a little air.
pub fn divider(ui: &mut Ui) {
    ui.add(Separator::default().spacing(9.0));
}
