//! Around the picture: the tool strip on the left, and one row with the settings of the
//! tool in hand and the actions for the whole picture.
use super::docs::Doc;
use super::widgets::{check_item, context_menu, divider, icon_button, item, menu_button, menu_style, name, slider, switch};
use super::{Act, App, colors};
use crate::canvas::Turn;
use crate::paint::{FONTS, MAX_SIZE, Paint, TOOL_KEYS, Tool, Tools};
use crate::theme::{BAR_HEIGHT, Palette, icon, icons};
use egui::*;

const STRIP: f32 = 48.0;

/// Tool, icon, name, and what else there is to know.
const TOOLS: [(Tool, char, &str, &str); 10] = [
    (Tool::Select, icons::SELECT, "Select", ""),
    (Tool::Brush, icons::BRUSH, "Brush", ""),
    (Tool::Eraser, icons::ERASER, "Eraser", ""),
    (Tool::Picker, icons::PICKER, "Pick a colour from the picture", ""),
    (Tool::Fill, icons::FILL, "Fill", ""),
    (Tool::Text, icons::TEXT, "Text", ""),
    (Tool::Line, ' ', "Line", "Shift: straight"),
    (Tool::Arrow, ' ', "Arrow", "Shift: straight"),
    (Tool::Rect, icons::RECT, "Rectangle", "Shift: square"),
    (Tool::Ellipse, icons::ELLIPSE, "Ellipse", "Shift: circle"),
];

impl App {
    /// A picture tab: bars and canvas. `body` is everything below the tabs.
    pub(super) fn picture(&mut self, ui: &mut Ui, pal: &Palette, accent: Color32, acts: &mut Vec<Act>) {
        let body = ui.max_rect();
        let tab = &mut self.tabs[self.active];
        let id = Id::unique(("picture", tab.id));
        let Doc::Picture(p) = &mut tab.doc else { return };
        let row = body.with_max_y(body.top() + BAR_HEIGHT);
        let strip = Rect::from_min_max(row.left_bottom(), pos2(body.left() + STRIP, body.bottom()));
        ui.painter().rect_filled(row.union(strip), 0.0, pal.bg);
        strip_ui(&mut ui.new_child(UiBuilder::new().max_rect(strip.shrink2(vec2(6.0, 2.0)))), p, &mut self.tools, pal, accent);
        let line = Layout::left_to_right(Align::Center);
        let inner = row.shrink2(vec2(10.0, 0.0));
        row_ui(&mut ui.new_child(UiBuilder::new().max_rect(inner).layout(line)), p, &mut self.tools, pal, accent, acts);

        let area = Rect::from_min_max(strip.right_top(), body.max);
        if self.focus_editor {
            ui.memory_mut(|m| m.request_focus(id));
            if ui.memory(|m| m.has_focus(id)) {
                self.focus_editor = false;
            }
            ui.request_repaint();
        }
        let mut canvas = ui.new_child(UiBuilder::new().max_rect(area));
        let r = p.show(&mut canvas, id, &mut self.tools, pal, accent);
        context_menu(&r, |ui| {
            ui.set_min_width(220.0);
            let ctx = ui.ctx().clone();
            let some = p.has_selection();
            let mut row = |ui: &mut Ui, on: bool, glyph: char, text: &str, keys: &str| {
                let hit = ui.add_enabled_ui(on, |ui| item(ui, glyph, text, keys)).inner;
                self.focus_editor |= hit;
                hit
            };
            if row(ui, some, icons::CUT, "Cut", "Ctrl+X") {
                p.copy(&ctx);
                p.delete();
            }
            if row(ui, true, icons::COPY, if some { "Copy" } else { "Copy picture" }, "Ctrl+C") {
                acts.push(Act::CopyPicture);
            }
            if row(ui, true, icons::PASTE, "Paste", "Ctrl+V") {
                ctx.memory_mut(|m| m.request_focus(id));
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            if row(ui, some, icons::CROP, "Crop to selection", "") {
                p.crop(&ctx, &self.tools);
            }
            divider(ui);
            if row(ui, true, icons::SAVE_AS, "Save as…", "Ctrl+Shift+S") {
                acts.push(Act::SaveAs);
            }
        });
    }
}

fn strip_ui(ui: &mut Ui, p: &mut Paint, tools: &mut Tools, pal: &Palette, accent: Color32) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for (tool, glyph, label, more) in TOOLS {
        let on = tools.tool == tool;
        let color = if on { crate::theme::on_accent(accent) } else { pal.muted };
        let mut b = Button::new(icon(glyph).color(color)).min_size(vec2(36.0, 34.0)).frame_when_inactive(on);
        if on {
            b = b.fill(accent);
        }
        let r = name(&ui.add(b), label);
        if matches!(tool, Tool::Line | Tool::Arrow) {
            let (c, pen) = (r.rect.center(), Stroke::new(1.3, color));
            let tip = c + vec2(6.0, -6.0);
            ui.painter().line_segment([c + vec2(-6.0, 6.0), tip], pen);
            if tool == Tool::Arrow {
                ui.painter().line(vec![tip - vec2(7.0, 0.0), tip, tip + vec2(0.0, 7.0)], pen);
            }
        }
        let key = TOOL_KEYS.iter().find(|t| t.0 == tool).map_or("", |t| t.1.name());
        let tip = format!("{label} ({key}){}{more}", if more.is_empty() { "" } else { "\n" });
        if r.on_hover_text(tip).clicked() {
            p.take(ui.ctx(), tools, tool);
        }
    }
    ui.add_space(8.0);
    let (rect, r) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Colour"));
    let edge = if r.hovered() || r.has_focus() { pal.text } else { pal.border_strong };
    let [red, green, blue, _] = tools.color;
    ui.painter().rect(rect.shrink(4.0), 6.0, Color32::from_rgb(red, green, blue), Stroke::new(1.5, edge), StrokeKind::Outside);
    let r = r.on_hover_text("Colour");
    Popup::menu(&r)
        .align(RectAlign::RIGHT_START)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .frame(Frame::menu(ui.style()).inner_margin(10))
        .show(|ui| colors::show(ui, tools, pal));
}

