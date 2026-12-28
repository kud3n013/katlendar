//! The dialog that finds a place: a search that answers as you type, and
//! a map whose pin can be put anywhere, which looks up the address there.
//! With Google the places found are a list and there is no map, as
//! Google's terms ask (see [`google`]).
//!
//! Keys: the arrows go through the results and Enter takes one; Enter
//! again uses the place. Esc closes the results, then the dialog.

use eframe::egui::{self, vec2, Align, Key, Layout, Modifiers, RichText};

use super::osm::{self, Answer, Ask, Found};
use super::widget::{self, world, MapView};
use super::{google, Source};
use crate::model::{one_line, MapProvider, Place};
use crate::{icons, theme, tr, trf};

/// How the dialog was closed.
pub enum Closed {
    /// with this place, or none when its words were cleared
    Use(Option<Place>),
    Cancel,
}

#[derive(Clone)]
struct Picker {
    /// what is typed in the search box
    query: String,
    /// the line the place is saved as
    text: String,
    pin: Option<(f64, f64)>,
    view: MapView,
    /// the results are shown under the search box
    listing: bool,
    results: Vec<Found>,
    /// the result the arrow keys are on
    sel: usize,
    /// the address at the pin, being looked up
    reverse: Option<Ask>,
    /// why the address at the pin could not be had, until something else is asked
    trouble: Option<String>,
    /// where places are looked up
    src: Source,
    /// Google's id for the place, when places come from Google
    place_id: Option<String>,
    /// the words were there when the dialog opened, so they are looked up at once
    at_once: bool,
    focus: bool,
    /// the frame the dialog was last drawn in
    seen: u64,
}

/// Opens the dialog `id` on `place`: on its pin when it has one, else
/// looking up its words. Places come from `provider`.
pub fn open(ctx: &egui::Context, id: egui::Id, place: &Option<Place>, provider: MapProvider) {
    let words = place
        .as_ref()
        .map(|p| one_line(&p.text))
        .unwrap_or_default();
    let src = Source::of(provider);
    let place_id = place
        .as_ref()
        .filter(|_| src == Source::Google)
        .and_then(|p| p.google_id.clone());
    let pin = place.as_ref().and_then(Place::map_spot);
    // the words of a place from Google are not put beside another map
    let text = match place {
        Some(p) if src == Source::Osm && p.from_google() => String::new(),
        _ => words.clone(),
    };
    // with no pin, the map is where the last one was left
    let last = ctx.data(|d| d.get_temp::<MapView>(last_view()));
    let view = match pin {
        Some(p) => MapView {
            center: p,
            zoom: 16.0,
        },
        None => last.unwrap_or(MapView {
            center: (30.0, 10.0),
            zoom: 2.0,
        }),
    };
    let listing = pin.is_none() && place_id.is_none() && !words.trim().is_empty();
    let p = Picker {
        query: words,
        text,
        pin,
        view,
        listing,
        results: Vec::new(),
        sel: 0,
        reverse: None,
        trouble: None,
        src,
        place_id,
        at_once: true,
        focus: true,
        seen: 0,
    };
    ctx.data_mut(|d| d.insert_temp(id, p));
}

/// Test aid: opens the dialog searching `words` at once.
pub fn open_searching(
    ctx: &egui::Context,
    id: egui::Id,
    place: &Option<Place>,
    provider: MapProvider,
    words: &str,
) {
    open(ctx, id, place, provider);
    let Some(mut p) = ctx.data(|d| d.get_temp::<Picker>(id)) else {
        return;
    };
    if !words.trim().is_empty() {
        (p.query, p.listing, p.at_once) = (words.to_string(), true, true);
    }
    ctx.data_mut(|d| d.insert_temp(id, p));
}

fn last_view() -> egui::Id {
    crate::ids::place_picker("last view")
}

/// The frame a picker was last drawn in, for each window.
fn shown(ctx: &egui::Context) -> egui::Id {
    crate::ids::place_picker(("shown", ctx.viewport_id()))
}

/// Whether a picker was drawn in this window last frame, so Esc is its own.
pub fn is_open(ctx: &egui::Context) -> bool {
    let mark = shown(ctx);
    ctx.data(|d| d.get_temp::<u64>(mark))
        .is_some_and(|f| f + 1 >= ctx.cumulative_frame_nr())
}

