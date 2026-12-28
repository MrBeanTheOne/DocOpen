//! What an empty tab offers until something is typed: ways to begin, and recent files.
use super::{Act, App};
use crate::editor::PAD;
use crate::snip::Mode;
use crate::theme::{Palette, icon, icons};
use egui::*;
use std::path::Path;

const TILE: Vec2 = vec2(148.0, 68.0);
const GAP: f32 = 8.0;
const ROW: f32 = 30.0;

impl App {
    pub(super) fn start_page(&self, ui: &mut Ui, area: Rect, pal: &Palette, acts: &mut Vec<Act>) {
        // Where the text will be, next to the caret.
        let at = area.min + vec2(PAD + 5.0, 1.0);
        ui.painter().text(at, Align2::LEFT_TOP, "Start typing", FontId::monospace(self.settings.font_size), pal.faint);

        let width = (TILE.x * 3.0 + GAP * 2.0).min(area.width() - 60.0);
        if width < 220.0 || area.height() < 160.0 {
            return;
        }
        let fits = ((area.height() - 210.0) / ROW).max(0.0) as usize;
        let shown = &self.settings.recent[..self.settings.recent.len().min(fits)];
        let list = if shown.is_empty() { 0.0 } else { 46.0 + shown.len() as f32 * ROW };
        let all = Rect::from_center_size(area.center(), vec2(width, TILE.y + list));

        let tile = vec2((width - GAP * 2.0) / 3.0, TILE.y);
        for (i, (glyph, label, keys, act)) in [
            (icons::OPEN, "Open", "Ctrl+O", Act::OpenDialog),
            (icons::PICTURE, "New picture", "Ctrl+Shift+N", Act::NewPicture),
            (icons::CAMERA, "Screenshot", crate::snip::HOTKEY, Act::Snip(Mode::Region)),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(all.min + vec2(i as f32 * (tile.x + GAP), 0.0), tile);
            let r = ui.interact(rect, ui.scope_id().with(("start", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
            let hot = r.hovered() || r.has_focus();
            let edge = Stroke::new(1.0, if hot { pal.border_strong } else { pal.border });
            ui.painter().rect(rect, 8.0, if hot { pal.button } else { Color32::TRANSPARENT }, edge, StrokeKind::Inside);
            let font = FontId::new(18.0, FontFamily::Name("icons".into()));
            ui.painter().text(rect.center() - vec2(0.0, 11.0), Align2::CENTER_CENTER, glyph, font, if hot { pal.text } else { pal.muted });
            ui.painter().text(rect.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, label, FontId::proportional(13.0), pal.text);
            if r.on_hover_text(keys).clicked() {
                acts.push(act);
            }
        }
        if shown.is_empty() {
            return;
        }
        let list = all.min + vec2(0.0, TILE.y + 20.0);
        ui.painter().text(list + vec2(10.0, 0.0), Align2::LEFT_TOP, "Recent", FontId::proportional(12.0), pal.faint);
        for (i, path) in shown.iter().enumerate() {
            let rect = Rect::from_min_size(list + vec2(0.0, 26.0 + i as f32 * ROW), vec2(width, ROW));
            recent_row(ui, rect, i, path, pal, acts);
        }
    }
}

fn recent_row(ui: &mut Ui, rect: Rect, i: usize, path: &Path, pal: &Palette, acts: &mut Vec<Act>) {
    let title = path.file_name().unwrap_or_default().to_string_lossy();
    let r = ui.interact(rect, ui.scope_id().with(("recent", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Open {title}")));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 6.0, pal.button);
    }
    let line = |job: text::LayoutJob, room: f32| {
        let wrap = text::TextWrapping::truncate_at_width(room.max(0.0));
        ui.painter().layout_job(text::LayoutJob { wrap, ..job })
    };
    let text = |s: String, size, color| text::LayoutJob::simple_singleline(s, FontId::proportional(size), color);
    let width = rect.width();
    let glyph = icon(icons::of(path)).color(pal.faint);
    let glyph = WidgetText::from(glyph).into_galley(ui, None, f32::INFINITY, TextStyle::Body);
    let left = line(text(title.into_owned(), 14.0, pal.text), width * 0.6);
    let right = line(text(short_folder(path), 12.0, pal.faint), width - left.size().x - 66.0);
    let middle = |g: &Galley| rect.center().y - g.size().y / 2.0;
    ui.painter().galley(pos2(rect.left() + 10.0, middle(&glyph)), glyph, pal.faint);
    ui.painter().galley(pos2(rect.left() + 36.0, middle(&left)), left, pal.text);
    ui.painter().galley(pos2(rect.right() - 10.0 - right.size().x, middle(&right)), right, pal.faint);
    if r.clicked() {
        acts.push(Act::Open(path.to_owned()));
    }
    r.on_hover_text(path.display().to_string());
}

/// The end of a file's folder: the part that tells two files apart.
fn short_folder(path: &Path) -> String {
    let parts: Vec<_> = path.parent().into_iter().flat_map(Path::components).map(|c| c.as_os_str().to_string_lossy()).collect();
    match &parts[..] {
        [.., a, b] if parts.len() > 4 => format!("…\\{a}\\{b}"),
        _ => path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
    }
}
