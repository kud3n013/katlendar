//! Reminders as system notifications: the core says what is due
//! ([`Reminders`]), `crate::notify` shows it, and what the person presses
//! comes back here. Runs with a window and, on Linux, without one while
//! Katlendar is closed to the tray.

use crate::api::Command;
use crate::model::*;
use crate::notify::{Button, Clock, Note, Notifier, Pressed, Waker, OPEN};
use crate::*;
use chrono::{DateTime, Local, TimeZone, Utc};
use eframe::egui;
use katlendar_core::reminders::{About, Item, Reminder, Reminders};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SNOOZE: &str = "snooze";
const DONE: &str = "done";
/// The key of the notification sent from the settings to try them.
const TRIAL: &str = "trial";
/// With nothing known to have changed, the data is looked through this
/// often at most.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// That Katlendar was awake is written down this often, so a crash does
/// not bring up reminders from long before it.
const SAVE_EVERY: Duration = Duration::from_secs(300);

/// `poll_sync` knows best what is due, so without a window it is asked at
/// least this often. A window asks it each time it is drawn.
const SYNC_LOOK_S: i64 = 30;

/// What a click on a notification asked to see.
pub struct Opened {
    /// nothing in particular when empty
    pub items: Vec<Item>,
    /// Wayland's leave to bring a window to the front
    pub token: Option<String>,
    /// the window was brought up for it
    raised: bool,
}

pub struct Reminding {
    state: Reminders,
    pub notifier: Notifier,
    clock: Clock,
    /// what shows, by key
    live: HashMap<String, Reminder>,
    next: Option<DateTime<Utc>>,
    looked: Option<Instant>,
    saved: Instant,
    pub opened: Option<Opened>,
}

impl Reminding {
    pub fn start(waker: Waker) -> Reminding {
        Reminding::with(Reminders::load(&Reminders::path()), waker)
    }

    fn with(state: Reminders, waker: Waker) -> Reminding {
        Reminding {
            state,
            notifier: Notifier::start(waker.clone()),
            clock: Clock::start(waker),
            live: HashMap::new(),
            next: None,
            looked: None,
            saved: Instant::now(),
            opened: None,
        }
    }

    /// The data or the settings changed: look again soon.
    pub fn changed(&mut self) {
        self.looked = None;
    }
}

impl Drop for Reminding {
    fn drop(&mut self) {
        self.state.save();
    }
}

/// Now, with the time zone; KATLENDAR_NOW overrides it as in `App::now`.
fn now() -> DateTime<Local> {
    testaid::get()
        .now
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .unwrap_or_else(Local::now)
}

/// A reminder with its buttons.
fn note(r: &Reminder, snooze_min: i64) -> Note {
    let mut buttons = vec![
        Button {
            id: OPEN,
            label: tr("Open").into(),
        },
        Button {
            id: SNOOZE,
            label: trf("Snooze {}", &[&fmt_duration(snooze_min)]),
        },
    ];
    if r.task.is_some() {
        buttons.push(Button {
            id: DONE,
            label: tr("Complete").into(),
        });
    }
    Note {
        key: r.key.clone(),
        title: r.title.clone(),
        body: r.body.clone(),
        buttons,
        quiet: false,
    }
}