/// Draws the dialog `id` when it is open; says so when it closes.
pub fn show(ctx: &egui::Context, id: egui::Id) -> Option<Closed> {
    let mut p = ctx.data(|d| d.get_temp::<Picker>(id))?;
    let frame = ctx.cumulative_frame_nr();
    // the window it was opened from went away while it was open
    if p.seen != 0 && p.seen + 2 < frame {
        ctx.data_mut(|d| d.remove::<Picker>(id));
        return None;
    }
    p.seen = frame;
    let mark = shown(ctx);
    ctx.data_mut(|d| d.insert_temp(mark, frame));
    let lookups = osm::lookups(ctx);
    let (muted, warn) = (
        ctx.global_style().visuals.weak_text_color(),
        theme::danger(ctx.global_style().visuals.dark_mode),
    );

    // the keys, before any field or window behind takes them
    let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let (esc, enter, down, up) = (
        key(Key::Escape),
        key(Key::Enter),
        key(Key::ArrowDown),
        key(Key::ArrowUp),
    );

    // the words typed, looked up once the typing pauses
    let mut searching = false;
    let mut note: Option<(String, bool)> = None;
    let q = p.query.trim().to_string();
    if p.listing && q.chars().count() >= 2 {
        let url = match p.src {
            Source::Osm => Ask::photon(osm::search_url(&q, Some((p.view.center, p.view.zoom)))),
            Source::Google => google::suggest(&q),
        };
        let wait = if p.at_once {
            std::time::Duration::ZERO
        } else {
            osm::PAUSE
        };
        match lookups.get(&url, wait) {
            Answer::Found(r) => {
                if r != p.results {
                    p.results = r;
                    p.sel = 0;
                }
                if p.results.is_empty() {
                    note = Some((trf("Nothing found for “{}”", &[&q]), false));
                }
            }
            Answer::Waiting => searching = true,
            Answer::Unreachable => {
                note = Some((
                    tr("The search can’t be reached. Check the internet connection.").to_string(),
                    true,
                ))
            }
            Answer::Failed(e) => note = Some((trf("The search failed: {}", &[&e]), true)),
        }
    }
    // the address where the pin was put
    if let Some(url) = p.reverse.clone() {
        match lookups.get(&url, std::time::Duration::ZERO) {
            Answer::Found(r) => {
                p.reverse = None;
                match r.first() {
                    Some(f) => p.text = f.text.clone(),
                    None => p.text.clear(),
                }
            }
            Answer::Waiting => {}
            // the address before belongs to another spot, so it goes too
            Answer::Unreachable => {
                p.reverse = None;
                p.text.clear();
                p.trouble = Some(
                    tr("The address can’t be looked up without a connection. Name the place yourself.")
                        .to_string(),
                );
            }
            Answer::Failed(e) => {
                p.reverse = None;
                p.text.clear();
                p.trouble = Some(trf("The address can’t be looked up: {}", &[&e]));
            }
        }
    }
    if let Some(t) = p.trouble.clone().filter(|_| note.is_none()) {
        note = Some((t, true));
    }
    if p.pin.is_some() && p.reverse.is_none() && p.text.trim().is_empty() && note.is_none() {
        note = Some((
            tr("No address is known here; name the place yourself.").to_string(),
            false,
        ));
    }

    let map_size = map_size(ctx);
    let w = map_size.x;
    let found = match p.src {
        Source::Osm => p.pin.is_some() && p.reverse.is_none(),
        Source::Google => p.place_id.is_some(),
    };
    let can_use = found && !p.text.trim().is_empty();
    let words = if p.text.trim().is_empty() {
        p.query.trim().to_string()
    } else {
        p.text.trim().to_string()
    };
    let mut closed = None;

    // the keys, now that it is known what they act on
    let listed = p.listing && !p.results.is_empty();
    if down || up {
        // the list from Google stays in sight once a place is picked
        if listed || (p.src == Source::Google && !p.results.is_empty()) {
            let n = p.results.len();
            p.sel = if down {
                (p.sel + 1) % n
            } else {
                (p.sel + n - 1) % n
            };
            p.listing = true;
        } else if !p.results.is_empty() {
            p.listing = true;
        }
    }
    let mut take: Option<Found> = None;
    if enter {
        if listed {
            take = p.results.get(p.sel).cloned();
        } else if can_use {
            closed = Some(Closed::Use(p.place()));
        }
    }
    if esc {
        if p.listing && p.src == Source::Osm {
            p.listing = false;
        } else {
            closed = Some(Closed::Cancel);
        }
    }

    let mut map_rect = egui::Rect::NOTHING;
    let frame = crate::controls::dialog_frame(&ctx.global_style());
    let modal = egui::Modal::new(id.with("modal")).frame(frame);
    modal.show(ctx, |ui| {
        ui.set_width(w);
        crate::controls::dialog_title(ui, tr("Find a place"));
        ui.add_space(theme::space::TIGHT);
        let r = ui
            .horizontal(|ui| {
                ui.label(RichText::new(icons::SEARCH).color(muted));
                ui.add(
                    egui::TextEdit::singleline(&mut p.query)
                        .id(id.with("search"))
                        .hint_text(tr("Search for a place or an address"))
                        .desired_width(f32::INFINITY),
                )
            })
            .inner;
        if std::mem::take(&mut p.focus) {
            r.request_focus();
        }
        if r.changed() {
            p.listing = true;
            p.at_once = false;
            p.trouble = None;
        }
        ui.add_space(theme::space::TIGHT);
        if p.src == Source::Google {
            take = take.take().or(google_list(ui, &mut p, map_size));
        } else {
            map_rect = egui::Rect::from_min_size(ui.cursor().min, map_size);
            let m = widget::pick(ui, &mut p.view, p.pin, map_size);
            if let Some(spot) = m.clicked.or(m.pin_moved) {
                p.pin = Some(spot);
                p.reverse = Some(Ask::photon(osm::reverse_url(spot)));
                p.trouble = None;
                p.listing = false;
            }
        }
        ui.add_space(theme::space::SNUG);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Saved as")).color(muted));
            ui.add(
                egui::TextEdit::singleline(&mut p.text)
                    .hint_text(tr("The name and address everyone sees"))
                    .desired_width(f32::INFINITY),
            );
        });
        let (t, bad) = if p.reverse.is_some() {
            (tr("Looking up the address…").to_string(), false)
        } else if searching {
            (tr("Searching…").to_string(), false)
        } else if let Some(note) = note.clone() {
            note
        } else if p.src == Source::Google {
            (
                tr("Places found with Google open on Google Maps.").to_string(),
                false,
            )
        } else if p.pin.is_none() {
            (
                tr("Search, or click the map to put a pin down.").to_string(),
                false,
            )
        } else {
            (
                tr("Drag the pin or click the map to move it.").to_string(),
                false,
            )
        };
        let ink = if bad { warn } else { muted };
        ui.label(RichText::new(t).size(theme::size::SMALL).color(ink));
        ui.add_space(theme::space::SNUG);
        crate::controls::button_row(
            ui,
            |_| {},
            |ui| {
                use crate::controls::{button, Btn};
                let use_it = ui
                    .add_enabled(can_use, button(ui, Btn::Primary, tr("Use this place")))
                    .on_hover_text(tr("Enter"));
                if use_it.clicked() {
                    closed = Some(Closed::Use(p.place()));
                }
                if ui
                    .add(button(ui, Btn::Secondary, tr("Cancel")))
                    .on_hover_text(tr("Esc"))
                    .clicked()
                {
                    closed = Some(Closed::Cancel);
                }
                let words_only = ui
                    .add_enabled(
                        !words.is_empty(),
                        button(ui, Btn::Secondary, tr("Text only")),
                    )
                    .on_hover_text(tr("Keep the words, without a spot on the map"));
                if words_only.clicked() {
                    closed = Some(Closed::Use(Place::named(&words)));
                }
            },
        );
    });

    // the results, over the top of the map
    if p.src == Source::Osm && p.listing && !p.results.is_empty() && closed.is_none() {
        egui::Area::new(id.with("results"))
            .order(egui::Order::Tooltip)
            .fixed_pos(map_rect.min + vec2(6.0, 6.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(map_rect.width() - 12.0 - 14.0);
                    ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                        take = take
                            .take()
                            .or(result_rows(ui, &p.results, &mut p.sel, true));
                    });
                });
            });
    }
    if let Some(f) = take {
        p.pin = f.geo;
        if let Some(geo) = f.geo {
            p.view = fit(&f, geo, map_size);
            p.query = f.name.clone();
        }
        p.place_id = f.place_id.clone();
        p.text = f.text.clone();
        p.listing = false;
        p.reverse = None;
        p.trouble = None;
        p.focus = true;
    }

    if closed.is_some() {
        ctx.data_mut(|d| {
            d.remove::<Picker>(id);
            d.insert_temp(last_view(), p.view);
        });
    } else {
        ctx.data_mut(|d| d.insert_temp(id, p));
    }
    closed
}

