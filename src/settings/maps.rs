//! Settings › Maps.

use super::*;

impl App {
    pub(super) fn page_maps(&mut self, ui: &mut egui::Ui) {
        page_top(ui, tr("Maps"), tr("Searching for a place sends what you type, and the part of the world the map shows, to Photon (komoot’s, unless you set your own) or to Google. A map under a place is fetched from OpenStreetMap or Google when it is shown. Spots found with Google stay on this computer for 30 days and are never sent to your calendar servers."));
        let p = &mut self.data.prefs;
        row(ui, tr("Open places in"), tr("The map the button beside a place opens it on: Google Maps, Apple Maps, OpenStreetMap or the map app. Also for directions."), |ui| {
            let opts: Vec<(OpenIn, String)> = OpenIn::all().into_iter().map(|o| (o, o.name().to_string())).collect();
            combo(ui, "op", &mut p.open_places_in, &opts);
        });
        row(ui, tr("Find places with"), tr("Where places are looked up and the map under a place comes from: OpenStreetMap, or Google Maps with an API key of your own. Location, address, search."), |ui| {
            let opts: Vec<(MapProvider, String)> = [MapProvider::OpenStreetMap, MapProvider::Google].into_iter().map(|m| (m, m.name().to_string())).collect();
            combo(ui, "mp", &mut p.map_provider, &opts);
        });
        // the key is asked for whenever some calendar finds places with Google
        let google = p.map_provider == MapProvider::Google
            || self
                .data
                .calendars
                .iter()
                .any(|c| self.data.map_provider_of(c.id) == MapProvider::Google);
        if google {
            google_key_row(ui, self.data.prefs.plaintext_secrets);
        }
        self.calendar_maps(ui);
        heading(ui, tr("Advanced"));
        let p = &mut self.data.prefs;
        row(ui, tr("Photon server"), tr("Places from OpenStreetMap are looked up on a Photon server. Leave it empty for komoot’s public one, or give the address of your own."), |ui| {
            let cw = ui.data(|d| d.get_temp::<f32>(ids::control_w())).unwrap_or(CONTROL_W);
            if ui.add(egui::TextEdit::singleline(&mut p.photon_server).hint_text(crate::maps::osm::PHOTON).desired_width(cw)).changed() {
                crate::maps::osm::set_server(&p.photon_server);
            }
        });
        if !finding(ui)
            && !p.photon_server.trim().is_empty()
            && crate::maps::osm::server_of(&p.photon_server).is_none()
        {
            ui.label(
                RichText::new(tr("That isn’t a web address, so komoot’s server is used."))
                    .size(theme::size::LABEL)
                    .color(theme::danger(ui.visuals().dark_mode)),
            );
        }
    }

    /// Each calendar's maps: where its places are found, and the map
    /// "Open in" shows them on.
    fn calendar_maps(&mut self, ui: &mut egui::Ui) {
        let muted = self.pal.muted;
        let title = tr("Maps for each calendar");
        let what = tr("A calendar can find its places and open them on other maps than the ones above. Calendars of a Google account start out with Google Maps.");
        if finding(ui) {
            let names: Vec<&str> = self
                .data
                .calendars
                .iter()
                .map(|c| c.name.as_str())
                .collect();
            let words = [
                &[
                    "calendar",
                    "map",
                    "google",
                    "openstreetmap",
                    "osm",
                    "apple",
                    "location",
                    "place",
                    "open in",
                    "per calendar",
                ][..],
                &names,
            ]
            .concat();
            page_result(ui, Page::Maps, title, what, &words);
            return;
        }
        heading(ui, title);
        ui.add(egui::Label::new(RichText::new(what).size(theme::size::LABEL).color(muted)).wrap());
        ui.add_space(theme::space::SNUG);
        let follow = tr("As above").to_string();
        let providers = [
            (None, follow.clone()),
            (
                Some(MapProvider::OpenStreetMap),
                MapProvider::OpenStreetMap.name().to_string(),
            ),
            (
                Some(MapProvider::Google),
                MapProvider::Google.name().to_string(),
            ),
        ];
        let opens: Vec<(Option<OpenIn>, String)> = std::iter::once((None, follow))
            .chain(
                OpenIn::all()
                    .into_iter()
                    .map(|o| (Some(o), o.name().to_string())),
            )
            .collect();
        // the names of the two columns, over the choices
        let need = 2.0 * pick_need(ui, &providers).max(pick_need(ui, &opens)) + 8.0;
        let half = ((cal_col(ui.available_width(), need).0 - 8.0) / 2.0).floor();
        column_heads(
            ui,
            need,
            &[
                (0.0, half, tr("Find with")),
                (half + 8.0, half, tr("Open in")),
            ],
            muted,
        );
        let cals: Vec<(u64, String)> = self
            .data
            .calendars
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        for (cid, name) in cals {
            let mut m = self.data.cal_map(cid);
            let was = m;
            cal_row(ui, &name, need, |ui| {
                let cw = ui
                    .data(|d| d.get_temp::<f32>(ids::control_w()))
                    .unwrap_or(CONTROL_W);
                let half = ((cw - theme::space::ITEM) / 2.0).floor();
                ui.spacing_mut().item_spacing.x = theme::space::ITEM;
                pick(ui, ("cmp", cid), half, &mut m.provider, &providers)
                    .on_hover_text(tr("Find places with"));
                pick(ui, ("coi", cid), half, &mut m.open_in, &opens)
                    .on_hover_text(tr("Open places in"));
            });
            if m != was {
                self.data.set_cal_map(m);
            }
        }
    }
}
