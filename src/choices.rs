//! The one list of calendars or of task lists to choose from: in the
//! header's calendars menu, in “Move to list” and in every dropdown of a
//! calendar or a list. However many there are it stays inside the window:
//! they scroll, under a search, and stand under the account they are from,
//! so two of one name can be told apart.

use crate::controls;
use crate::ids;
use crate::model::*;
use crate::search::{search_hit, search_words};
use crate::settings::logos;
use crate::views::Menu;
use crate::{icons, rgb, theme, tr, trf};
use eframe::egui::{
    self, vec2, Align, Color32, Event, FontId, Key, Modifiers, Rect, RichText, Sense,
};

/// The search shows from this many on. Fewer are read at a glance, and a
/// field over them would only be in the way.
const SEARCH_FROM: usize = 8;
/// How tall the part that scrolls gets where the window has the room.
const MAX_H: f32 = 420.0;
/// How wide the rows get; a longer name ends in "…".
const MAX_W: f32 = 340.0;
/// About as tall as the menus' rows under the list are, until it is known.
const FOOT: f32 = 130.0;

struct Choice {
    id: u64,
    icon: String,
    color: Color32,
    name: String,
    /// its name where no account stands over it
    title: String,
}

struct Group {
    label: String,
    /// the service whose logo stands before the label; empty for a feed,
    /// None for what is on this computer
    service: Option<&'static str>,
    choices: Vec<Choice>,
}

pub struct Choices {
    /// task lists, not calendars
    lists: bool,
    groups: Vec<Group>,
}

/// How a row looks and what a click on it does.
#[derive(Clone, Copy, PartialEq)]
enum Rows {
    /// a menu's row with a tick box; the menu stays open
    Toggle,
    /// a menu's row, the picked one filled
    Pick,
    /// a dropdown's row, the picked one filled
    Drop,
}

/// Kept from pass to pass while the list is open.
#[derive(Clone, Default)]
struct State {
    query: String,
    /// the pass it was last drawn in
    pass: u64,
    /// not on screen yet: the search is still to get the keyboard
    opening: bool,
    /// the search takes the keyboard back
    grab: bool,
    /// how tall all the rows are, with nothing searched
    full: f32,
}

/// Whether such a list was drawn in this window in the last pass, so Esc
/// is its own.
pub fn is_open(ctx: &egui::Context) -> bool {
    let mark = ids::choices_shown().with(ctx.viewport_id());
    ctx.data(|d| d.get_temp::<u64>(mark))
        .is_some_and(|p| p + 1 >= ctx.cumulative_pass_nr())
}

/// Notes at a menu's end how much of it is under its list, if it has one,
/// which the list then leaves room for.
pub fn menu_ends(ui: &egui::Ui) {
    let bottom = ui.min_rect().bottom();
    ui.data_mut(|d| {
        if let Some(list) = d.remove_temp::<f32>(ui.scope_id().with("list bottom")) {
            d.insert_temp(ui.scope_id().with("list foot"), bottom - list);
        }
    });
}

/// The room for a menu above or below `button`, whichever is more.
pub fn room_beside(ctx: &egui::Context, button: Rect) -> f32 {
    let screen = ctx.content_rect();
    (button.top() - screen.top()).max(screen.bottom() - button.bottom()) - theme::space::ITEM
}

impl Choices {
    /// The calendars `keep` says yes to.
    pub fn calendars(data: &Data, keep: impl Fn(&Calendar) -> bool) -> Self {
        let all = data.calendars.iter().filter(|c| keep(c)).map(|c| {
            let choice = Choice {
                id: c.id,
                icon: icons::CIRCLE.into(),
                color: rgb(c.color),
                name: c.name.clone(),
                title: c.name.clone(),
            };
            (c.account, c.url.is_some(), choice)
        });
        Choices::new(data, false, all.collect())
    }