impl Picker {
    /// The place to use: the words with the pin, or with Google's id.
    fn place(&self) -> Option<Place> {
        match self.src {
            Source::Osm => Place::of(&self.text, self.pin),
            Source::Google => {
                let mut place = Place::named(&self.text)?;
                place.google_id = self.place_id.clone();
                Some(place)
            }
        }
    }
}

/// The places found with Google, where the map is for others: as tall as
/// it, so the dialog keeps its size. Gives the one clicked.
fn google_list(ui: &mut egui::Ui, p: &mut Picker, size: egui::Vec2) -> Option<Found> {
    let mut took = None;
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .rect_stroke(rect, 0.0, line, egui::StrokeKind::Inside);
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(theme::space::TIGHT))
            .layout(Layout::bottom_up(Align::Min)),
    );
    // Google's name in the size and the colours it asks for
    let ink = if ui.visuals().dark_mode {
        egui::Color32::WHITE
    } else {
        egui::Color32::from_gray(0x5e)
    };
    let name = RichText::new(google::ATTRIBUTION).size(13.0).color(ink);
    ui.horizontal(|ui| {
        // in line with the names over it
        ui.add_space(ui.spacing().button_padding.x);
        ui.add(egui::Label::new(name).extend());
    });
    ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("google places")
            .auto_shrink(false)
            .show(ui, |ui| {
                took = result_rows(ui, &p.results, &mut p.sel, p.listing)
            });
    });
    took
}

