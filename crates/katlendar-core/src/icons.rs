//! Glyphs of the icon font (assets/tabler/tabler.ttf), which has Tabler's
//! drawings; the comment behind each is its name there. calendar-tick,
//! chevrons-inward, cloud-reload, stack-open and stopwatch-off are not Tabler's
//! but drawn in assets/tabler/build.py, to be read at small sizes.
//!
//! The code points are the app's own, and what each stands for never changes:
//! a task list's icon is saved as one, and an older Katlendar reads the same
//! data. A code point no longer used is not given to another icon. For a new
//! icon, take a free one, name its drawing in the comment and run
//! assets/tabler/build.py.

#![allow(dead_code)]

pub const MENU: &str = "\u{e115}"; // menu-2
pub const CHEVRON_LEFT: &str = "\u{e06e}"; // chevron-left
pub const CHEVRON_RIGHT: &str = "\u{e06f}"; // chevron-right
pub const CHEVRON_DOWN: &str = "\u{e06d}"; // chevron-down
pub const CHEVRON_UP: &str = "\u{e070}"; // chevron-up
pub const REFRESH: &str = "\u{e145}"; // refresh
pub const RESYNC: &str = "\u{e6e3}"; // cloud-reload
pub const SETTINGS: &str = "\u{e154}"; // settings
pub const PLUS: &str = "\u{e13d}"; // plus
pub const MINUS: &str = "\u{e11c}"; // minus
pub const LOCATE: &str = "\u{e1db}"; // current-location
pub const SEARCH: &str = "\u{e151}"; // search
pub const TERMINAL: &str = "\u{e181}"; // terminal
pub const CALENDAR: &str = "\u{e063}"; // calendar
pub const CALENDAR_DAYS: &str = "\u{e2b9}"; // calendar-week
pub const CALENDAR_PLUS: &str = "\u{e2bc}"; // calendar-plus
pub const CALENDAR_CHECK: &str = "\u{e2b7}"; // calendar-tick
pub const SHUFFLE: &str = "\u{e15e}"; // arrows-shuffle
pub const UNDO: &str = "\u{e2a1}"; // arrow-back-up
pub const COPY: &str = "\u{e09e}"; // copy
pub const TRASH: &str = "\u{e18e}"; // trash
pub const ARCHIVE: &str = "\u{e041}"; // archive
pub const FLAG: &str = "\u{e0d1}"; // flag
pub const REPEAT: &str = "\u{e146}"; // repeat
pub const ALARM: &str = "\u{e03a}"; // alarm
pub const BELL: &str = "\u{e059}"; // bell
pub const SUN: &str = "\u{e178}"; // sun
pub const CHECK: &str = "\u{e06c}"; // check
pub const X: &str = "\u{e1b2}"; // x
pub const TIMER: &str = "\u{e1e0}"; // stopwatch
pub const TIMER_OFF: &str = "\u{e249}"; // stopwatch-off
pub const PLAY: &str = "\u{e13c}"; // player-play
pub const PAUSE: &str = "\u{e12e}"; // player-pause
pub const SKIP_FORWARD: &str = "\u{e160}"; // player-skip-forward
pub const SQUARE: &str = "\u{e167}"; // player-stop
pub const PASTE: &str = "\u{e3e8}"; // clipboard
pub const ELLIPSIS: &str = "\u{e0b6}"; // dots
pub const KEYBOARD: &str = "\u{e284}"; // keyboard
pub const INFO: &str = "\u{e0f9}"; // info-circle
pub const CIRCLE: &str = "\u{e076}"; // circle
pub const SERVER: &str = "\u{e153}"; // server
pub const RSS: &str = "\u{e14a}"; // rss
pub const HELP: &str = "\u{e082}"; // help
pub const LIST_TODO: &str = "\u{e4c3}"; // list-details
pub const TAG: &str = "\u{e17f}"; // tag
pub const SLIDERS: &str = "\u{e29a}"; // adjustments-horizontal
pub const SQUARE_CHECK: &str = "\u{e559}"; // square-check
pub const CHEVRONS_RIGHT: &str = "\u{e073}"; // chevrons-right
pub const CHEVRONS_DOWN_UP: &str = "\u{e228}"; // chevrons-inward
pub const CHEVRONS_UP_DOWN: &str = "\u{e211}"; // selector
pub const ARROW_RIGHT: &str = "\u{e049}"; // arrow-right
pub const CLOCK: &str = "\u{e087}"; // clock
pub const PALETTE: &str = "\u{e1dd}"; // palette
pub const BLEND: &str = "\u{e59c}"; // blend-mode
pub const GRIP: &str = "\u{e0eb}"; // grip-vertical
pub const PEN: &str = "\u{e172}"; // pencil
pub const BAN: &str = "\u{e051}"; // ban
pub const ALERT: &str = "\u{e193}"; // alert-triangle
pub const DOWNLOAD: &str = "\u{e0b2}"; // download
pub const MAP: &str = "\u{e110}"; // map
pub const MAP_PIN: &str = "\u{e111}"; // map-pin
pub const EXTERNAL_LINK: &str = "\u{e0b9}"; // external-link
pub const BOOK_OPEN: &str = "\u{e05f}"; // book
pub const LAYERS: &str = "\u{e529}"; // stack-open
pub const COPY_PLUS: &str = "\u{e3fd}"; // copy-plus
pub const CALENDAR_X: &str = "\u{e2bf}"; // calendar-x
pub const LOCK: &str = "\u{e10b}"; // lock
pub const NOTEBOOK_PEN: &str = "\u{e596}"; // notebook
pub const ALIGN_LEFT: &str = "\u{e185}"; // align-left
pub const GAUGE: &str = "\u{e1bf}"; // dashboard
pub const LIST_CHECKS: &str = "\u{e1d0}"; // list-check
pub const INDENT: &str = "\u{e108}"; // indent-increase
pub const OUTDENT: &str = "\u{e107}"; // indent-decrease
pub const LIST_PLUS: &str = "\u{e23f}"; // playlist-add
pub const FILTER_X: &str = "\u{e3b5}"; // filter-x
pub const PANEL_LEFT: &str = "\u{e12a}"; // layout-sidebar
pub const PANEL_RIGHT: &str = "\u{e431}"; // layout-sidebar-right
pub const PANEL_LEFT_CLOSE: &str = "\u{e21c}"; // layout-sidebar-left-collapse
pub const PANEL_LEFT_OPEN: &str = "\u{e21d}"; // layout-sidebar-left-expand
pub const PANEL_RIGHT_CLOSE: &str = "\u{e432}"; // layout-sidebar-right-collapse
pub const PANEL_RIGHT_OPEN: &str = "\u{e434}"; // layout-sidebar-right-expand