    /// The task lists, the Inbox first. `writable` leaves out lists that
    /// cannot take a task.
    pub fn lists(data: &Data, writable: bool) -> Self {
        let inbox = std::iter::once((0, None));
        let lists = (data.lists.iter())
            .filter(|l| !writable || !l.read_only)
            .map(|l| (l.id, l.account));
        let all = inbox.chain(lists).map(|(id, account)| {
            let (name, color, icon) = data.list_look(id);
            let title = data.list_title(id);
            let choice = Choice {
                id,
                icon: if icon.is_empty() {
                    icons::CIRCLE.into()
                } else {
                    icon
                },
                color: rgb(color),
                name: if id == 0 || name.trim().is_empty() {
                    title.clone()
                } else {
                    name
                },
                title,
            };
            (account, false, choice)
        });
        Choices::new(data, true, all.collect())
    }

    /// Grouped in the order of Settings › Calendars: feeds, then each
    /// account; before them what is only on this computer.
    fn new(data: &Data, lists: bool, all: Vec<(Option<u64>, bool, Choice)>) -> Self {
        let group = |label: String, service| Group {
            label,
            service,
            choices: vec![],
        };
        let mut groups = vec![
            group(tr("On this computer").into(), None),
            group(tr("Subscribed").into(), Some("")),
        ];
        groups.extend((data.accounts.iter()).map(|a| group(a.label(), Some(a.service()))));
        for (account, feed, choice) in all {
            let at = account.and_then(|id| data.accounts.iter().position(|a| a.id == id));
            let i = at.map_or(usize::from(feed), |i| i + 2);
            groups[i].choices.push(choice);
        }
        groups.retain(|g| !g.choices.is_empty());
        Choices { lists, groups }
    }

    /// Only the one, for something that can't be moved.
    pub fn only(mut self, id: u64) -> Self {
        for g in &mut self.groups {
            g.choices.retain(|c| c.id == id);
        }
        self.groups.retain(|g| !g.choices.is_empty());
        self
    }

    fn all(&self) -> impl Iterator<Item = &Choice> {
        self.groups.iter().flat_map(|g| &g.choices)
    }

    /// Whether the groups' names show. One group alone needs none.
    fn headed(&self) -> bool {
        self.groups.len() > 1
    }