/// A size in pixels: a slider for the hand, a number for exact ones.
fn size_ui(ui: &mut Ui, label: &str, value: &mut f32, most: f32, narrow: bool, pal: &Palette, accent: Color32) {
    let r = if narrow {
        ui.add(DragValue::new(value).range(1.0..=most).max_decimals(0).suffix(" px"))
    } else {
        ui.label(RichText::new(label).color(pal.muted));
        slider(ui, value, 1.0..=most, true, " px", pal, accent)
    };
    if most == MAX_SIZE {
        r.on_hover_text("Keys: [ and ]");
    }
}

fn row_ui(ui: &mut Ui, p: &mut Paint, tools: &mut Tools, pal: &Palette, accent: Color32, acts: &mut Vec<Act>) {
    let ctx = ui.ctx().clone();
    let width = ui.max_rect().width();
    let narrow = width < 640.0; // too little for sliders, and for words that icons can say
    ui.spacing_mut().slider_width = if width > 720.0 { 130.0 } else { 80.0 };
    match tools.tool {
        Tool::Brush | Tool::Eraser | Tool::Line | Tool::Arrow => size_ui(ui, "Size", &mut tools.size, MAX_SIZE, narrow, pal, accent),
        Tool::Rect | Tool::Ellipse => {
            switch(ui, &mut tools.filled, "Filled", pal, accent);
            ui.add_space(8.0);
            ui.add_enabled_ui(!tools.filled, |ui| size_ui(ui, "Line", &mut tools.size, MAX_SIZE, narrow, pal, accent));
        }
        Tool::Fill => {
            let r = ui.add(DragValue::new(&mut tools.tolerance).range(0..=255).prefix("Tolerance  "));
            r.on_hover_text("How different a neighbouring colour may be and still get filled");
        }
        Tool::Text => {
            let fonts = ComboBox::from_id_salt("font").selected_text(FONTS[tools.font].0).width(if narrow { 90.0 } else { 140.0 }).height(420.0).popup_style(menu_style.into());
            let muted = pal.muted;
            let fonts = fonts.icon(move |ui, place, _, _| {
                let font = FontId::new(9.0, FontFamily::Name("icons".into()));
                ui.painter().text(place.right_center(), Align2::RIGHT_CENTER, icons::DOWN, font, muted);
            });
            fonts.show_ui(ui, |ui| {
                for (i, (font, _)) in FONTS.iter().enumerate() {
                    if check_item(ui, tools.font == i, font, "") {
                        tools.font = i;
                    }
                }
            });
            ui.add_space(8.0);
            size_ui(ui, "Size", &mut tools.text_size, 400.0, narrow, pal, accent);
        }
        Tool::Select => {
            let some = p.has_selection();
            if ui.add_enabled(some, Button::new((icon(icons::CROP), "Crop"))).clicked() {
                p.crop(&ctx, tools);
            }
            if ui.add_enabled(some, Button::new("Delete")).clicked() {
                p.delete();
            }
        }
        Tool::Picker => drop(ui.label(RichText::new("Click a colour in the picture").color(pal.muted))),
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let down = icon(icons::DOWN).size(9.0).color(pal.muted);
        let picture = menu_button(Button::new(("Picture", down.clone()))).ui(ui, |ui| {
            ui.set_min_width(180.0);
            for (text, turn) in [
                ("Rotate right", Turn::Right),
                ("Rotate left", Turn::Left),
                ("Flip left to right", Turn::FlipAcross),
                ("Flip upside down", Turn::FlipDown),
            ] {
                if plain(ui, text) {
                    p.reshape(&ctx, tools, |c, _| c.turn(turn));
                }
            }
            divider(ui);
            if plain(ui, "Canvas size…") {
                acts.push(Act::PictureSize);
            }
            if plain(ui, "Clear") {
                p.clear(&ctx, tools);
            }
        });
        name(&picture.0, "Picture");
        ui.add_space(4.0);
        let copy = ui.add(if narrow { icon_button(icons::COPY) } else { Button::new((icon(icons::COPY), "Copy")) });
        if name(&copy, "Copy").on_hover_text("Copy the selection, or the whole picture (Ctrl+C)").clicked() {
            acts.push(Act::CopyPicture);
        }
        ui.add_space(4.0);
        if name(&ui.add_enabled(p.canvas.can_redo(), icon_button(icons::REDO)), "Redo").on_hover_text("Redo (Ctrl+Y)").clicked() {
            p.reshape(&ctx, tools, |c, _| c.redo());
        }
        if name(&ui.add_enabled(p.is_dirty() || p.canvas.can_undo(), icon_button(icons::UNDO)), "Undo").on_hover_text("Undo (Ctrl+Z)").clicked() {
            p.undo(&ctx, tools);
        }
        ui.add_space(6.0);
        let zoom = RichText::new(format!("{:.0}%", p.shown_zoom * 100.0)).color(pal.muted);
        let zoom = Button::new((zoom, down)).frame_when_inactive(false);
        let zoom = menu_button(zoom).ui(ui, |ui| {
            ui.set_min_width(210.0);
            if item(ui, icons::FIT, "Fit to window", "Ctrl+0") {
                p.fit();
            }
            for (text, keys, zoom) in [("50%", "", 0.5), ("100%", "Ctrl+1", 1.0), ("200%", "", 2.0), ("400%", "", 4.0)] {
                if check_item(ui, p.shown_zoom == zoom, text, keys) {
                    p.zoom_to(zoom);
                }
            }
            divider(ui);
            if item(ui, icons::ZOOM_IN, "Zoom in", "Ctrl++") {
                p.zoom_by(1.25);
            }
            if item(ui, icons::ZOOM_OUT, "Zoom out", "Ctrl+-") {
                p.zoom_by(0.8);
            }
        });
        name(&zoom.0, "Zoom").on_hover_text("Zoom. Ctrl+scroll works too.");
        let pic = p.canvas.pixels();
        if ui.available_width() > 90.0 {
            ui.label(RichText::new(format!("{} × {}", pic.w, pic.h)).color(pal.faint));
        }
    });
}

/// A menu row of a menu without icons.
fn plain(ui: &mut Ui, text: &str) -> bool {
    let hit = ui.button(text).clicked();
    if hit {
        ui.close();
    }
    hit
}