/// What a task list can show in place of its ring. These are in people's
/// data: add to them, but don't take one away.
pub const LIST_ICONS: [&str; 19] = [
    "\u{e0f7}", // inbox
    "\u{e062}", // briefcase
    "\u{e0f5}", // home
    "\u{e19f}", // user
    "\u{e0f2}", // heart
    "\u{e176}", // star
    "\u{e05f}", // book
    "\u{e234}", // school
    "\u{e093}", // code
    "\u{e1c2}", // bulb
    "\u{e15c}", // shopping-cart
    "\u{e204}", // wallet
    "\u{e0d7}", // folder
    "\u{e3a1}", // barbell
    "\u{e34c}", // music
    "\u{e1de}", // plane
    "\u{e096}", // coffee
    "\u{e1b1}", // tool
    "\u{e2de}", // leaf
];

// Service logos, from the font of them (assets/brands/brands.ttf), shown
// as the icon of a task list that comes from that service.
pub const TODOIST: &str = "\u{f8e0}";
pub const NEXTCLOUD: &str = "\u{f8e1}";
pub const CLICKUP: &str = "\u{f8e2}";
pub const GITHUB: &str = "\u{f8e3}";
pub const OBSIDIAN: &str = "\u{f8e4}";
pub const PROTON: &str = "\u{f8e5}";
// one glyph for each colour, drawn over each other
pub const GOOGLE: [&str; 4] = ["\u{f8e6}", "\u{f8e7}", "\u{f8e8}", "\u{f8e9}"];
pub const MICROSOFT: [&str; 4] = ["\u{f8ea}", "\u{f8eb}", "\u{f8ec}", "\u{f8ed}"];
