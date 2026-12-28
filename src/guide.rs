//! The guide on katlendar.date: its addresses, and the (i) that shows a
//! tip on hover and opens the guide at that topic when clicked.
//!
//! Shipped copies keep these addresses forever, so a page named here is
//! never renamed on the site, and a heading an (i) points at keeps its
//! words. The site makes a heading's anchor with the same [`slug`].

use eframe::egui::{self, RichText};

use crate::settings::Page;
use crate::strings::tr;
use crate::{icons, theme};

/// The guide's home page.
pub const HOME: &str = "https://katlendar.date/guide/";

/// Guide pages the app links to, by their part of the address.
pub mod page {
    pub const BLOCKS: &str = "blocks";
    pub const FRAMES: &str = "frames";
    pub const PLANNER: &str = "planner";
    pub const NOTIFICATIONS: &str = "notifications";
    pub const FOCUS: &str = "focus-timer";
    pub const QUICK_ADD: &str = "quick-add";
    pub const TASKS: &str = "tasks";
    pub const TAGS: &str = "tags";
    pub const CALENDARS: &str = "calendars";
    pub const ACCOUNTS: &str = "accounts";
    pub const GOOGLE: &str = "google-calendar";
    pub const MICROSOFT: &str = "microsoft-365";
    pub const GITHUB: &str = "github";
    pub const OBSIDIAN: &str = "obsidian";
    pub const PLACES: &str = "places";
    pub const SHORTCUTS: &str = "shortcuts";
    pub const SETTINGS_GENERAL: &str = "settings-general";
    pub const APPEARANCE: &str = "appearance";
    pub const MCP: &str = "mcp";
    pub const PRIVACY: &str = "privacy";
}

/// The address of a guide page, at the heading `topic` when there is one.
pub fn url(page: &str, topic: &str) -> String {
    let anchor = slug(topic);
    if anchor.is_empty() {
        format!("{HOME}{page}/")
    } else {
        format!("{HOME}{page}/#{anchor}")
    }
}

/// A heading's anchor: lower case, words joined by hyphens, everything but
/// letters and digits left out ("When today's frames are full" becomes
/// `when-todays-frames-are-full`).
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if (c.is_whitespace() || c == '-') && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// The guide page that explains a settings page.
pub fn of_settings(p: Page) -> &'static str {
    match p {
        Page::General => page::SETTINGS_GENERAL,
        Page::Appearance => page::APPEARANCE,
        Page::ActiveCalendars => page::CALENDARS,
        Page::Lists => page::TASKS,
        Page::Tags | Page::Colors => page::TAGS,
        Page::Planner => page::PLANNER,
        Page::Focus => page::FOCUS,
        Page::Frames => page::FRAMES,
        Page::Notifications => page::NOTIFICATIONS,
        Page::QuickAdd => page::QUICK_ADD,
        Page::Calendars => page::ACCOUNTS,
        Page::Maps => page::PLACES,
        Page::Mcp => page::MCP,
        Page::Shortcuts => page::SHORTCUTS,
        Page::Info => page::PRIVACY,
    }
}

/// The (i) after a name: hovering shows `tip`, clicking opens the guide
/// at `topic` on `page`.
pub fn info(ui: &mut egui::Ui, tip: &str, page: &str, topic: &str) -> egui::Response {
    info_sized(ui, tip, page, topic, theme::size::UI)
}

/// [`info`] at another size, for a smaller line.
pub fn info_sized(
    ui: &mut egui::Ui,
    tip: &str,
    page: &str,
    topic: &str,
    size: f32,
) -> egui::Response {
    let r = ui.add(
        egui::Label::new(RichText::new(icons::INFO).size(size).weak()).sense(egui::Sense::click()),
    );
    let r = r
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_ui(|ui| {
            ui.set_max_width(320.0);
            ui.label(tip);
            ui.add_space(theme::space::HAIR);
            ui.label(
                RichText::new(tr("Click to read more in the guide"))
                    .size(theme::size::SMALL)
                    .weak(),
            );
        });
    if r.clicked() {
        crate::platform::open_url(&url(page, topic));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_the_site() {
        assert_eq!(
            slug("When today's frames are full"),
            "when-todays-frames-are-full"
        );
        assert_eq!(slug("Time grid start"), "time-grid-start");
        assert_eq!(
            slug("  Frame time goes first to "),
            "frame-time-goes-first-to"
        );
        assert_eq!(slug("Step-by-step guide"), "step-by-step-guide");
        assert_eq!(slug("Colours & tags"), "colours-tags");
    }

    #[test]
    fn addresses() {
        assert_eq!(
            url(page::FRAMES, ""),
            "https://katlendar.date/guide/frames/"
        );
        assert_eq!(
            url(page::FRAMES, "Plan into frames"),
            "https://katlendar.date/guide/frames/#plan-into-frames"
        );
    }
}
