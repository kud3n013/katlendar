//! Every id that is not scoped to the ui it lives in. egui keeps state
//! (animations, window places, scratch values) under these, and two things
//! drawn under one id in the same frame make egui paint a red warning. Keeping
//! them in one list makes such a clash easy to see, and the test below
//! catches two names written the same.
//!
//! Ids scoped to a parent ui (`id_salt`, `ui.id().with(..)`) stay where they
//! are used: they cannot clash outside that ui.

use eframe::egui::Id;
use std::fmt::Debug;
use std::hash::Hash;

macro_rules! fixed {
    ($($(#[$doc:meta])* $name:ident = $key:literal;)*) => {
        $(
            $(#[$doc])*
            pub fn $name() -> Id {
                Id::unique($key)
            }
        )*
        #[cfg(test)]
        const FIXED: &[&str] = &[$($key),*];
    };
}

macro_rules! keyed {
    ($($(#[$doc:meta])* $name:ident = $key:literal;)*) => {
        $(
            $(#[$doc])*
            pub fn $name(key: impl Hash + Debug) -> Id {
                Id::unique(($key, key))
            }
        )*
        #[cfg(test)]
        const KEYED: &[&str] = &[$($key),*];
    };
}

fixed! {
    /// the calendar, as the one place the keyboard stops at in it
    calendar = "calendar";
    /// the last pass words were typed in place in a checklist or a name
    typing_in_place = "typing in place";
    /// the last pass a list of calendars or task lists was open in
    choices_shown = "choices shown";
    /// the word beside the pointer while something is dragged
    pointer_note = "pointer_note";
    // ---- windows and areas ----
    /// the window a new block is made in. On purpose it is also the frame
    /// window when a new block turns into a frame, so the window stays put
    create_popup = "create_popup";
    frame_editor = "frame_editor";
    event_editor = "event_editor";
    task_editor = "task_editor";
    new_task = "newtask";
    command = "command";
    /// test aid: a right-click menu shown in a window
    demo_menu = "menu";
    toast = "toast";
    /// the notice that a newer version is out
    update_notice = "update_notice";
    set_aside = "set_aside";
    /// the question before a deadline dropped in the hours is planned there
    due_plan = "due_plan";
    /// a deadline flying back to its day, over everything
    due_fly = "due_fly";
    /// the all-day rows of the week, growing and shrinking
    due_head = "due_head";
    quick_nav_area = "quicknav_area";
    panel_bottom = "panel_bottom";
    /// the Save, Cancel and Delete row of an editor window
    editor_buttons = "editor_buttons";
    /// the narrow strip of list icons shown while the task panel is closed
    rail = "rail";
    rail_bottom = "rail_bottom";
    /// the task panel while it grows out of the rail or shrinks back
    morph_panel = "morph_panel";
    morph = "morph";
    /// a list hanging beside the rail
    flyer = "flyer";
    list_edit = "list_edit";
    new_list = "new_list";
    /// the card of details beside a clicked block or task
    peek = "peek";
    /// how tall the panel row of the task being carried is
    drag_row_h = "drag_row_h";
    /// how wide the menus at the end of the top bar are
    header_menus = "header_menus";
    /// the last frame a row of a list was held to go elsewhere in it
    reordering = "reordering";
    /// set while the task carried is over a landing slot in the panel
    drag_over_slot = "drag_over_slot";
    /// the task last let go at a new place in the panel, and when
    just_moved = "just_moved";
    /// the layer the dragged block's ghost is painted on
    ghost = "ghost";

    // ---- state kept between frames ----
    quick_nav = "quicknav";
    undo_button = "undo_btn";
    settings_find = "settings_find";
    /// how wide the controls of the settings page are, for this frame
    control_w = "control_w";
    /// the guide page an (i) on the settings page being drawn opens
    guide_page = "guide_page";
    /// the text in the quick add page's try-it field
    quick_try = "quick_try";
    /// the tags typed on the frames page that get frame time first
    frame_tags = "frame_tags";
    /// a dragged task would not fit where it was dropped
    drag_misfit = "drag_misfit";
    /// the size and first day the time grid had last frame
    grid_shape = "grid_shape";
    /// which edge a dragged block is held at, and since when
    drag_edge = "drag_edge";
    /// how big a read-only event's "Open in …" button was drawn
    maps_button = "maps_button";
    /// the colour priority row being dragged, and where it was taken by
    color_held = "colour held";
}

keyed! {
    /// a row of the colour priority, picked up to reorder
    color_source = "colour source";
    /// where the map of an editor's place was left: "event" or "task"
    place_map = "placemap";
    /// the Maps settings' API key field, and how keeping the key went
    maps_key = "mapskey";
    /// the place picker opened from an editor's Location row
    place_picker = "placepicker";
    /// a day of a small month, by the month's salt and the day's place
    small_month_day = "small month day";
    /// a section heading of the task panel
    section = "sec";
    section_chevron = "chev";
    /// how a connected folder of notes is read, while a name is typed
    vault_draft = "vaultdraft";
    section_open = "open";
    /// a list heading lit while a task is dragged over it
    section_drop = "drop";
    list_dots = "listdots";
    list_add = "listadd";
    /// a list's icon on the rail
    rail_icon = "railicon";
    /// the empty space of the task panel or its rail, which opens the
    /// panel's right-click menu: the whole panel, or behind its lists
    panel_space = "panelspace";
    /// a task row of the panel
    task_row = "row";
    /// whether a task's subtasks are unfolded under its row, by its id
    subtasks = "subtasks";
    /// a panel section's landing slot and the motion of its rows while a
    /// task is carried over them
    drop_gap = "drop_gap";
    /// the small name field under a "+" beside a dropdown
    add_text = "add_text";
    /// the month a date picker shows
    date_pick = "date_pick";
    /// a time picker that should scroll to the time picked when it opens
    time_pick = "time_pick";
    /// a tag being renamed in the settings
    tag_name = "tag_name";
    due_glow = "due";
    /// a deadline on the all-day rows, for its motion
    due_chip = "due_chip";
    /// a block on one day of the grid, for its settling motion
    block = "block";
    block_glow = "glow";
    /// how far a block, frame or chip has gone grey: finished or skipped
    greyed = "greyed";
    task_ghost = "task_ghost";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_names_are_the_same() {
        let mut all: Vec<&str> = FIXED.iter().chain(KEYED).copied().collect();
        all.sort();
        let n = all.len();
        all.dedup();
        assert_eq!(all.len(), n, "two ids share a name");
    }
}