/// The places found, one under the other, with `sel` on the accent: the
/// one under the pointer when it is to `follow` it. Gives the one clicked.
fn result_rows(
    ui: &mut egui::Ui,
    results: &[Found],
    sel: &mut usize,
    follow: bool,
) -> Option<Found> {
    let mut took = None;
    let muted = ui.visuals().weak_text_color();
    for (i, f) in results.iter().enumerate() {
        // the picked one is on the accent, both its lines
        let (name, detail) = if i == *sel {
            let ink = theme::on(crate::controls::accent(ui.ctx()));
            (ink, ink)
        } else {
            (ui.visuals().strong_text_color(), muted)
        };
        let mut job = egui::text::LayoutJob::default();
        let body = egui::FontId::proportional(theme::size::BODY);
        job.append(&f.name, 0.0, egui::TextFormat::simple(body, name));
        if !f.detail.is_empty() {
            job.append(
                &format!("\n{}", f.detail),
                0.0,
                egui::TextFormat::simple(egui::FontId::proportional(theme::size::SMALL), detail),
            );
        }
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = true;
        let r = ui.add(egui::Button::selectable(i == *sel, job));
        if follow && r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            *sel = i;
        }
        if r.clicked() {
            *sel = i;
            took = Some(f.clone());
        }
    }
    took
}

/// The size of the dialog's map in this window.
fn map_size(ctx: &egui::Context) -> egui::Vec2 {
    let screen = ctx.content_rect();
    let w = (screen.width() - 56.0).clamp(280.0, 620.0);
    vec2(w, (screen.height() - 290.0).clamp(150.0, 340.0))
}

