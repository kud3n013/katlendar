//! Glyphs of the Lucide icon font (assets/lucide/lucide.ttf).

#![allow(dead_code)]

pub const MENU: &str = "\u{e115}"; // menu
pub const CHEVRON_LEFT: &str = "\u{e06e}"; // chevron-left
pub const CHEVRON_RIGHT: &str = "\u{e06f}"; // chevron-right
pub const CHEVRON_DOWN: &str = "\u{e06d}"; // chevron-down
pub const CHEVRON_UP: &str = "\u{e070}"; // chevron-up
pub const REFRESH: &str = "\u{e145}"; // refresh-cw
pub const RESYNC: &str = "\u{e6e3}"; // cloud-sync
pub const SETTINGS: &str = "\u{e154}"; // settings
pub const PLUS: &str = "\u{e13d}"; // plus
pub const MINUS: &str = "\u{e11c}"; // minus
pub const LOCATE: &str = "\u{e1db}"; // locate-fixed
pub const SEARCH: &str = "\u{e151}"; // search
pub const TERMINAL: &str = "\u{e181}"; // terminal
pub const CALENDAR: &str = "\u{e063}"; // calendar
pub const CALENDAR_DAYS: &str = "\u{e2b9}"; // calendar-days
pub const CALENDAR_PLUS: &str = "\u{e2bc}"; // calendar-plus
pub const CALENDAR_CHECK: &str = "\u{e2b7}"; // calendar-check
pub const SHUFFLE: &str = "\u{e15e}"; // shuffle
pub const UNDO: &str = "\u{e2a1}"; // undo-2
pub const COPY: &str = "\u{e09e}"; // copy
pub const TRASH: &str = "\u{e18e}"; // trash-2
pub const ARCHIVE: &str = "\u{e041}"; // archive
pub const FLAG: &str = "\u{e0d1}"; // flag
pub const REPEAT: &str = "\u{e146}"; // repeat
pub const ALARM: &str = "\u{e03a}"; // alarm-clock
pub const BELL: &str = "\u{e059}"; // bell
pub const SUN: &str = "\u{e178}"; // sun
pub const CHECK: &str = "\u{e06c}"; // check
pub const X: &str = "\u{e1b2}"; // x
pub const TIMER: &str = "\u{e1e0}"; // timer
pub const TIMER_OFF: &str = "\u{e249}"; // timer-off
pub const PLAY: &str = "\u{e13c}"; // play
pub const PAUSE: &str = "\u{e12e}"; // pause
pub const SKIP_FORWARD: &str = "\u{e160}"; // skip-forward
pub const SQUARE: &str = "\u{e167}"; // square
pub const PASTE: &str = "\u{e3e8}"; // clipboard-paste
pub const ELLIPSIS: &str = "\u{e0b6}"; // ellipsis
pub const KEYBOARD: &str = "\u{e284}"; // keyboard
pub const INFO: &str = "\u{e0f9}"; // info
pub const CIRCLE: &str = "\u{e076}"; // circle
pub const SERVER: &str = "\u{e153}"; // server
pub const RSS: &str = "\u{e14a}"; // rss
pub const HELP: &str = "\u{e082}"; // circle-help
pub const LIST_TODO: &str = "\u{e4c3}"; // list-todo
pub const TAG: &str = "\u{e17f}"; // tag
pub const SLIDERS: &str = "\u{e29a}"; // sliders-horizontal
pub const SQUARE_CHECK: &str = "\u{e559}"; // square-check
pub const CHEVRONS_RIGHT: &str = "\u{e073}"; // chevrons-right
pub const CHEVRONS_DOWN_UP: &str = "\u{e228}"; // chevrons-down-up
pub const CHEVRONS_UP_DOWN: &str = "\u{e211}"; // chevrons-up-down
pub const ARROW_RIGHT: &str = "\u{e049}"; // arrow-right
pub const CLOCK: &str = "\u{e087}"; // clock
pub const PALETTE: &str = "\u{e1dd}"; // palette
pub const BLEND: &str = "\u{e59c}"; // blend
pub const GRIP: &str = "\u{e0eb}"; // grip-vertical
pub const PEN: &str = "\u{e172}"; // square-pen
pub const BAN: &str = "\u{e051}"; // ban
pub const ALERT: &str = "\u{e193}"; // triangle-alert
pub const DOWNLOAD: &str = "\u{e0b2}"; // download
pub const MAP: &str = "\u{e110}"; // map
pub const MAP_PIN: &str = "\u{e111}"; // map-pin
pub const EXTERNAL_LINK: &str = "\u{e0b9}"; // external-link
pub const BOOK_OPEN: &str = "\u{e05f}"; // book-open
pub const LAYERS: &str = "\u{e529}"; // layers-3
pub const COPY_PLUS: &str = "\u{e3fd}"; // copy-plus
pub const CALENDAR_X: &str = "\u{e2bf}"; // calendar-x-2
pub const LOCK: &str = "\u{e10b}"; // lock
pub const NOTEBOOK_PEN: &str = "\u{e596}"; // notebook-pen
pub const ALIGN_LEFT: &str = "\u{e185}"; // align-left
pub const GAUGE: &str = "\u{e1bf}"; // gauge
pub const LIST_CHECKS: &str = "\u{e1d0}"; // list-checks
pub const INDENT: &str = "\u{e108}"; // indent-increase
pub const OUTDENT: &str = "\u{e107}"; // indent-decrease
pub const LIST_PLUS: &str = "\u{e23f}"; // list-plus
pub const FILTER_X: &str = "\u{e3b5}"; // filter-x
pub const PANEL_LEFT: &str = "\u{e12a}"; // panel-left
pub const PANEL_RIGHT: &str = "\u{e431}"; // panel-right
pub const PANEL_LEFT_CLOSE: &str = "\u{e21c}"; // panel-left-close
pub const PANEL_LEFT_OPEN: &str = "\u{e21d}"; // panel-left-open
pub const PANEL_RIGHT_CLOSE: &str = "\u{e432}"; // panel-right-close
pub const PANEL_RIGHT_OPEN: &str = "\u{e434}"; // panel-right-open

/// What a task list can show in place of its ring.
pub const LIST_ICONS: [&str; 19] = [
    "\u{e0f7}", // inbox
    "\u{e062}", // briefcase
    "\u{e0f5}", // home
    "\u{e19f}", // user
    "\u{e0f2}", // heart
    "\u{e176}", // star
    "\u{e05f}", // book-open
    "\u{e234}", // graduation-cap
    "\u{e093}", // code
    "\u{e1c2}", // lightbulb
    "\u{e15c}", // shopping-cart
    "\u{e204}", // wallet
    "\u{e0d7}", // folder
    "\u{e3a1}", // dumbbell
    "\u{e34c}", // music-4
    "\u{e1de}", // plane
    "\u{e096}", // coffee
    "\u{e1b1}", // wrench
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
