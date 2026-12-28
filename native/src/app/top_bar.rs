//! The slim bar at the top: tabs, buttons, and their menus.
use super::docs::Doc;
use super::widgets::{check_item, choice, divider, icon_button, item, menu_button, menu_config, name, row};
use super::{Act, App};
use crate::theme::{Palette, icons};
use crate::update::{self, State};
use crate::{snip, state};
use egui::containers::menu::SubMenuButton;
use egui::*;

const MODE_ICONS: [char; 3] = [icons::SELECT, icons::SCREEN, icons::SCREENS];

impl App {
    pub(super) fn top_bar(&mut self, ui: &mut Ui, pal: &Palette, accent: Color32, acts: &mut Vec<Act>) {
        let bar = ui.max_rect();
        ui.painter().rect_filled(bar, 0.0, pal.bar);
        let buttons = bar.with_min_x(bar.right() - 152.0);
        ui.scope_builder(UiBuilder::new().max_rect(buttons).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            let more = menu_button(icon_button(icons::MORE)).ui(ui, |ui| self.menu(ui, acts)).0;
            if matches!(self.update, State::Ready(_)) {
                ui.painter().circle_filled(more.rect.right_top() + vec2(-7.0, 7.0), 3.5, accent);
            }
            name(&more, "Menu").on_hover_text("Menu");
            let stay = menu_config().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
            let shot = menu_button(icon_button(icons::CAMERA)).config(stay).ui(ui, |ui| self.snip_menu(ui, pal, accent, acts)).0;
            name(&shot, "Screenshot").on_hover_text("Screenshot");
            let new = menu_button(icon_button(icons::NEW)).ui(ui, |ui| {
                ui.set_min_width(210.0);
                if item(ui, icons::DOCUMENT, "Text", "Ctrl+N") {
                    acts.push(Act::New);
                }
                if item(ui, icons::PICTURE, "Picture…", "Ctrl+Shift+N") {
                    acts.push(Act::NewPicture);
                }
            });
            name(&new.0, "New").on_hover_text("New");
            if name(&ui.add(icon_button(icons::OPEN)), "Open").on_hover_text("Open (Ctrl+O)").clicked() {
                acts.push(Act::OpenDialog);
            }
        });
        let tabs = Rect::from_min_max(pos2(bar.left() + 8.0, bar.top() + 6.0), pos2(buttons.left() - 6.0, bar.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(tabs), |ui| self.tab_strip(ui, pal, accent, acts));
    }

    fn snip_menu(&self, ui: &mut Ui, pal: &Palette, accent: Color32, acts: &mut Vec<Act>) {
        ui.set_min_width(230.0);
        for ((mode, _, label), glyph) in snip::MODES.into_iter().zip(MODE_ICONS) {
            let keys = if mode == snip::Mode::Region { snip::HOTKEY } else { "" };
            if item(ui, glyph, label, keys) {
                acts.push(Act::Snip(mode));
            }
        }
        divider(ui);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Delay").color(pal.muted));
            let labels = snip::DELAYS.map(|s| if s == 0 { "None".into() } else { format!("{s} s") });
            let options: Vec<_> = snip::DELAYS.into_iter().zip(labels.iter().map(String::as_str)).collect();
            if let Some(secs) = choice(ui, state::snip_delay(&self.data), &options, pal, accent) {
                state::set_snip_delay(&self.data, secs);
            }
        });
        ui.add_space(4.0);
    }

    fn menu(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.set_min_width(230.0);
        if item(ui, icons::SAVE, "Save", "Ctrl+S") {
            acts.push(Act::Save);
        }
        if item(ui, icons::SAVE_AS, "Save as…", "Ctrl+Shift+S") {
            acts.push(Act::SaveAs);
        }
        divider(ui);
        ui.add_enabled_ui(!self.settings.recent.is_empty(), |ui| {
            let arrow = SubMenuButton::arrow_atom(None);
            let button = row(ui, icons::RECENT, "Recent files", "").right_text(arrow);
            SubMenuButton::from_button(button).ui(ui, |ui| {
                ui.set_max_width(420.0);
                for p in &self.settings.recent {
                    let title = p.file_name().unwrap_or_default().to_string_lossy();
                    let r = ui.add(row(ui, icons::of(p), &title, "").truncate());
                    if name(&r, &title).on_hover_text(p.display().to_string()).clicked() {
                        acts.push(Act::Open(p.clone()));
                        ui.close();
                    }
                }
                divider(ui);
                if item(ui, ' ', "Clear list", "") {
                    acts.push(Act::ClearRecent);
                }
            });
        });
        divider(ui);
        if matches!(self.tabs[self.active].doc, Doc::Text(..)) {
            if item(ui, icons::FIND, "Find…", "Ctrl+F") {
                acts.push(Act::Find(false));
            }
            if item(ui, icons::REPLACE, "Replace…", "Ctrl+H") {
                acts.push(Act::Find(true));
            }
            if check_item(ui, self.settings.word_wrap, "Word wrap", "Alt+Z") {
                self.settings.word_wrap ^= true;
            }
            divider(ui);
        }
        if item(ui, icons::SETTINGS, "Settings…", "") {
            acts.push(Act::Settings);
        }
        match &self.update {
            _ if !update::possible() => {}
            State::Ready(version) => {
                if item(ui, icons::UPDATE, &format!("Restart to update to {version}"), "") {
                    acts.push(Act::Update);
                }
            }
            State::Checking => _ = ui.add_enabled_ui(false, |ui| item(ui, icons::UPDATE, "Checking for updates…", "")),
            _ => {
                if item(ui, icons::UPDATE, "Check for updates", "") {
                    acts.push(Act::CheckUpdate);
                }
            }
        }
    }
}
