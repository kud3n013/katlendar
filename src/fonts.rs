//! The fonts the app draws with: the system's own text font unless another
//! is picked in the settings, with the system's emoji font right behind it.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use fontique::{
    Collection, CollectionOptions, FamilyInfo, FontStyle, FontWeight, FontWidth, GenericFamily,
};
use std::sync::Arc;

fn system() -> Collection {
    Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    })
}

/// Every font family installed on this computer, by name.
pub fn families() -> Vec<String> {
    let mut col = system();
    let mut names: Vec<String> = col
        .family_names()
        .filter(|n| !n.starts_with('.'))
        .map(str::to_string)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// One face of a family at the given weight, and whether it really has it.
fn face(fam: &FamilyInfo, weight: FontWeight) -> Option<(FontData, bool)> {
    let info = fam.match_font(FontWidth::NORMAL, FontStyle::Normal, weight, false)?;
    let blob = info.load(None)?;
    let mut data = FontData::from_owned(blob.data().to_vec());
    data.index = info.index();
    let exact = if info.has_weight_axis() {
        // one file holds every weight
        data.tweak.coords.push("wght", weight.value());
        true
    } else {
        (info.weight().value() - weight.value()).abs() < 120.0
    };
    Some((data, exact))
}

fn generic(col: &mut Collection, kind: GenericFamily) -> Option<FamilyInfo> {
    let ids: Vec<_> = col.generic_families(kind).collect();
    ids.into_iter().find_map(|id| col.family(id))
}

/// Sets the app's fonts. `family` is a family name, or empty for the
/// system's own text font. Whatever is missing falls back to the built-in
/// font, so this always leaves something to draw with.
pub fn apply(ctx: &egui::Context, family: &str) {
    let mut col = system();
    let mut fonts = FontDefinitions::default();
    let base = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut text: Vec<String> = vec![];
    let mut strong: Vec<String> = vec![];

    let chosen = if family.is_empty() {
        None
    } else {
        col.family_by_name(family)
    };
    let chosen = chosen
        .or_else(|| generic(&mut col, GenericFamily::SansSerif))
        .or_else(|| generic(&mut col, GenericFamily::SystemUi));
    if let Some(fam) = &chosen {
        if let Some((regular, _)) = face(fam, FontWeight::NORMAL) {
            fonts.font_data.insert("text".into(), Arc::new(regular));
            text.push("text".into());
        }
        // bold words in notes need a bold face; one the family lacks is
        // left out, and they fall back to the regular one
        if let Some((bold, true)) = face(fam, FontWeight::BOLD) {
            fonts.font_data.insert("strong".into(), Arc::new(bold));
            strong.push("strong".into());
        }
    }
    // colour emoji come before the built-in fonts, which have none
    if let Some((emoji, _)) =
        generic(&mut col, GenericFamily::Emoji).and_then(|f| face(&f, FontWeight::NORMAL))
    {
        fonts.font_data.insert("emoji".into(), Arc::new(emoji));
        text.push("emoji".into());
    }
    text.extend(base);
    // the icon font covers only private-use glyphs, so it can sit at the end
    // of every family as a fallback
    fonts.font_data.insert(
        "icons".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/tabler/tabler.ttf"
        ))),
    );
    // and so can the services' logos
    fonts.font_data.insert(
        "brands".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/brands/brands.ttf"
        ))),
    );
    // titles use the same weight as the rest
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), text.clone());
    strong.extend(text.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("strong".into()), strong);
    fonts.families.insert(FontFamily::Proportional, text);
    for fam in fonts.families.values_mut() {
        fam.push("icons".to_string());
        fam.push("brands".to_string());
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::FontId;

    /// A context that draws with only the font `data`, or for `None` with the
    /// fonts egui brings.
    fn only(data: Option<&'static [u8]>) -> egui::Context {
        let ctx = egui::Context::default();
        if let Some(data) = data {
            let mut fonts = FontDefinitions::empty();
            let data = FontData::from_static(data);
            fonts.font_data.insert("it".into(), data.into());
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.insert(family, vec!["it".into()]);
            }
            ctx.set_fonts(fonts);
        }
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        ctx
    }

    fn has(ctx: &egui::Context, c: char) -> bool {
        ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(16.0), c))
    }

    /// Every icon the app names is in one of its two icon fonts, and in no
    /// font that is asked before them. One that fails here is new in icons.rs:
    /// run assets/tabler/build.py.
    #[test]
    fn every_icon_has_one_glyph() {
        let named: Vec<char> = include_str!("../crates/katlendar-core/src/icons.rs")
            .split("\"\\u{")
            .skip(1)
            .filter_map(|s| u32::from_str_radix(s.split('}').next()?, 16).ok())
            .filter_map(char::from_u32)
            .collect();
        assert!(named.len() > 100, "only {} icons read", named.len());
        let icons = only(Some(
            include_bytes!("../assets/tabler/tabler.ttf").as_slice(),
        ));
        let brands = only(Some(
            include_bytes!("../assets/brands/brands.ttf").as_slice(),
        ));
        let text = only(None);
        for c in named {
            let code = c.escape_unicode();
            assert!(
                has(&icons, c) != has(&brands, c),
                "{code} is not in one icon font"
            );
            assert!(!has(&text, c), "{code} is a character of a text font");
        }
    }
}
