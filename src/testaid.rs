//! Test aids: environment variables that set the app up for a picture
//! (`--screenshot`) or a manual check. They are read once, at the first
//! call to [`get`], so the list below is every one there is.
//!
//! Not here, because they are not test aids: `KATLENDAR_PASS` (the password
//! for `--check-caldav`), `KATLENDAR_PROTON_APPVERSION` (a user override) and
//! the `KATLENDAR_TEST_*` server addresses of the integration tests.
//!
//! Marked *(picture)* below: only honoured when a screenshot is being taken.

use std::sync::OnceLock;

use crate::model::{Account, Calendar, Data, TaskList, EVENT_COLORS};
use chrono::NaiveDateTime;
use eframe::egui;

/// What a new block window is opened as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Create {
    Block,
    /// as after choosing Frame in that window
    Frame,
}

#[derive(Debug, Default)]
pub struct Aids {
    /// `KATLENDAR_NOW=2026-11-11T10:30`: the current time
    pub now: Option<NaiveDateTime>,
    /// `KATLENDAR_WINDOW=760x480`: the window size *(picture)*
    pub window: Option<egui::Vec2>,
    /// `KATLENDAR_THEME=light|dark` *(picture)*
    pub theme: Option<String>,
    /// `KATLENDAR_FONT=<family>`: a font other than the system's
    pub font: Option<String>,
    /// `KATLENDAR_SLOT=<minutes>`: the grid slot length *(picture)*
    pub slot: Option<i64>,
    /// `KATLENDAR_FIRST_DAY=<0..6>`: the day weeks start on, 0 for Sunday *(picture)*
    pub first_day: Option<u8>,
    /// `KATLENDAR_PANEL_RIGHT`: the task panel on the right
    pub panel_right: bool,
    /// `KATLENDAR_NARROW`: as if the window were narrow *(picture)*
    pub narrow: bool,
    /// `KATLENDAR_DAYS=3`: show that many days *(picture)*
    pub days: Option<u8>,
    /// `KATLENDAR_VIEW=agenda|week|2weeks|month`: open that view *(picture)*
    pub view: Option<String>,
    /// `KATLENDAR_NAV=<n>`: turn that many pages just before the picture *(picture)*
    pub nav: Option<i64>,
    /// `KATLENDAR_NAV_DAYS=<n>`: move that many single days, as the day keys do *(picture)*
    pub nav_days: Option<i64>,
    /// `KATLENDAR_DEMO_ACCOUNT`: a signed-in account with calendars and lists *(picture)*
    pub demo_account: bool,
    /// `KATLENDAR_GREY`: scheduled tasks are done and every frame skips tomorrow
    pub grey: bool,
    /// `KATLENDAR_BUFFERS`: 30 minutes before and 15 after each Work event, and
    /// the first lunch has its own buffer, 30 minutes after
    pub buffers: bool,
    /// `KATLENDAR_PLAN`: scheduled tasks are flexible, a new event is on top of
    /// the next one, and Plan my tasks has just run *(picture)*
    pub plan: bool,
    /// `KATLENDAR_BLOCKS=dynamic`: blocks painted as gradients of their colours *(picture)*
    pub blocks_dynamic: bool,
    /// `KATLENDAR_SHOW_MENU=<name>`: a menu, shown in a window: a block's
    /// right-click menu (event, task), the task panel's options (options),
    /// the task panel's right-click menu (panel, or rail as folded) or the
    /// help button's (help), or the focus timer's (focus, with
    /// `KATLENDAR_FOCUS`), or the lists a task can move to (move). The header's calendars menu (calendars) opens
    /// where it always does *(picture)*
    pub show_menu: Option<String>,
    /// `KATLENDAR_SHOW_PICK=<name>`: the dropdown of calendars or task lists
    /// of that name (ccal, clist, cal, tlist, fcal, flists, defcal, deflist) is open
    pub show_pick: Option<String>,
    /// `KATLENDAR_TYPE=<text>`: that is typed once a menu is open *(picture)*
    pub type_text: Option<String>,
    /// `KATLENDAR_CALENDARS=<n>`: that many calendars, and as many task
    /// lists, of several accounts *(picture)*
    pub calendars: Option<usize>,
    /// `KATLENDAR_SHOW_SETTINGS=<page>`: the settings fill the window (general, appearance, active, lists, tags, colours, planner, focus, frames, notifications, quick, calendars, maps, mcp, shortcuts, info)
    pub show_settings: Option<String>,
    /// `KATLENDAR_SETTINGS_QUERY=<text>`: typed into the settings search
    pub settings_query: Option<String>,
    /// `KATLENDAR_SHORTCUT_QUERY=<text>`: typed into the shortcut search
    pub shortcut_query: Option<String>,
    /// `KATLENDAR_SUB_KIND=<n>`: which kind of integration is being set up
    pub sub_kind: Option<u8>,
    /// `KATLENDAR_GITHUB_STEP=code|choose`: a GitHub sign-in waiting for
    /// that, with the form of kind 9 open *(picture)*
    pub github_step: Option<String>,
    /// `KATLENDAR_SUB_URL=<url>`: a subscription address being typed
    pub sub_url: Option<String>,
    /// `KATLENDAR_SHOW_CREATE[=frame]`: the new block window is open
    pub show_create: Option<Create>,
    /// `KATLENDAR_CREATE_AT=15`: its block starts at that hour (default ten)
    pub create_at: u32,
    /// `KATLENDAR_SHOW_FRAME`: the first frame's editor is open *(picture)*
    pub show_frame: bool,
    /// `KATLENDAR_SHOW_EDIT=<n>`: the editor of the nth block is open *(picture)*
    pub show_edit: Option<usize>,
    /// `KATLENDAR_SHOW_PEEK=<n>|task|<title>`: the card of details of the nth
    /// block, or of the first task in the panel or the one of that name, is open, as one click opens it *(picture)*
    pub show_peek: Option<String>,
    /// `KATLENDAR_SHOW_NEWTASK=<list>`: a new task opened as that list's + does
    pub show_newtask: Option<String>,
    /// `KATLENDAR_SHOW_TASK=<title>`: the editor of the task of that name is open
    pub show_task: Option<String>,
    /// `KATLENDAR_SUBTASKS=<title>`: the task of that name has its subtasks
    /// unfolded in the panel
    pub subtasks: Option<String>,
    /// `KATLENDAR_NOTES=<title>=<file>`: the task of that name has the text
    /// of that file as its notes, for long and deep checklists
    pub notes: Option<String>,
    /// `KATLENDAR_UNDER=<title>=<parent>`: that task is a subtask of the
    /// other on its server, in its list, and nothing is due *(picture)*
    pub under: Option<String>,
    /// `KATLENDAR_FOLD=<words>`: the subtasks with those words are folded
    pub fold: Option<String>,
    /// `KATLENDAR_RENAME=<title>[#<n>]`: the task of that name is being
    /// renamed in its list, or its nth subtask (from 0) with `#n`
    pub rename: Option<String>,
    /// `KATLENDAR_QUICK=<text>`: the new task bar (Ctrl+T) open with that typed in
    pub quick: Option<String>,
    /// `KATLENDAR_LIST_EDIT=<list>`: that list has an icon and its editor is open
    pub list_edit: Option<String>,
    /// `KATLENDAR_NEW_LIST`: the new-list window open, as the + button opens it *(picture)*
    pub new_list: bool,
    /// `KATLENDAR_DRAG="title@x,y"`: that task, or that row of the colour
    /// priority ("Tags"), or that subtask, held as if dragged, pointer at x,y
    /// *(picture)*
    pub drag: Option<(String, egui::Pos2)>,
    /// `KATLENDAR_MORPH=<0..1>`: the task panel held that far between the rail and open *(picture)*
    pub morph: Option<f32>,
    /// `KATLENDAR_FLYER=<list>[=<name>]`: that list hangs open beside the
    /// rail, as when its icon is hovered, under the new name if one is
    /// given; with `KATLENDAR_MORPH=0` *(picture)*
    pub flyer: Option<(String, Option<String>)>,
    /// `KATLENDAR_SHOW_FEEDBACK`: the feedback window is open *(picture)*
    pub show_feedback: bool,
    /// `KATLENDAR_GO_TO`: the small month of the header's date title open *(picture)*
    pub go_to: bool,
    /// `KATLENDAR_FOCUS=work|break|paused|over`: the first planned task is on
    /// now, with the focus timer in that state *(picture)*
    pub focus: Option<String>,
    /// `KATLENDAR_UNREADABLE=data|settings|passwords`, or several with
    /// commas, each with `-shut` or `-unknown` for another reason: the notice
    /// that that file could not be read *(picture)*
    pub unreadable: Option<String>,
    /// `KATLENDAR_ASK_REMOVE=account|feed`: the settings ask before signing
    /// out of the demo account (with `KATLENDAR_DEMO_ACCOUNT`), or before
    /// unsubscribing from a sample feed *(picture)*
    pub ask_remove: Option<String>,
    /// `KATLENDAR_UNSAVED=<why>`: the demo account's renewed sign-in could not
    /// be saved (with `KATLENDAR_DEMO_ACCOUNT`) *(picture)*
    pub unsaved: Option<String>,
    /// `KATLENDAR_SAY=<text>`: that message shows *(picture)*
    pub say: Option<String>,
    /// `KATLENDAR_DUE=move|remove|removed`: a task was just put after its due
    /// date, or unscheduled with a due date that may go or went *(picture)*
    pub due: Option<String>,
    /// `KATLENDAR_UPDATE=<version>`: the notice that that version is out *(picture)*
    pub update: Option<String>,
    /// `KATLENDAR_PACMAN=1` with it: as a copy pacman installed words it *(picture)*
    pub pacman: bool,
    /// `KATLENDAR_GEO=<lat>,<lon>`: every sample place with a text is at that spot *(picture)*
    pub geo: Option<(f64, f64)>,
    /// `KATLENDAR_PICK[=<words>]`: the first place field drawn opens its
    /// picker, searching those words if there are any *(picture)*
    pub pick: Option<String>,
    /// `KATLENDAR_MAPS=google`: places come from Google Maps, with no key
    /// saved yet *(picture)*
    pub maps_google: bool,
    /// `KATLENDAR_REPEAT=<field>`: that repeat field (crep, erep, rep)
    /// repeats every 2 weeks on Mo and We, 10 times
    pub repeat: Option<String>,
    /// `KATLENDAR_OWN_COLOUR`: every colour palette drawn has its own-colour
    /// picker unfolded *(picture)*
    pub own_colour: bool,
    /// `KATLENDAR_LABEL=#9f7fa7,Gym`: the first event that is no task's
    /// carries a label of that colour and name, as from Google *(picture)*
    pub label: Option<([u8; 3], String)>,
}

