//! The fonts the app draws with: the system's own text font unless another
//! is picked in the settings, with the system's emoji font right behind it.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use fontique::{
    Collection, CollectionOptions, FamilyInfo, FontStyle, FontWeight, FontWidth, GenericFamily,
};
use skrifa::{raw::TableProvider, FontRef, MetadataProvider, Tag};
use std::collections::{BTreeMap, BTreeSet};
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
    // titles use the same weight as the rest
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), text.clone());
    strong.extend(text.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("strong".into()), strong);
    fonts.families.insert(FontFamily::Proportional, text);
    add_icons(&mut fonts);
    ctx.set_fonts(fonts);
}

/// Puts the app's icon fonts at the end of every family. The first font of a
/// family gives its lines their height, so they can't go in front; instead
/// their characters are taken out of the fonts before them, because many
/// text fonts (Adwaita Sans, Nerd Fonts) have glyphs of their own there.
fn add_icons(fonts: &mut FontDefinitions) {
    let icon_fonts = [
        (
            "icons",
            FontData::from_static(include_bytes!("../assets/tabler/tabler.ttf")),
        ),
        // the services' logos
        (
            "brands",
            FontData::from_static(include_bytes!("../assets/brands/brands.ttf")),
        ),
    ];
    let icons: BTreeSet<u32> = icon_fonts.iter().flat_map(|(_, f)| icons_in(f)).collect();
    for data in fonts.font_data.values_mut() {
        if let Some(font) = without(data, &icons) {
            Arc::make_mut(data).font = Arc::new(font);
        }
    }
    for (name, data) in icon_fonts {
        fonts.font_data.insert(name.into(), Arc::new(data));
        for fam in fonts.families.values_mut() {
            fam.push(name.into());
        }
    }
}

/// The private-use characters of an icon font.
fn icons_in(data: &FontData) -> Vec<u32> {
    let Ok(font) = FontRef::from_index(data.bytes(), data.index) else {
        return vec![];
    };
    let chars = font.charmap().mappings().map(|(c, _)| c);
    chars.filter(|c| (0xe000..=0xf8ff).contains(c)).collect()
}

/// The font file without the characters `hidden`, or None if it has none of
/// them or can't be read. Everything else in it stays, its metrics too.
fn without(data: &FontData, hidden: &BTreeSet<u32>) -> Option<Vec<u8>> {
    let font = FontRef::from_index(data.bytes(), data.index).ok()?;
    let map = font.charmap();
    if !hidden.iter().any(|c| map.map(*c).is_some()) {
        return None;
    }
    // a symbol font's letters are not among its mappings, only found by `map`
    let letters = (0..=0xff).filter_map(|c| Some((c, map.map(c)?)));
    let kept = map.mappings().chain(letters);
    let kept = kept.filter(|(c, _)| !hidden.contains(c));
    with_characters(data, &kept.map(|(c, g)| (c, g.to_u32())).collect())
}

