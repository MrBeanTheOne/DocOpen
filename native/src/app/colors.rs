//! The colour popup: swatches, colours used before, a field to pick from, and the hex code.
use crate::canvas::Px;
use crate::paint::{SWATCHES, Tools};
use crate::theme::Palette;
use egui::*;

const WIDTH: f32 = 8.0 * 24.0 + 7.0 * 4.0;

pub fn show(ui: &mut Ui, tools: &mut Tools, pal: &Palette) {
    ui.set_width(WIDTH);
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    for row in SWATCHES.chunks(8) {
        swatches(ui, row, &mut tools.color, pal);
    }
    if !tools.recent.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new("Recent").size(12.0).color(pal.faint));
        swatches(ui, &tools.recent, &mut tools.color, pal);
    }
    ui.add_space(6.0);

    // A grey has no hue, so remember the one that was picked for as long as the colour is ours.
    let memory = ui.scope_id().with("hsv");
    let mut hsv = ui.data(|d| d.get_temp::<(Px, [f32; 3])>(memory)).filter(|m| m.0 == tools.color).map_or_else(|| to_hsv(tools.color), |m| m.1);
    let before = hsv;
    let (rect, r) = ui.allocate_exact_size(vec2(WIDTH, 140.0), Sense::click_and_drag());
    if let Some(p) = r.interact_pointer_pos() {
        hsv[1] = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        hsv[2] = 1.0 - ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
    }
    r.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, "Shade"));
    let hue = solid(from_hsv([hsv[0], 1.0, 1.0]));
    gradient(ui, rect, [Color32::WHITE, hue, Color32::WHITE, hue]);
    gradient(ui, rect, [Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::BLACK, Color32::BLACK]);
    let at = pos2(rect.left() + hsv[1] * rect.width(), rect.bottom() - hsv[2] * rect.height());
    knob(ui, at, solid(from_hsv(hsv)));

    ui.add_space(6.0);
    let (rect, r) = ui.allocate_exact_size(vec2(WIDTH, 14.0), Sense::click_and_drag());
    if let Some(p) = r.interact_pointer_pos() {
        hsv[0] = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    }
    r.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, "Hue"));
    for i in 0..6 {
        let x = |i: usize| rect.left() + rect.width() * i as f32 / 6.0;
        let [a, b] = [i, i + 1].map(|i| solid(from_hsv([i as f32 / 6.0, 1.0, 1.0])));
        gradient(ui, Rect::from_x_y_ranges(x(i)..=x(i + 1), rect.y_range()), [a, b, a, b]);
    }
    knob(ui, pos2(rect.left() + hsv[0] * rect.width(), rect.center().y), solid(from_hsv([hsv[0], 1.0, 1.0])));
    if hsv != before {
        tools.color = from_hsv(hsv);
    }
    ui.data_mut(|d| d.insert_temp(memory, (tools.color, hsv)));

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        ui.painter().rect(rect, 6.0, solid(tools.color), Stroke::new(1.0, pal.border_strong), StrokeKind::Inside);
        ui.add_space(4.0);
        hex_field(ui, tools, pal);
    });
}

fn hex_field(ui: &mut Ui, tools: &mut Tools, pal: &Palette) {
    let id = ui.scope_id().with("hex");
    let [r, g, b, _] = tools.color;
    // While typing, half a code stays as it is; otherwise it follows the colour.
    let typed = ui.data(|d| d.get_temp::<String>(id)).filter(|_| ui.memory(|m| m.has_focus(id)));
    let mut text = typed.unwrap_or_else(|| format!("#{r:02X}{g:02X}{b:02X}"));
    let field = ui.add(TextEdit::singleline(&mut text).id(id).desired_width(92.0).font(TextStyle::Monospace).margin(Margin::symmetric(8, 4)).align(Align2::LEFT_CENTER).background_color(pal.button));
    field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Colour code"));
    if field.changed() && let Some(c) = parse(&text) {
        tools.color = c;
    }
    ui.data_mut(|d| d.insert_temp(id, text));
}

fn swatches(ui: &mut Ui, colors: &[Px], picked: &mut Px, pal: &Palette) {
    ui.horizontal(|ui| {
        for &c in colors {
            let (rect, r) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
            let on = *picked == c;
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, format!("Colour #{:02x}{:02x}{:02x}", c[0], c[1], c[2])));
            ui.painter().rect(rect.shrink(3.0), 4.0, solid(c), Stroke::new(1.0, pal.border_strong), StrokeKind::Inside);
            if on || r.hovered() || r.has_focus() {
                ui.painter().rect_stroke(rect.shrink(0.5), 6.0, Stroke::new(1.5, if on { pal.text } else { pal.muted }), StrokeKind::Inside);
            }
            if r.clicked() {
                *picked = c;
                ui.close();
            }
        }
    });
}

fn knob(ui: &Ui, at: Pos2, fill: Color32) {
    ui.painter().circle(at, 7.0, fill, Stroke::new(2.0, Color32::WHITE));
    ui.painter().circle_stroke(at, 8.0, Stroke::new(1.0, Color32::from_black_alpha(120)));
}

/// Corner colours: top left, top right, bottom left, bottom right.
fn gradient(ui: &Ui, rect: Rect, c: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (p, c) in [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()].into_iter().zip(c) {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    ui.painter().add(mesh);
}

fn solid(c: Px) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn parse(s: &str) -> Option<Px> {
    let s = s.trim().trim_start_matches('#');
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    let [_, r, g, b] = match s.len() {
        6 => v.to_be_bytes(),
        3 => [0, (v >> 8) as u8 * 17, (v >> 4 & 15) as u8 * 17, (v & 15) as u8 * 17],
        _ => return None,
    };
    Some([r, g, b, 255])
}

/// Hue, saturation, value; all from 0 to 1.
fn to_hsv(c: Px) -> [f32; 3] {
    let [r, g, b, _] = c.map(|v| v as f32 / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    let hue = if d == 0.0 {
        0.0
    } else if most == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if most == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [hue / 6.0, if most > 0.0 { d / most } else { 0.0 }, most]
}

fn from_hsv([h, s, v]: [f32; 3]) -> Px {
    let channel = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [channel(5.0), channel(3.0), channel(1.0), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_conversions() {
        assert_eq!(parse("#3b82F6"), Some([0x3b, 0x82, 0xf6, 255]));
        assert_eq!(parse(" f80 "), Some([255, 136, 0, 255]));
        assert_eq!([parse("#12"), parse("12345g"), parse(""), parse("+12345")], [None; 4]);
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(5) {
                    let c = [r as u8, g as u8, b as u8, 255];
                    assert_eq!(from_hsv(to_hsv(c)), c);
                }
            }
        }
    }
}