/// The aids, read once.
pub fn get() -> &'static Aids {
    static AIDS: OnceLock<Aids> = OnceLock::new();
    AIDS.get_or_init(|| read(|k| std::env::var(k).ok()))
}

fn read(var: impl Fn(&str) -> Option<String>) -> Aids {
    let set = |k: &str| var(&format!("KATLENDAR_{k}"));
    let on = |k: &str| set(k).is_some();
    let num = |k: &str| set(k).and_then(|v| v.trim().parse::<i64>().ok());
    Aids {
        now: set("NOW").and_then(|v| NaiveDateTime::parse_from_str(&v, "%Y-%m-%dT%H:%M").ok()),
        window: set("WINDOW").and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some(egui::vec2(w.parse().ok()?, h.parse().ok()?))
        }),
        theme: set("THEME"),
        font: set("FONT"),
        slot: num("SLOT"),
        first_day: num("FIRST_DAY")
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n < 7),
        panel_right: on("PANEL_RIGHT"),
        narrow: on("NARROW"),
        days: set("DAYS").and_then(|v| v.parse().ok()),
        view: set("VIEW"),
        nav: num("NAV"),
        nav_days: num("NAV_DAYS"),
        demo_account: on("DEMO_ACCOUNT"),
        flyer: set("FLYER").map(|v| match v.split_once('=') {
            Some((l, n)) => (l.to_string(), Some(n.to_string())),
            None => (v, None),
        }),
        grey: on("GREY"),
        buffers: on("BUFFERS"),
        plan: on("PLAN"),
        blocks_dynamic: set("BLOCKS").is_some_and(|v| v.eq_ignore_ascii_case("dynamic")),
        show_menu: set("SHOW_MENU"),
        show_pick: set("SHOW_PICK"),
        type_text: set("TYPE"),
        calendars: set("CALENDARS").and_then(|v| v.parse().ok()),
        show_settings: set("SHOW_SETTINGS"),
        settings_query: set("SETTINGS_QUERY"),
        shortcut_query: set("SHORTCUT_QUERY"),
        sub_kind: set("SUB_KIND").and_then(|v| v.parse().ok()),
        github_step: set("GITHUB_STEP"),
        sub_url: set("SUB_URL"),
        show_create: set("SHOW_CREATE").map(|v| {
            if v == "frame" {
                Create::Frame
            } else {
                Create::Block
            }
        }),
        create_at: set("CREATE_AT")
            .and_then(|h| h.parse::<u32>().ok())
            .filter(|h| *h < 23)
            .unwrap_or(10),
        show_frame: on("SHOW_FRAME"),
        show_edit: set("SHOW_EDIT").and_then(|v| v.parse().ok()),
        show_peek: set("SHOW_PEEK"),
        show_newtask: set("SHOW_NEWTASK"),
        show_task: set("SHOW_TASK"),
        subtasks: set("SUBTASKS"),
        notes: set("NOTES"),
        under: set("UNDER"),
        fold: set("FOLD"),
        rename: set("RENAME"),
        quick: set("QUICK"),
        list_edit: set("LIST_EDIT"),
        new_list: on("NEW_LIST"),
        show_feedback: on("SHOW_FEEDBACK"),
        go_to: on("GO_TO"),
        focus: set("FOCUS"),
        unreadable: set("UNREADABLE"),
        ask_remove: set("ASK_REMOVE"),
        unsaved: set("UNSAVED"),
        say: set("SAY"),
        due: set("DUE"),
        update: set("UPDATE"),
        pacman: set("PACMAN").is_some(),
        repeat: set("REPEAT"),
        own_colour: on("OWN_COLOUR"),
        label: set("LABEL").and_then(|v| {
            let (hex, name) = v.split_once(',').unwrap_or((&v, ""));
            Some((crate::model::parse_hex(hex)?, name.trim().to_string()))
        }),
        geo: set("GEO").and_then(|v| crate::model::parse_geo_uri(&format!("geo:{v}"))),
        pick: set("PICK"),
        maps_google: set("MAPS").is_some_and(|v| v.eq_ignore_ascii_case("google")),
        morph: set("MORPH")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .map(|t| t.clamp(0.0, 1.0)),
        drag: set("DRAG").and_then(|v| {
            let (title, at) = v.rsplit_once('@')?;
            let (x, y) = at.split_once(',')?;
            Some((
                title.to_string(),
                egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?),
            ))
        }),
    }
}