/// The font file with another table of characters ("cmap"): these, each with
/// the number of its glyph. The new table goes to the end of the file, and
/// only this face's entry for it changes, so the other faces of a collection
/// stay as they are. Its checksum is left alone, as nothing here reads it.
fn with_characters(data: &FontData, chars: &BTreeMap<u32, u32>) -> Option<Vec<u8>> {
    let mut file = data.bytes().to_vec();
    let font = FontRef::from_index(data.bytes(), data.index).ok()?;
    let u32_at = |at: usize| Some(u32::from_be_bytes(*data.bytes().get(at..)?.first_chunk()?));

    // runs of characters whose glyphs follow each other: first, last, glyph
    let mut runs: Vec<[u32; 3]> = vec![];
    for (&c, &glyph) in chars {
        match runs.last_mut() {
            Some([first, last, start]) if c == *last + 1 && glyph == *start + (c - *first) => {
                *last = c;
            }
            _ => runs.push([c, c, glyph]),
        }
    }
    let mut full = vec![0, 12, 0, 0];
    for n in [16 + 12 * runs.len() as u32, 0, runs.len() as u32] {
        full.extend(n.to_be_bytes());
    }
    full.extend(runs.iter().flatten().flat_map(|n| n.to_be_bytes()));

    // the other forms a character has (format 14, much used in Chinese and
    // Japanese) are kept as they are
    let old = font.table_data(Tag::new(b"cmap"))?.as_bytes();
    let forms = font.cmap().ok()?.encoding_records().iter().find_map(|r| {
        let table = old.get(r.subtable_offset().to_u32() as usize..)?;
        let len = u32::from_be_bytes(*table.get(2..)?.first_chunk()?);
        table
            .get(..len as usize)
            .filter(|t| t.starts_with(&[0, 14]))
    });

    // each table by its platform and encoding, in the order the format asks
    let mut tables: Vec<([u8; 4], &[u8])> = vec![([0, 3, 0, 10], &full)];
    if let Some(forms) = forms {
        tables.insert(0, ([0, 0, 0, 5], forms));
    }
    let mut cmap = vec![0, 0, 0, tables.len() as u8];
    let mut at = 4 + 8 * tables.len() as u32;
    for (kind, table) in &tables {
        cmap.extend(kind);
        cmap.extend(at.to_be_bytes());
        at += table.len() as u32;
    }
    for (_, table) in &tables {
        cmap.extend(*table);
    }

    // a collection starts with where the list of tables of each face is
    let face = if file.starts_with(b"ttcf") {
        u32_at(12 + 4 * data.index as usize)? as usize
    } else {
        0
    };
    let count = font.table_directory().num_tables() as usize;
    let entry = (0..count)
        .map(|i| face + 12 + 16 * i)
        .find(|at| file.get(*at..at + 4) == Some(b"cmap"))?;
    file.resize(file.len().next_multiple_of(4), 0);
    let place = [file.len() as u32, cmap.len() as u32];
    file.get_mut(entry + 8..entry + 16)?
        .copy_from_slice(&place.map(u32::to_be_bytes).concat());
    file.extend(cmap);
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::FontId;

    /// A context that draws with only the font `data`.
    fn only(data: &'static [u8]) -> egui::Context {
        let mut fonts = FontDefinitions::empty();
        let data = FontData::from_static(data);
        fonts.font_data.insert("it".into(), data.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.insert(family, vec!["it".into()]);
        }
        context(fonts)
    }

    fn context(fonts: FontDefinitions) -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        ctx
    }

    fn has(ctx: &egui::Context, c: char) -> bool {
        ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(16.0), c))
    }

    /// Every icon the app names.
    fn named() -> Vec<char> {
        let named: Vec<char> = include_str!("../crates/katlendar-core/src/icons.rs")
            .split("\"\\u{")
            .skip(1)
            .filter_map(|s| u32::from_str_radix(s.split('}').next()?, 16).ok())
            .filter_map(char::from_u32)
            .collect();
        assert!(named.len() > 100, "only {} icons read", named.len());
        named
    }

    /// Every icon the app names is in one of its two icon fonts. One that
    /// fails here is new in icons.rs: run assets/tabler/build.py.
    #[test]
    fn every_icon_has_one_glyph() {
        let icons = only(include_bytes!("../assets/tabler/tabler.ttf"));
        let brands = only(include_bytes!("../assets/brands/brands.ttf"));
        for c in named() {
            let code = c.escape_unicode();
            assert!(
                has(&icons, c) != has(&brands, c),
                "{code} is not in one icon font"
            );
        }
    }

    /// egui's own Hack with an A at every private-use character: a text font
    /// that has glyphs where the icons are.
    fn clashing() -> FontData {
        let data = FontDefinitions::default().font_data["Hack"].clone();
        let font = FontRef::new(data.bytes()).unwrap();
        let a = font.charmap().map('A').unwrap().to_u32();
        let own = font.charmap().mappings().map(|(c, g)| (c, g.to_u32()));
        let chars = own.chain((0xe000..=0xf8ff).map(|c| (c, a))).collect();
        FontData::from_owned(with_characters(&data, &chars).unwrap())
    }

    /// A text font with glyphs of its own where the icons are doesn't
    /// replace them, in any family, and still sets the height of a line.
    #[test]
    fn the_icons_win_over_the_text_font() {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert("text".into(), clashing().into());
        let base = fonts.families[&FontFamily::Proportional].clone();
        for name in ["bold", "strong"] {
            let name = FontFamily::Name(name.into());
            fonts.families.insert(name, base.clone());
        }
        for family in fonts.families.values_mut() {
            family.insert(0, "text".into());
        }
        let families: Vec<_> = fonts.families.keys().cloned().collect();
        let before = context(fonts.clone());
        add_icons(&mut fonts);
        let after = context(fonts);

        let drawn_by = |ctx: &egui::Context, family: &FontFamily, c: char| {
            ctx.fonts_mut(|f| f.characters(family)[&c][0].clone())
        };
        for family in families {
            for c in named() {
                assert_eq!(drawn_by(&before, &family, c), "text");
                let font = drawn_by(&after, &family, c);
                let code = c.escape_unicode();
                assert!(font == "icons" || font == "brands", "{family}: {code}");
            }
            // letters, and what no icon uses, are still the text font's
            for c in ['A', 'é', '\u{e000}'] {
                assert_eq!(drawn_by(&after, &family, c), "text");
            }
            for size in [11.0, 13.0, 20.0] {
                let id = FontId::new(size, family.clone());
                let row = |ctx: &egui::Context| ctx.fonts_mut(|f| f.row_height(&id));
                assert_eq!(row(&before), row(&after), "{family} at {size}");
            }
        }
    }

    #[test]
    fn a_font_without_icons_is_left_alone() {
        let data = FontDefinitions::default().font_data["Ubuntu-Light"].clone();
        assert!(without(&data, &BTreeSet::from([0xe06c])).is_none());
    }

    /// In a collection of two faces, only the one in use changes.
    #[test]
    fn one_face_of_a_collection_loses_its_icons() {
        let one = clashing();
        let one = one.bytes();
        let u32_at = |at: usize| u32::from_be_bytes(*one[at..].first_chunk().unwrap());
        let head = 12 + 16 * u16::from_be_bytes([one[4], one[5]]) as usize;
        // both lists of tables come first, and point at the same tables
        let moved = (20 + 2 * head) as u32;
        let mut list = one[..head].to_vec();
        for at in (12..head).step_by(16).map(|at| at + 8) {
            list[at..at + 4].copy_from_slice(&(u32_at(at) + moved).to_be_bytes());
        }
        let mut file = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
        file.extend(20u32.to_be_bytes());
        file.extend((20 + head as u32).to_be_bytes());
        file.extend(list.repeat(2));
        file.extend(one);

        let mut data = FontData::from_owned(file);
        data.index = 1;
        let icon = 0xe06cu32;
        let file = without(&data, &BTreeSet::from([icon])).unwrap();
        for (index, there) in [(0, true), (1, false)] {
            let map = FontRef::from_index(&file, index).unwrap().charmap();
            assert_eq!(map.map(icon).is_some(), there, "face {index}");
            assert!(map.map('A').is_some());
        }
    }
}