impl App {
    /// Shows what is due, takes back what no longer holds, does what was
    /// pressed, and sets the clock for the next time. Called whenever the
    /// app is awake, with a window or without.
    pub fn poll_reminders(&mut self, ctx: &egui::Context) {
        while let Some(a) = self.remind.as_ref().and_then(|r| r.notifier.answer()) {
            self.take_answer(ctx, a);
        }
        let wake_for_sync = self.next_sync();
        let Some(r) = &mut self.remind else { return };
        let now = now();
        let due = r.next.is_some_and(|t| t <= now);
        if due || r.looked.is_none_or(|t| t.elapsed() > LOOK_EVERY) {
            r.looked = Some(Instant::now());
            let data = &self.data;
            let stale: Vec<String> = r
                .live
                .iter()
                .filter(|(_, l)| !Reminders::holds(data, &now, &l.items))
                .map(|(k, _)| k.clone())
                .collect();
            for key in stale {
                r.live.remove(&key);
                r.notifier.withdraw(&key);
            }
            let show = r.state.check(data, &now);
            // written down first: were it shown and then forgotten, it
            // would come again
            if !show.is_empty() || r.saved.elapsed() > SAVE_EVERY {
                r.state.save();
                r.saved = Instant::now();
            }
            for s in show {
                r.notifier.show(note(&s, data.prefs.notify.snooze_min));
                r.live.insert(s.key.clone(), s);
            }
            r.next = r.state.next(data, &now);
        }
        // whole seconds, so that it is not set anew in every frame
        let sync =
            wake_for_sync.and_then(|s| DateTime::from_timestamp(Utc::now().timestamp() + s, 0));
        // a made-up time never passes, so it is nothing to wait for
        let next = r.next.filter(|_| testaid::get().now.is_none());
        // the focus timer goes on without a window too
        let focus = self
            .data
            .focus_next(Utc::now())
            .filter(|_| testaid::get().now.is_none());
        r.clock.set(next.into_iter().chain(sync).chain(focus).min());
    }

    /// Does what was pressed on a notification.
    fn take_answer(&mut self, ctx: &egui::Context, a: crate::notify::Answer) {
        let snooze_min = self.data.prefs.notify.snooze_min;
        let Some(r) = &mut self.remind else { return };
        let of = r.live.remove(&a.key);
        if a.pressed != Pressed::Closed {
            // not every desktop closes one that was answered
            r.notifier.withdraw(&a.key);
        }
        let button = match &a.pressed {
            Pressed::Closed => return,
            Pressed::Note => OPEN,
            Pressed::Button(b) => b.as_str(),
        };
        match (button, of) {
            (OPEN, of) => {
                r.opened = Some(Opened {
                    items: of.map(|of| of.items).unwrap_or_default(),
                    token: a.token,
                    raised: false,
                });
            }
            (SNOOZE, Some(of)) => {
                r.state.snooze(&of.items, snooze_min, &now());
                r.state.save();
                r.changed();
            }
            (DONE, Some(of)) => {
                // ticked off already meanwhile: it must not be opened again
                let open = |t: &u64| self.data.task(*t).is_some_and(|t| !t.done);
                if let Some(id) = of.task.filter(open) {
                    let res = self.act(Command::ToggleTask { id });
                    self.tell(ctx, &res);
                }
            }
            (button, None) if a.key == crate::focus::KEY => self.focus_pressed(ctx, button),
            _ => {}
        }
    }

    /// Seconds until syncing has something to do that nothing but the clock
    /// would wake a hidden window for. A change made here goes out in any
    /// case; reminders also need the events as they are now.
    fn next_sync(&self) -> Option<i64> {
        let synced =
            !self.data.accounts.is_empty() || self.data.calendars.iter().any(|c| c.url.is_some());
        if !synced {
            return None;
        }
        let now = self.sync_time();
        let wait = |at: f64| (at - now).max(0.0) as i64 + 1;
        // changed a moment ago, as by a tick on a notification: `poll_sync`
        // has yet to set the time it goes out
        let edits = self
            .outbox_changed
            .map(|t| wait(if t.is_nan() { now } else { t }));
        let regular = (self.data.prefs.notify.on)
            .then(|| wait(self.last_auto_sync + SYNC_EVERY_S).min(SYNC_LOOK_S));
        edits.into_iter().chain(regular).min()
    }

    /// The leave to come forward for a click on a notification, when one
    /// waits for a window to be opened.
    pub fn wants_window(&mut self) -> Option<Option<String>> {
        let o = self.remind.as_mut()?.opened.as_mut()?;
        Some(o.token.take())
    }