    fn name<'a>(&self, c: &'a Choice) -> &'a str {
        if self.headed() {
            &c.name
        } else {
            &c.title
        }
    }

    /// A row with a tick box for each in the menu `m`, which may get `room`
    /// tall. Gives back the one clicked.
    pub fn toggles(
        &self,
        ui: &mut egui::Ui,
        m: &Menu,
        room: f32,
        on: impl Fn(u64) -> bool,
    ) -> Option<u64> {
        self.show(ui, Rows::Toggle, room, m.width(), &on)
    }

    /// A row for each in a menu beside another, `current` filled. Gives
    /// back the one picked.
    pub fn picks(&self, ui: &mut egui::Ui, m: &Menu, current: u64) -> Option<u64> {
        // it moves up as far as it needs to
        let room = ui.ctx().content_rect().height() - theme::space::ITEM;
        self.show(ui, Rows::Pick, room, m.width(), &|id| id == current)
    }

    /// A dropdown, `width` wide or as egui makes it.
    pub fn dropdown(
        &self,
        ui: &mut egui::Ui,
        salt: &str,
        width: Option<f32>,
        current: &mut u64,
    ) -> egui::Response {
        let is = *current;
        let now = self.groups.iter().find_map(|g| {
            let c = g.choices.iter().find(|c| c.id == *current)?;
            Some((g, c))
        });
        let shown = now.map_or(String::new(), |(_, c)| match self.lists {
            true => format!("{} {}", c.icon, c.title),
            false => c.title.clone(),
        });
        let twice = now.is_some_and(|(_, c)| self.all().filter(|o| o.title == c.title).count() > 1);
        let resp = self.combo(ui, salt, width, shown, |ui, room, wide| {
            if let Some(id) = self.show(ui, Rows::Drop, room, wide, &|id| id == is) {
                *current = id;
                ui.close();
            }
        });
        match now {
            Some((g, _)) if twice => resp.on_hover_text(&g.label),
            _ => resp,
        }
    }

    /// A dropdown where several can be picked; it stays open. Its first
    /// row, `none`, clears them.
    pub fn dropdown_many(
        &self,
        ui: &mut egui::Ui,
        salt: &str,
        none: &str,
        picked: &mut Vec<u64>,
    ) -> egui::Response {
        let names: Vec<String> = (self.all().filter(|c| picked.contains(&c.id)))
            .map(|c| format!("{} {}", c.icon, c.title))
            .collect();
        let shown = crate::dialogs::picked_text(&names, none);
        self.combo(ui, salt, None, shown, |ui, room, wide| {
            if controls::pick(ui, picked.is_empty(), none).clicked() {
                picked.clear();
            }
            if let Some(id) = self.show(ui, Rows::Drop, room, wide, &|id| picked.contains(&id)) {
                match picked.iter().position(|p| *p == id) {
                    Some(i) => {
                        picked.remove(i);
                    }
                    None => picked.push(id),
                }
            }
        })
    }

    /// The button of a dropdown, and `add` in the menu under it, given the
    /// room for it and how wide it is.
    fn combo(
        &self,
        ui: &mut egui::Ui,
        salt: &str,
        width: Option<f32>,
        shown: String,
        add: impl FnOnce(&mut egui::Ui, f32, f32),
    ) -> egui::Response {
        let mut b = egui::ComboBox::from_id_salt(salt)
            .selected_text(shown)
            // the list inside keeps to the room there is
            .height(f32::INFINITY)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        if let Some(w) = width {
            b = b.width(w);
        }
        let button = Rect::from_min_size(ui.cursor().min, vec2(1.0, controls::HEIGHT));
        let room = room_beside(ui.ctx(), button);
        let resp = b
            .show_ui(ui, |ui| {
                let wide = ui.min_rect().width();
                add(ui, room, wide);
            })
            .response;
        // for a picture, once the window behind has taken the keyboard
        if crate::testaid::get().show_pick.as_deref() == Some(salt)
            && ui.ctx().cumulative_frame_nr() == 40
        {
            egui::Popup::open_id(ui.ctx(), resp.id.with("popup"));
        }
        resp
    }

    /// Draws the search, where there are enough to search, and the rows.
    /// `room` is how tall the whole menu may get and `wide` how wide it is.
    fn show(
        &self,
        ui: &mut egui::Ui,
        rows: Rows,
        room: f32,
        wide: f32,
        on: &dyn Fn(u64) -> bool,
    ) -> Option<u64> {
        let ctx = ui.ctx().clone();
        let id = ui.scope_id().with("choices");
        let pass = ctx.cumulative_pass_nr();
        let mut s = ctx.data(|d| d.get_temp::<State>(id)).unwrap_or_default();
        if s.pass == 0 || s.pass + 1 < pass {
            // just opened: nothing is searched, and it starts at the top
            s = State {
                opening: true,
                ..Default::default()
            };
        }
        s.pass = pass;
        let mark = ids::choices_shown().with(ctx.viewport_id());
        ctx.data_mut(|d| d.insert_temp(mark, pass));

        let top = ui.min_rect().top();
        let frame = egui::Frame::popup(ui.style()).total_margin().sum();
        let screen = ctx.content_rect().size();
        let w = (self.width(ui, rows).min(MAX_W).max(wide))
            .min(screen.x - frame.x - theme::space::ITEM)
            .ceil();
        let mut hit = None;
        let mut entered = false;
        let was = s.query.clone();
        let search = self.all().count() >= SEARCH_FROM;
        if search {
            entered = self.search(ui, &mut s, rows, w);
        }
        let words = search_words(&s.query);

        let foot = match rows {
            Rows::Toggle => ui
                .data(|d| d.get_temp::<f32>(ui.scope_id().with("list foot")))
                .unwrap_or(FOOT),
            _ => 0.0,
        };
        let gap = ui.spacing().item_spacing.y;
        let start = ui.min_rect().bottom() + if search { gap } else { 0.0 };
        let start = start.max(ui.cursor().top());
        let left = room - frame.y - (start - top) - foot;
        // what is searched keeps the height of the whole list, so nothing
        // under it moves while someone types
        let full = if s.full > 0.0 { s.full } else { MAX_H };
        let h = full.min(MAX_H).min(left).max(64.0).ceil();
        let area = Rect::from_min_size(ui.cursor().min, vec2(w, h));
        let lead = ui.visuals().widgets.hovered.weak_bg_fill;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            // its handle always shows, so it is seen that there is more
            let bar = &mut ui.spacing_mut().scroll;
            bar.dormant_handle_opacity = 0.6;
            bar.floating_width = 4.0;
            bar.fade.strength = 1.0;
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("choices")
                .max_height(h)
                .auto_shrink(false);
            if s.opening || was != s.query {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            let out = scroll.show(ui, |ui| {
                ui.set_width(w);
                let mut first = None;
                for g in &self.groups {
                    let service = g.service.unwrap_or_default();
                    let found = (g.choices.iter())
                        .filter(|c| search_hit(&words, &[self.name(c), &g.label, service]));
                    for (i, c) in found.enumerate() {
                        if i == 0 && self.headed() {
                            self.heading(ui, rows, g);
                        }
                        // the row Enter goes to while the search has the keys
                        let under = ui.painter().add(egui::Shape::Noop);
                        let picked = on(c.id);
                        let r = self.row(ui, rows, c, picked, w);
                        let is_first = first.is_none();
                        first = first.or(Some(c.id));
                        if is_first && !words.is_empty() && (rows == Rows::Toggle || !picked) {
                            let shape =
                                egui::Shape::rect_filled(r.rect, theme::radius::CONTROL, lead);
                            ui.painter().set(under, shape);
                        }
                        if r.gained_focus() {
                            r.scroll_to_me(None);
                        }
                        if s.opening && picked && rows != Rows::Toggle {
                            let at_once = egui::style::ScrollAnimation::none();
                            r.scroll_to_me_animation(Some(Align::Center), at_once);
                        }
                        if r.clicked() {
                            hit = Some(c.id);
                        }
                    }
                }
                if first.is_none() {
                    let q = s.query.trim();
                    let none = if self.lists {
                        trf("No lists match “{}”", &[&q])
                    } else {
                        trf("No calendars match “{}”", &[&q])
                    };
                    let c = ui.visuals().weak_text_color();
                    let line = RichText::new(none).size(theme::size::SMALL).color(c);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| ui.add(egui::Label::new(line).wrap()));
                }
                if entered && !words.is_empty() {
                    hit = hit.or(first);
                }
            });
            if words.is_empty() {
                s.full = out.content_size.y;
            }
        });
        let bottom = ui.min_rect().bottom();
        ui.data_mut(|d| d.insert_temp(ui.scope_id().with("list bottom"), bottom));

        if !ui.is_sizing_pass() {
            // a click on a row takes the keyboard from the search, and
            // letters typed then would run shortcuts
            if search && ctx.memory(|m| m.focused()).is_none() {
                ctx.memory_mut(|m| m.request_focus(search_id(ui)));
            }
            s.opening = false;
        }
        if s.grab {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(id, s));
        hit
    }

    /// The search field. Says whether Enter was pressed in it.
    fn search(&self, ui: &mut egui::Ui, s: &mut State, rows: Rows, w: f32) -> bool {
        let id = search_id(ui);
        let focused = ui.memory(|m| m.focused());
        // the first Esc empties the field; only the next one closes the menu
        if !s.query.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            s.query.clear();
            s.grab = true;
        }
        if focused != Some(id) && !ui.is_sizing_pass() {
            // typed while a row has the keyboard: it goes on searching. A
            // space there ticks the row
            let typed = ui.input_mut(|i| {
                let mut typed = String::new();
                i.events.retain(|e| match e {
                    Event::Text(t) if !t.trim().is_empty() => {
                        typed.push_str(t);
                        false
                    }
                    _ => true,
                });
                typed
            });
            s.grab |= !typed.is_empty();
            s.query.push_str(&typed);
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
                s.query.pop();
                s.grab = true;
            }
        }
        // a menu that opens beside another as the arrow keys pass by leaves
        // them the keyboard
        s.grab |= s.opening && (rows != Rows::Pick || focused.is_none());
        let hint = if self.lists {
            tr("Search lists")
        } else {
            tr("Search calendars")
        };
        let len = s.query.chars().count();
        let r = ui.add(
            controls::search_box(&mut s.query, hint)
                .id(id)
                .margin(egui::Margin::symmetric(10, 5))
                .desired_width(w)
                // up and down go to the rows
                .event_filter(egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                }),
        );
        if !ui.is_sizing_pass() {
            crate::dialogs::grab_focus(ui, &r, len, &mut s.grab);
        }
        r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn row(&self, ui: &mut egui::Ui, rows: Rows, c: &Choice, on: bool, w: f32) -> egui::Response {
        let name = self.name(c);
        let look = (c.icon.as_str(), Some(c.color));
        let m = Menu::cut_to(w);
        let r = match rows {
            Rows::Toggle => m.toggle(ui, &mut on.clone(), look, name),
            Rows::Pick => m.pick(ui, on, look, name, ""),
            Rows::Drop => {
                let text = format!("{} {name}", c.icon);
                let b = controls::look_button(ui, on, &text, c.color).truncate();
                ui.add(b.min_size(vec2(w, 0.0)))
            }
        };
        if self.row_width(ui, rows, c) > w + 0.5 {
            r.on_hover_text(name)
        } else {
            r
        }
    }

    /// An account's logo and name over its rows.
    fn heading(&self, ui: &mut egui::Ui, rows: Rows, g: &Group) {
        const LOGO: f32 = 14.0;
        // the logo stands over the rows' icons, the label over their names
        let (gap, size) = match rows {
            Rows::Drop => (" ", egui::TextStyle::Button.resolve(ui.style()).size),
            _ => ("   ", theme::size::UI),
        };
        let icon = wide(ui, icons::CIRCLE, size);
        let label = wide(ui, &format!("{}{gap}|", icons::CIRCLE), size) - wide(ui, "|", size);
        ui.horizontal(|ui| {
            let lead = ui.spacing().button_padding.x + (icon - LOGO) / 2.0;
            ui.add_space(lead);
            ui.spacing_mut().item_spacing.x = label - icon + (icon - LOGO) / 2.0;
            let (r, _) = ui.allocate_exact_size(vec2(LOGO, LOGO), Sense::hover());
            let (behind, muted) = (ui.visuals().window_fill, ui.visuals().weak_text_color());
            match g.service {
                Some(service) => logos::paint(ui, r, service, behind, muted),
                None => {
                    let icon = if self.lists {
                        icons::LIST_TODO
                    } else {
                        icons::CALENDAR
                    };
                    let font = FontId::proportional(LOGO);
                    let at = egui::Align2::CENTER_CENTER;
                    ui.painter().text(r.center(), at, icon, font, muted);
                }
            }
            let text = RichText::new(&g.label)
                .size(theme::size::LABEL)
                .color(muted);
            ui.add(egui::Label::new(text).truncate().selectable(false));
        });
    }

    /// How wide the rows are with every name whole, whatever is searched.
    fn width(&self, ui: &egui::Ui, rows: Rows) -> f32 {
        let widest = |it: &mut dyn Iterator<Item = f32>| it.fold(0.0, f32::max);
        let names = widest(&mut self.all().map(|c| self.row_width(ui, rows, c)));
        let labels = if self.headed() {
            let size = theme::size::LABEL;
            widest(&mut self.groups.iter().map(|g| 40.0 + wide(ui, &g.label, size)))
        } else {
            0.0
        };
        names.max(labels)
    }

    fn row_width(&self, ui: &egui::Ui, rows: Rows, c: &Choice) -> f32 {
        let pad = 2.0 * ui.spacing().button_padding.x;
        let name = self.name(c);
        match rows {
            Rows::Toggle => Menu::toggle_width(ui, &c.icon, name),
            Rows::Pick => pad + wide(ui, &format!("{}   {name}", c.icon), theme::size::UI),
            Rows::Drop => {
                let font = egui::TextStyle::Button.resolve(ui.style());
                pad + wide(ui, &format!("{} {name}", c.icon), font.size)
            }
        }
    }
}

fn search_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("choices search")
}

fn wide(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    let font = FontId::proportional(size);
    let line = (ui.painter()).layout_no_wrap(text.to_string(), font, Color32::WHITE);
    line.size().x.ceil() + 1.0
}

#[cfg(test)]
mod tests;