/// Makes the sample data hold `n` calendars and `n` task lists (the Inbox
/// is one more), as they come from several accounts and subscriptions: two
/// of one name, one with accents, one with a long name.
pub fn many_calendars(data: &mut Data, n: usize) {
    let account = |id: u64, username: &str| Account {
        id,
        username: username.into(),
        home: Some("https://example.org/".into()),
        ..Default::default()
    };
    data.accounts.push(Account {
        google: true,
        ..account(700, "sam@example.com")
    });
    data.accounts.push(Account {
        microsoft: true,
        ..account(701, "sam.taylor@university.example")
    });
    data.accounts.push(Account {
        server: "https://cloud.example.org".into(),
        nextcloud: true,
        ..account(702, "sam")
    });
    const NAMES: [(Option<u64>, &str); 13] = [
        (Some(700), "Family"),
        (Some(701), "Calendar"),
        (Some(700), "Ngày lễ ở Việt Nam"),
        (Some(702), "Family"),
        (None, "Public holidays"),
        (Some(701), "Semester 1"),
        (Some(700), "Courses"),
        (Some(702), "Films to see"),
        (
            Some(701),
            "Faculty of Engineering: seminars, defences and guest lectures",
        ),
        (Some(700), "😎 My things"),
        (None, "Football"),
        (Some(702), "Garden"),
        (Some(700), "Birthdays"),
    ];
    let own = (data.calendars.len(), data.lists.len());
    data.calendars.truncate(n);
    data.lists.truncate(n);
    for i in 0..n {
        let (account, name) = NAMES[i % NAMES.len()];
        let name = match i / NAMES.len() {
            0 => name.to_string(),
            round => format!("{name} {}", round + 1),
        };
        let color = EVENT_COLORS[i % EVENT_COLORS.len()].0;
        if own.0 + i < n {
            data.calendars.push(Calendar {
                id: 710 + i as u64,
                name: name.clone(),
                color,
                visible: true,
                account,
                url: account
                    .is_none()
                    .then(|| "https://example.org/a.ics".into()),
                ..Default::default()
            });
        }
        if own.1 + i < n {
            data.lists.push(TaskList {
                id: 1710 + i as u64,
                name,
                color,
                account,
                ..Default::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Aids {
        read(|k| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string()))
    }

    #[test]
    fn nothing_set_means_nothing_changes() {
        let a = with(&[]);
        assert!(a.now.is_none() && a.show_create.is_none() && !a.grey);
        assert_eq!(a.create_at, 10);
    }

    #[test]
    fn values_are_parsed() {
        let a = with(&[
            ("KATLENDAR_WINDOW", "760x480"),
            ("KATLENDAR_DRAG", "Write a@12, 34"),
            ("KATLENDAR_SHOW_CREATE", "frame"),
            ("KATLENDAR_CREATE_AT", "23"),
            ("KATLENDAR_NOW", "2026-11-11T10:30"),
            ("KATLENDAR_GEO", "51.5, -0.12"),
            ("KATLENDAR_FLYER", "Work=A long name = still one"),
        ]);
        assert_eq!(
            a.flyer,
            Some(("Work".into(), Some("A long name = still one".into())))
        );
        assert_eq!(a.geo, Some((51.5, -0.12)));
        assert_eq!(a.window, Some(egui::vec2(760.0, 480.0)));
        assert_eq!(a.drag, Some(("Write a".into(), egui::pos2(12.0, 34.0))));
        assert_eq!(a.show_create, Some(Create::Frame));
        assert_eq!(
            a.create_at, 10,
            "an hour too late for a block falls back to ten"
        );
        assert!(a.now.is_some());
    }
}