    /// Brings the window up for a click on a notification.
    pub fn raise_for_reminder(&mut self, ctx: &egui::Context) {
        let Some(o) = self.remind.as_mut().and_then(|r| r.opened.as_mut()) else {
            return;
        };
        if std::mem::replace(&mut o.raised, true) {
            return;
        }
        self.show_window(ctx);
        // where a window can't take the front by itself, it is marked
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
            egui::UserAttentionType::Informational,
        ));
        ctx.request_repaint();
    }

    /// Shows what a clicked notification was about: its day, and its card
    /// when it is one thing. Called where the window is drawn.
    pub fn show_reminded(&mut self, ctx: &egui::Context) {
        // the first passes of a window don't know its size yet
        if ctx.cumulative_pass_nr() < 3 {
            if self.remind.as_ref().is_some_and(|r| r.opened.is_some()) {
                ctx.request_repaint();
            }
            return;
        }
        let Some(o) = self.remind.as_mut().and_then(|r| r.opened.take()) else {
            return;
        };
        self.show_items(ctx, &o.items);
    }

    fn show_items(&mut self, ctx: &egui::Context, items: &[Item]) {
        let middle = egui::Rect::from_center_size(ctx.content_rect().center(), egui::Vec2::ZERO);
        match items {
            [Item {
                about: About::Event(id),
                ..
            }] if self.data.event(*id).is_some() => self.turn_to_event(*id),
            _ => self.turn_to(Self::now()),
        }
        if let [one] = items {
            match one.about {
                About::Event(id) if self.data.event(id).is_some() => self.peek_event(id, middle),
                About::Task(id) if self.data.task(id).is_some() => self.peek_task(id, middle),
                _ => {}
            }
        }
    }

    /// Turns the calendar to the day and hour of an event.
    pub fn turn_to_event(&mut self, id: u64) {
        let Some(e) = self.data.event(id) else { return };
        self.turn_to(match e.all_day {
            true => e.start.date().and_time(Self::now().time()),
            false => e.start,
        });
    }

    /// Turns the calendar to `at`: its day, scrolled to its hour.
    fn turn_to(&mut self, at: chrono::NaiveDateTime) {
        self.anchor_to(at.date());
        let p = &self.data.prefs;
        let min = opening_scroll_min(at) - p.grid_start_h * 60;
        self.scroll_to = Some((min as f32 / 60.0 * p.hour_height()).max(0.0));
    }

    /// Shows a made-up reminder, to see how they look.
    pub fn try_notification(&self) {
        let Some(r) = &self.remind else { return };
        let min = self.data.prefs.notify.snooze_min;
        r.notifier.show(Note {
            key: TRIAL.into(),
            title: tr("A reminder from Katlendar").into(),
            body: tr("This is how reminders look.").into(),
            buttons: note(
                &Reminder {
                    key: String::new(),
                    title: String::new(),
                    body: String::new(),
                    items: vec![],
                    task: None,
                },
                min,
            )
            .buttons,
            quiet: false,
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::notify::Answer;
    use katlendar_core::reminders::Kind;

    /// Presses Complete or Snooze on a reminder that this task is due.
    pub fn press(app: &mut App, ctx: &egui::Context, task: u64, complete: bool) {
        let waker = app.waker.clone();
        let r = app
            .remind
            .get_or_insert_with(|| Reminding::with(Reminders::default(), waker));
        r.live.insert(
            "k".into(),
            Reminder {
                key: "k".into(),
                title: "t".into(),
                body: String::new(),
                items: vec![Item {
                    about: About::Task(task),
                    kind: Kind::Due,
                    moment: App::now(),
                }],
                task: Some(task),
            },
        );
        let button = if complete { DONE } else { SNOOZE };
        app.take_answer(ctx, answer(Pressed::Button(button.into())));
    }

    /// The sample with a reminder of a planned task showing, nothing of it
    /// kept and nothing sent to the desktop.
    fn showing() -> (App, egui::Context, u64, u64) {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        let (event, task) = app
            .data
            .events
            .iter()
            .filter_map(|e| Some((e.id, e.task_id?)))
            .find(|(_, t)| app.data.task(*t).is_some_and(|t| !t.done))
            .unwrap();
        let mut r = Reminding::with(Reminders::default(), app.waker.clone());
        r.live.insert(
            "k".into(),
            Reminder {
                key: "k".into(),
                title: "t".into(),
                body: String::new(),
                items: vec![Item {
                    about: About::Event(event),
                    kind: Kind::Planned,
                    moment: app.data.event(event).unwrap().start,
                }],
                task: Some(task),
            },
        );
        app.remind = Some(r);
        (app, egui::Context::default(), event, task)
    }

    fn answer(pressed: Pressed) -> Answer {
        Answer {
            key: "k".into(),
            pressed,
            token: Some("token".into()),
        }
    }

    #[test]
    fn a_task_is_ticked_off_once_and_can_be_undone() {
        let (mut app, ctx, _, task) = showing();
        app.take_answer(&ctx, answer(Pressed::Button(DONE.into())));
        assert!(app.data.task(task).unwrap().done);
        // a second press finds nothing to do, rather than opening it again
        app.take_answer(&ctx, answer(Pressed::Button(DONE.into())));
        assert!(app.data.task(task).unwrap().done);
        app.do_undo(&ctx);
        assert!(!app.data.task(task).unwrap().done);
    }

    #[test]
    fn one_done_meanwhile_stays_done() {
        let (mut app, ctx, _, task) = showing();
        let _ = app.act(Command::ToggleTask { id: task });
        app.take_answer(&ctx, answer(Pressed::Button(DONE.into())));
        assert!(app.data.task(task).unwrap().done);
    }

    #[test]
    fn a_click_opens_what_it_was_about_and_closing_opens_nothing() {
        let (mut app, ctx, event, _) = showing();
        app.take_answer(&ctx, answer(Pressed::Closed));
        assert!(app.wants_window().is_none());

        let (mut app2, _, _, _) = showing();
        app2.take_answer(&ctx, answer(Pressed::Note));
        assert_eq!(app2.wants_window(), Some(Some("token".into())));
        let items = &app2.remind.as_ref().unwrap().opened.as_ref().unwrap().items;
        assert_eq!(items[0].about, About::Event(event));
        // one from an earlier run still brings the window up
        app.take_answer(&ctx, answer(Pressed::Note));
        assert!(app.wants_window().is_some());
    }

    #[test]
    fn a_tick_goes_out_soon_without_a_window() {
        let (mut app, ctx, _, task) = showing();
        app.data.accounts.push(Account::default());
        app.last_auto_sync = app.sync_time();
        app.synced_on_start = true;
        // nothing changed: it only looks around now and then
        assert_eq!(app.next_sync(), Some(SYNC_LOOK_S));

        app.take_answer(&ctx, answer(Pressed::Button(DONE.into())));
        assert!(app.data.task(task).unwrap().done);
        app.outbox_changed = Some(f64::NAN); // as for a synced task
        assert_eq!(app.next_sync(), Some(1));
        app.poll_sync(&ctx);
        let at = app.outbox_changed.expect("not sent yet");
        assert!(!at.is_nan());
        assert!(app.next_sync().unwrap() <= PUSH_AFTER_S as i64 + 1);

        // with notifications off only the change is waited for
        app.data.prefs.notify.on = false;
        assert!(app.next_sync().unwrap() <= PUSH_AFTER_S as i64 + 1);
        app.outbox_changed = None;
        assert_eq!(app.next_sync(), None);
    }

    #[test]
    fn only_a_single_task_can_be_ticked_off() {
        let (app, ..) = showing();
        let mut r = app.remind.as_ref().unwrap().live["k"].clone();
        let ids = |r: &Reminder| {
            let n = note(r, 10);
            n.buttons.iter().map(|b| b.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(&r), [OPEN, SNOOZE, DONE]);
        r.task = None;
        assert_eq!(ids(&r), [OPEN, SNOOZE]);
    }
}