/// The view that shows a result at `geo` whole: a town or country fills
/// the map, a building is seen close up.
fn fit(f: &Found, geo: (f64, f64), size: egui::Vec2) -> MapView {
    let Some([s, w, n, e]) = f.extent else {
        return MapView {
            center: geo,
            zoom: 17.0,
        };
    };
    let (x0, y0) = world(n, w, 0.0);
    let (x1, y1) = world(s, e, 0.0);
    let (dx, dy) = ((x1 - x0).abs().max(1e-9), (y1 - y0).abs().max(1e-9));
    let zoom = (size.x as f64 / dx)
        .min(size.y as f64 / dy)
        .log2()
        .clamp(3.0, 17.0);
    MapView {
        center: super::widget::spot((x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0),
        zoom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// Runs a frame of the picker `id` with these events; what it closed with.
    fn frame(ctx: &egui::Context, id: egui::Id, events: Vec<egui::Event>) -> Option<Closed> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(900.0, 700.0),
            )),
            events,
            ..Default::default()
        };
        let mut closed = None;
        let mut out = ctx.run_ui(input, |ui| closed = show(ui.ctx(), id));
        out.textures_delta.clear();
        closed
    }

    fn state(ctx: &egui::Context, id: egui::Id) -> Picker {
        ctx.data(|d| d.get_temp::<Picker>(id))
            .expect("the picker is open")
    }

    #[test]
    fn the_keys_go_through_the_results_and_use_one() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("test picker");
        open_searching(&ctx, id, &None, MapProvider::OpenStreetMap, "corner cafe");
        assert!(frame(&ctx, id, vec![]).is_none());
        let place = |name: &str, geo| Found {
            name: name.into(),
            detail: "London".into(),
            text: format!("{name}, London"),
            geo: Some(geo),
            extent: None,
            place_id: None,
        };
        let url = Ask::photon(osm::search_url("corner cafe", Some(((30.0, 10.0), 2.0))));
        osm::lookups(&ctx).answer(
            &url,
            Answer::Found(vec![
                place("Corner Cafe", (51.5, -0.1)),
                place("Corner Cafe Two", (51.6, -0.2)),
            ]),
        );
        frame(&ctx, id, vec![]);
        assert_eq!(state(&ctx, id).results.len(), 2);
        // down to the second, and Enter takes it
        assert!(frame(&ctx, id, vec![key(Key::ArrowDown)]).is_none());
        assert_eq!(state(&ctx, id).sel, 1);
        assert!(frame(&ctx, id, vec![key(Key::Enter)]).is_none());
        let p = state(&ctx, id);
        assert_eq!(
            (p.pin, p.text.as_str(), p.listing),
            (Some((51.6, -0.2)), "Corner Cafe Two, London", false)
        );
        assert_eq!(
            p.view,
            MapView {
                center: (51.6, -0.2),
                zoom: 17.0
            }
        );
        // Enter again uses it
        match frame(&ctx, id, vec![key(Key::Enter)]) {
            Some(Closed::Use(p)) => {
                assert_eq!(p, Place::of("Corner Cafe Two, London", Some((51.6, -0.2))))
            }
            _ => panic!("Enter uses the place"),
        }
        assert!(ctx.data(|d| d.get_temp::<Picker>(id)).is_none());
    }

    #[test]
    fn esc_closes_the_results_then_the_dialog() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("esc picker");
        let place = Place::of("Home", None);
        open(&ctx, id, &place, MapProvider::OpenStreetMap);
        frame(&ctx, id, vec![]);
        assert!(
            state(&ctx, id).listing,
            "words with no spot are looked up at once"
        );
        assert!(frame(&ctx, id, vec![key(Key::Escape)]).is_none());
        assert!(!state(&ctx, id).listing);
        assert!(matches!(
            frame(&ctx, id, vec![key(Key::Escape)]),
            Some(Closed::Cancel)
        ));
    }

    #[test]
    fn a_town_fills_the_map_and_a_house_is_close_up() {
        let house = Found {
            name: "1".into(),
            detail: String::new(),
            text: "1".into(),
            geo: Some((51.5, -0.12)),
            extent: None,
            place_id: None,
        };
        assert_eq!(
            fit(&house, (51.5, -0.12), vec2(400.0, 300.0)),
            MapView {
                center: (51.5, -0.12),
                zoom: 17.0
            }
        );
        // Paris, about 0.25 degrees wide
        let town = Found {
            extent: Some([48.81, 2.22, 48.90, 2.47]),
            ..house
        };
        let v = fit(&town, (48.85, 2.35), vec2(400.0, 300.0));
        assert!((10.0..12.0).contains(&v.zoom), "zoom {}", v.zoom);
        assert!(
            (v.center.0 - 48.855).abs() < 0.01 && (v.center.1 - 2.345).abs() < 0.01,
            "{:?}",
            v.center
        );
    }

    #[test]
    fn a_place_from_google_is_words_and_an_id_with_no_map() {
        google::set_key(Some("test key".into()));
        let ctx = egui::Context::default();
        let id = egui::Id::unique("google picker");
        // the spot this place had was found with another service
        let old = Place::of("Old café", Some((38.0, -9.0)));
        open(&ctx, id, &old, MapProvider::Google);
        assert!(!state(&ctx, id).listing, "a place with a spot is not asked");
        open_searching(&ctx, id, &old, MapProvider::Google, "cafe lisboa");
        frame(&ctx, id, vec![]);
        assert_eq!(state(&ctx, id).src, Source::Google);
        let found = |name: &str, pid: &str| Found {
            name: name.into(),
            detail: "Lisbon".into(),
            text: format!("{name}, Lisbon"),
            geo: None,
            extent: None,
            place_id: Some(pid.into()),
        };
        osm::lookups(&ctx).answer(
            &google::suggest("cafe lisboa"),
            Answer::Found(vec![found("Café Lisboa", "P1"), found("Café Two", "P2")]),
        );
        frame(&ctx, id, vec![]);
        // Enter takes the first; the arrows still go through the list
        assert!(frame(&ctx, id, vec![key(Key::Enter)]).is_none());
        let p = state(&ctx, id);
        assert_eq!(
            (p.text.as_str(), p.pin, p.place_id.as_deref()),
            ("Café Lisboa, Lisbon", None, Some("P1"))
        );
        frame(&ctx, id, vec![key(Key::ArrowDown)]);
        assert!(frame(&ctx, id, vec![key(Key::Enter)]).is_none());
        let Some(Closed::Use(Some(place))) = frame(&ctx, id, vec![key(Key::Enter)]) else {
            panic!("Enter uses the place");
        };
        assert_eq!(
            place,
            Place {
                text: "Café Two, Lisbon".into(),
                google_id: Some("P2".into()),
                ..Default::default()
            }
        );
        // opened again it is there to use, and nothing is asked
        open(&ctx, id, &Some(place.clone()), MapProvider::Google);
        let p = state(&ctx, id);
        assert!(!p.listing && p.place_id.is_some());
        // on OpenStreetMap its words are looked up, not put beside the map
        open(&ctx, id, &Some(place), MapProvider::OpenStreetMap);
        let p = state(&ctx, id);
        assert_eq!((p.text.as_str(), p.place_id, p.listing), ("", None, true));
    }

    #[test]
    fn a_failed_address_drops_the_old_one_and_says_so() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("offline picker");
        let place = Place::of("Brandenburger Tor, Berlin", Some((52.5163, 13.3777)));
        open(&ctx, id, &place, MapProvider::OpenStreetMap);
        frame(&ctx, id, vec![]);
        // as a click on the map in Paris leaves it
        let ask = Ask::photon(osm::reverse_url((48.8584, 2.2945)));
        let mut p = state(&ctx, id);
        (p.pin, p.reverse) = (Some((48.8584, 2.2945)), Some(ask.clone()));
        ctx.data_mut(|d| d.insert_temp(id, p));
        osm::lookups(&ctx).answer(&ask, Answer::Unreachable);
        for _ in 0..3 {
            assert!(frame(&ctx, id, vec![]).is_none());
            let p = state(&ctx, id);
            assert_eq!(p.text, "", "Berlin's address is not Paris's");
            assert!(p.trouble.is_some(), "the message stays");
        }
        assert!(
            frame(&ctx, id, vec![key(Key::Enter)]).is_none(),
            "nothing to use without a name"
        );
    }
}
