//! The logos of the services katlendar connects to, in their own colours.
//! They are glyphs of the bundled font (assets/brands), so none is fetched.

use super::*;
use eframe::egui::{Align2, Rect};
use theme::contrast;

/// Beside the name on a button.
pub const SIZE: f32 = 18.0;

/// The glyphs and colours of a service's logo, by the name
/// `Account::service` gives it. None for a kind of link or server that has
/// no logo. `text` is for the ones that are black or white.
fn layers(service: &str, text: Color32) -> Option<Vec<(&'static str, Color32)>> {
    let one = |glyph, color| Some(vec![(glyph, rgb(color))]);
    let four = |glyphs: [&'static str; 4], colors: [[u8; 3]; 4]| {
        Some(glyphs.into_iter().zip(colors.map(rgb)).collect())
    };
    match service {
        "Google" => four(
            icons::GOOGLE,
            [
                [0xea, 0x43, 0x35],
                [0x42, 0x85, 0xf4],
                [0xfb, 0xbc, 0x05],
                [0x34, 0xa8, 0x53],
            ],
        ),
        "Microsoft" => four(
            icons::MICROSOFT,
            [
                [0xf2, 0x50, 0x22],
                [0x7f, 0xba, 0x00],
                [0x00, 0xa4, 0xef],
                [0xff, 0xb9, 0x00],
            ],
        ),
        "Nextcloud" => one(icons::NEXTCLOUD, [0x00, 0x82, 0xc9]),
        "Proton" => one(icons::PROTON, [0x6d, 0x4a, 0xff]),
        "Todoist" => one(icons::TODOIST, [0xe4, 0x43, 0x32]),
        "ClickUp" => one(icons::CLICKUP, [0x7b, 0x68, 0xee]),
        "Obsidian" => one(icons::OBSIDIAN, [0x7c, 0x3a, 0xed]),
        "GitHub" => Some(vec![(icons::GITHUB, text)]),
        _ => None,
    }
}

/// A logo of one colour, moved towards the text's colour until it stands
/// out (3:1) from what is behind it.
fn seen(ink: Color32, text: Color32, behind: Color32) -> Color32 {
    (0..=20)
        .map(|i| mix(ink, text, i as f32 / 20.0))
        .find(|c| contrast(*c, behind) >= 3.0)
        .unwrap_or(text)
}

/// Draws a service's logo in the square `r`, or a `muted` icon for a feed or
/// a server without one. `behind` is the colour it stands on.
pub fn paint(ui: &egui::Ui, r: Rect, service: &str, behind: Color32, muted: Color32) {
    let at = |at, glyph: &str, color| {
        let font = FontId::proportional(r.height());
        ui.painter()
            .text(at, Align2::CENTER_CENTER, glyph, font, color);
    };
    let glyph = |glyph: &str, color| at(r.center(), glyph, color);
    // the icon font's glyphs stand a little higher than the logos
    let icon = |icon: &str| at(r.center() + vec2(0.0, r.height() * 0.06), icon, muted);
    let text = ui.visuals().text_color();
    match layers(service, text).as_deref() {
        Some([(logo, color)]) => glyph(logo, seen(*color, text, behind)),
        Some(parts) => parts.iter().for_each(|(part, color)| glyph(part, *color)),
        None if service == "CalDAV" => icon(icons::SERVER),
        None => icon(icons::RSS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The buttons and the accounts name a service alike, and the font has
    /// every glyph its logo is made of.
    #[test]
    fn every_service_has_its_logo() {
        let font = include_bytes!("../../assets/brands/brands.ttf");
        let mut fonts = egui::FontDefinitions::empty();
        let data = egui::FontData::from_static(font);
        fonts.font_data.insert("brands".into(), data.into());
        let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace];
        for family in families {
            fonts.families.insert(family, vec!["brands".into()]);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        for (kind, name) in super::super::calendars::KINDS {
            let Some(parts) = layers(name, Color32::WHITE) else {
                assert!([1, 2].contains(&kind), "{name} has no logo");
                continue;
            };
            for (glyph, _) in parts {
                let c = glyph.chars().next().unwrap();
                let there = ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(18.0), c));
                assert!(there, "{name}: {c:?} is not in the font");
            }
        }
        let github = Account {
            github: true,
            ..Default::default()
        };
        assert!(layers(github.service(), Color32::WHITE).is_some());
    }

    #[test]
    fn a_logo_stands_out_in_both_themes() {
        for dark in [false, true] {
            let pal = theme::Palette::new(dark);
            for behind in [
                pal.bg,
                mix(pal.side, pal.text, 0.09),
                mix(pal.side, pal.text, 0.2),
            ] {
                for name in [
                    "Nextcloud",
                    "Proton",
                    "Todoist",
                    "ClickUp",
                    "Obsidian",
                    "GitHub",
                ] {
                    let ink = layers(name, pal.text).unwrap()[0].1;
                    let ratio = contrast(seen(ink, pal.text, behind), behind);
                    assert!(ratio >= 3.0, "{name}: {ratio}");
                }
            }
        }
    }
}
