//! The tabs: showing, activating, closing and reordering them.
use super::docs::Tab;
use super::widgets::{context_menu, divider, gradient, item};
use super::{Act, App};
use crate::theme::{Palette, icons};
use egui::*;

const FADE: f32 = 28.0;

impl App {
    pub(super) fn tab_strip(&mut self, ui: &mut Ui, pal: &Palette, accent: Color32, acts: &mut Vec<Act>) {
        let height = ui.max_rect().height();
        let bars = scroll_area::ScrollBarVisibility::AlwaysHidden;
        let strip = ScrollArea::horizontal().id_salt("tabs").scroll_bar_visibility(bars).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut places = vec![];
                let mut dragged = None;
                for (i, t) in self.tabs.iter().enumerate() {
                    let r = tab_button(ui, t, i == self.active, height, pal, accent, i, acts);
                    if i == self.active && std::mem::take(&mut self.reveal_tab) {
                        r.scroll_to_me(None);
                    }
                    if r.drag_started_by(PointerButton::Primary) {
                        acts.push(Act::Activate(i));
                    }
                    if r.dragged_by(PointerButton::Primary) {
                        dragged = Some(i);
                    }
                    places.push(r.rect.center().x);
                    let (path, others) = (t.path.is_some(), self.tabs.len() > 1);
                    context_menu(&r, |ui| {
                        ui.set_min_width(190.0);
                        if item(ui, icons::CLOSE, "Close", "Ctrl+W") {
                            acts.push(Act::Close(i));
                        }
                        ui.add_enabled_ui(others, |ui| {
                            if item(ui, ' ', "Close others", "") {
                                acts.push(Act::CloseOthers(i));
                            }
                        });
                        divider(ui);
                        ui.add_enabled_ui(path, |ui| {
                            if item(ui, icons::COPY, "Copy path", "") {
                                acts.push(Act::CopyPath(i));
                            }
                            if item(ui, icons::OPEN, "Show in folder", "") {
                                acts.push(Act::Reveal(i));
                            }
                        });
                    });
                }
                // A dragged tab changes places with its neighbour once past the middle of it.
                if let (Some(i), Some(p)) = (dragged, ui.input(|i| i.pointer.latest_pos())) {
                    ui.set_cursor_icon(CursorIcon::Grabbing);
                    if i > 0 && p.x < places[i - 1] {
                        acts.push(Act::MoveTab(i, i - 1));
                    } else if places.get(i + 1).is_some_and(|x| p.x > *x) {
                        acts.push(Act::MoveTab(i, i + 1));
                    }
                }
            });
        });
        // Tabs that don't fit fade out on their side.
        let (seen, before) = (strip.inner_rect, strip.state.clamped_offset().x);
        let after = strip.content_size.x - seen.width() - before;
        let (bar, clear) = (pal.bar, Color32::TRANSPARENT);
        if before > 1.0 {
            gradient(ui, seen.with_max_x(seen.left() + FADE), [bar, clear, bar, clear]);
        }
        if after > 1.0 {
            gradient(ui, seen.with_min_x(seen.right() - FADE), [clear, bar, clear, bar]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tab_button(ui: &mut Ui, t: &Tab, active: bool, height: f32, pal: &Palette, accent: Color32, i: usize, acts: &mut Vec<Act>) -> Response {
    let color = if active { pal.text } else { pal.muted };
    let mut job = text::LayoutJob::simple_singleline(t.title.clone(), FontId::proportional(13.0), color);
    job.wrap = text::TextWrapping::truncate_at_width(170.0);
    let title = ui.painter().layout_job(job);
    let (_, rect) = ui.allocate_space(vec2(title.size().x + 44.0, height));
    // Known by its document, not its place, so it can move while it is held.
    let r = ui.interact(rect, Id::unique(("tab", t.id)), Sense::click_and_drag());
    r.widget_info(|| {
        let label = format!("{}{}", t.title, if t.dirty() { ", unsaved" } else { "" });
        WidgetInfo::selected(Role::Tab, true, active, label)
    });
    let x = ui.interact(Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(20.0, 20.0)), r.id.with("close"), Sense::click());
    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {}", t.title)));
    let hot = r.hovered() || x.hovered();
    let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
    if active {
        ui.painter().rect_filled(rect, round, pal.bg);
        let line = Rect::from_min_size(rect.left_top() + vec2(10.0, 0.0), vec2(rect.width() - 20.0, 2.0));
        ui.painter().rect_filled(line, 1.0, accent);
    } else if hot || r.has_focus() {
        ui.painter().rect_filled(rect, round, pal.button);
    }
    ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - title.size().y / 2.0), title, color);
    if t.dirty() && !x.hovered() {
        ui.painter().circle_filled(x.rect.center(), 3.5, accent);
    } else if active || hot {
        if x.hovered() {
            ui.painter().rect_filled(x.rect, 5.0, pal.press);
        }
        let font = FontId::new(9.0, FontFamily::Name("icons".into()));
        ui.painter().text(x.rect.center(), Align2::CENTER_CENTER, icons::CLOSE, font, if x.hovered() { pal.text } else { pal.muted });
    }
    if x.on_hover_text("Close (Ctrl+W)").clicked() || r.middle_clicked() {
        acts.push(Act::Close(i));
    } else if r.clicked() {
        acts.push(Act::Activate(i));
    }
    if r.dragged() { r } else { r.on_hover_text(t.hover()) }
}
