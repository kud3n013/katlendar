# Architecture

How Katlendar's code is laid out, why, and where new code goes. It is
written for a person maintaining the app by hand. It describes the shape of
the code, not every file, so it should rarely need to change.

How the code got this way, the ideas that were weighed and the build times
measured along the way are in
[research/restructure-2026.md](research/restructure-2026.md).

## In one paragraph

Katlendar keeps one person's events, tasks, task lists, calendars and frames
in one JSON file and the settings in another. It shows them in an egui
window, plans tasks into free time, and syncs with Google, Microsoft 365,
CalDAV servers such as Nextcloud, Proton, Todoist and ClickUp, and with the
notes of an Obsidian vault on the same computer, on background threads. From
GitHub it only reads. A command line and an MCP server work on the same data,
and a local HTTP API reads it. They all stand on one core that knows nothing about egui.

## The four packages

| Package | What it is |
|---|---|
| `katlendar` (the root, `src/`) | the window: window state and drawing |
| `crates/katlendar-core` | everything that is not drawing: the data, its rules, the planner, sync, and the ways in for other programs |
| `crates/katlendar-cli` | the `katlendar-cli` command line |
| `crates/katlendar-mcp` | the `katlendar-mcp` server, which speaks MCP over stdio; [mcp.md](mcp.md) says how to set it up |

- **The core is a crate of its own** so that the compiler, not a code
  review, keeps egui out of it. That is what lets the command line, the MCP
  server and the tests use the same rules as the window.
- **The app stays at the root**, because the release workflow, `cargo deb`
  and `cargo run` expect the program there.
- **Few packages, on purpose.** Each one more is another manifest and
  another place to look. Split again only when a measurement says so.
- **Every release holds all three programs side by side**, because
  Settings › MCP points agents at the `katlendar-mcp` next to the running
  app.

## The layout

```
Cargo.toml              the workspace, and the `katlendar` app package
src/                    the egui app: window state and drawing
  app.rs                the App struct, and running a Command with undo
  frame.rs              one frame of the window, and the screenshot mode
  commands.rs           what can be asked for by key, menu or command bar
  theme.rs, controls.rs, motion.rs
                        colours and sizes, buttons, animation times: the
                        values behind docs/design.md
  syncing/              the window's side of sync: threads, sign-in, toasts
  choices.rs            the list of calendars or task lists in every menu and
                        dropdown: groups, search, scrolling
  views/                the calendar: time_grid, month, agenda, menu
  panel/                the task panel: toolbar, lists, rail
  focus.rs              the focus timer in the window, tray and notifications
  subtasks.rs           a checklist's rows: fold, drag, type in place; the
                        panel, the editor and the card share them
  dialogs/              pop-ups: event_form beside task_form, create,
                        frame_form, pickers, bars, toast
  settings/             mod.rs holds the row helpers; most pages have a file
                        of their own, and collections.rs holds Active
                        calendars beside Task lists
  set_aside.rs          the notice that a file could not be read at the start
  activate.rs           brings the open window forward on Wayland with
                        another program's leave
  maps/                 map pictures, the map, place search and the picker
  notify/               shows a system notification and hears what was
                        pressed, a file for each system; knows nothing of
                        events
  reminding.rs          the reminders that are due, as notifications; the
                        core's reminders.rs says which and when
crates/
  katlendar-core/
    src/
      model/            data types, Data and its rules, planner, quick-add
      api.rs            Command, Query and their answers: the front door
      store.rs          the data opened without a window: lock, load, run,
                        save
      ipc.rs            the local socket between the window and the others
      agent.rs          the client the others use: the window first, then
                        the store
      http.rs           the read-only local HTTP API
      focus.rs          the focus timer: its rules, from saved moments
      reminders.rs      which reminder is due when
      edits.rs          what changed since the last sync (the shadow)
      carry.rs          puts what is no undo step (a sync, a setting) into
                        the undo steps kept, so undo leaves it alone
      sync/             one Provider per service
        engine.rs       SyncEngine: what is due, backoff, taking in reports
      ics.rs, tz.rs     iCalendar, time zones
      checklist.rs      the checklist in a Markdown text, as a tree
      notes.rs          notes as Markdown, for drawing them
      strings.rs        tr / trf / trn
      secrets.rs        the keyring
      platform.rs       folders, opening links
      autostart.rs      the entry that starts Katlendar at login
      icons.rs          glyph names stored in data (list icons)
      worker.rs         named background threads
  katlendar-cli/        arguments in, a Command or Query out
  katlendar-mcp/        one MCP tool per thing an agent can do
```

The app reaches the core through `use katlendar_core::...`. `src/main.rs`
re-exports most of the core's modules, so app code can write
`crate::model::Task`.

## Rules for where code goes

1. **Does it need egui?** No: it goes in `katlendar-core`. Yes: in `src/`.
   The core must build without egui; `cargo tree -p katlendar-core` shows
   no `egui`. The map lookups, the update check and the sending of feedback
   stay in `src/` all the same, because only the window uses them.
2. **Does it change data?** It is a method on `Data`, or a `Command` when
   the window is not the only one that may do it, and it returns what
   happened. It does not show a toast, take an undo step or save; the app
   does that around the call. A handler in the window is "call the core,
   then show what came of it".

   A field typed into or switched on a settings page (a name, a colour, a
   preference) writes `Data` directly. It is one value with no rule behind
   it, so a `Command` for each would add variants without moving any logic.
3. **Does it need the time?** It takes `now` as an argument. The window, the
   command line and the MCP server read the clock and pass it in. That
   makes the planner and the rules testable at any date. The core looks at
   the clock itself only where no rule depends on it: timeouts, the time
   stamp on what it sends to a server, and "today" when an HTTP request
   names no date.
4. **Does it talk to a calendar or task service?** A `Provider` method in
   the core's `sync/`. What to sync when, backoff, and taking a report into
   `Data` (a pulled delta, pushed results, the outbox) is `SyncEngine` in
   `sync/engine.rs`: it hands out `Job`s and turns each `Report` into a
   `Taken` that says what happened. The window's side (running jobs on
   threads, the toast, the sign-in forms and the account flows that open a
   browser) stays in `src/syncing`.
5. **Is it a new action people can take?** Add a `Command` variant, handle
   it in `Data::run`, test it in the core, and call it from the window. If
   it has an events half and a tasks half, add both, built alike: the
   same placement, row order, wording and helper.
6. **A UI file past ~1,500 lines** is due to be split into a folder by what
   a person would look for (the week grid, the month grid, the agenda),
   keeping each file's helpers private to it. Don't split by line count
   alone: many small files that share a dozen helpers are harder to follow
   than one long one.
7. **Comments say why**, not what. A name that needs a comment to say
   what it is gets a better name.

Two layers are left out on purpose. Storage is not behind a trait: there is
one store, two JSON files, and an interface with one implementation is only
indirection. And the window reads `Data` directly to draw, without a
`Query`: egui draws from the state on every frame, and wrapping every read
would only slow it down.

## Two processes and the data files

The decision: **one writer at a time, and the window is the writer while it
is open.** It holds the undo history and unsaved state, which a write behind
its back would lose.

- **The lock.** The window takes `katlendar.lock` (an OS file lock) at start
  and holds it until it quits. Opening Katlendar a second time asks the
  running copy to save and quit, and the new one takes over. If something is
  being edited there, that window comes forward instead.
- **The socket.** The window listens on a local socket of the user's own (a
  named pipe on Windows). A request is one line of JSON holding a `Command`
  or a `Query`, and the answer is the `Outcome`, `Refusal` or `Answer`. A
  command that comes this way takes the same undo and save path as a click.
  It is answered while the window is hidden too.
- **Two requests are for the window itself:** `Handover`, sent by a second
  copy as it opens, and `Show`, which brings the window forward with the
  editor of one event or task open (`katlendar-cli show`). They are no
  `Command` or `Query`, as they neither change nor read the data, and nothing
  stands in for them without a window. Each carries the caller's leave to
  bring a window forward on Wayland (an activation token). A window that
  opens takes it through winit; one that is open, through `src/activate.rs`.
- **The client.** The command line and the MCP server go through
  `agent::Client`. It asks the window first. Only when there is no window to
  reach does it open the data itself, through `store::Store`: take the same
  lock, load, run, note edits for sync, save, let go. It does that for each
  request, so an MCP server that runs all day holds the lock only for
  moments.
- **No answer is not the same as no window.** When the window was reached
  but did not answer in time, the client reports an error and writes
  nothing, because the window may still carry the request out.
- **Saves replace a file whole.** They write a temporary file and rename it
  over the old one, so a reader sees the old file or the new one, never
  half.
- **What can't be read is never written over.** `Data::open` says why a file
  can't be read (`Why`). The window (`Data::start`) copies a damaged one, or
  one with something this version doesn't know, to `<name>.unreadable`. One
  that can't be opened just now may be whole: it is neither copied nor moved.
  With no copy, nothing is written in its place, and the notice says so. The
  password file is treated alike (`secrets.rs`); its copy is for the owner's
  eyes only.
- **Then the window starts with one empty calendar,** not with the sample,
  which would look like the person's own. No last good copy is kept: it
  would bring back old changes that were sent since. The ids go on from
  the clock, so no account gets the keyring entry of one in the old file.
- **Settings are read one by one,** and lists and maps entry by entry, so a
  choice only a newer version knows costs that one entry.
- **`Store` sets nothing aside.** It refuses data it can't read. Settings it
  can't read stay as they are for the window, which can tell the person.

An undo step is a copy of the whole `Data` from before it. What is no step
(what a sync brought, a setting, a new account) goes into those copies too
(`carry.rs`), so undo takes back its own step only. Otherwise undo would drop
an event a sync had brought, and the shadow would have it deleted on the
server.

- Where the person and the server changed the same field since, the server's
  stands. Undo takes back the person's other fields and sends those. Start
  and end count as one field.
- What a sync removed is gone from the steps as well.
- What was deleted here and is undone before the deletion was sent stays the
  server's own (`Shadow::take_back`), and nothing is sent. Once it is sent,
  or on its way, it goes to the server as a new one.
- What a sync brought in waits until a drag is over.

A change is a step when `App::snapshot` came before it.

While the window is closed to the tray, Windows and macOS keep it hidden
and still run `App::logic`. On Linux there is no window at all: `main`
waits on the tray's channel, and a request, the clock for the next reminder
or a pressed notification wakes that wait (`notify::Waker`).

Rejected: locking per save with both processes writing (the window would
need to notice and reload, and its undo history would break); a database
(SQLite would solve locking but means a migration and a new dependency for
a one-person data set that fits in memory).

### The local HTTP API

`http.rs` serves read-only `GET` requests on `127.0.0.1` for scripts and
desktop widgets that cannot speak MCP. It turns each request into a `Query`
and answers through the same `agent::Client`, so it never changes the data.
The top of the file lists the addresses.

- The window runs it while Settings › MCP has it on (`prefs.local_api`),
  and only when it owns the socket: a picture or a second copy does not
  serve. `katlendar-cli serve` runs the same server without a window.
- Every route but `/v1/health` needs `Authorization: Bearer <token>`. The
  token is a random file beside the data (`api-token`, `0600` on Linux and
  macOS), made on first use and compared in constant time.
- A browser page cannot use it: a request carrying `Origin` is refused, and
  so is a `Host` other than `127.0.0.1`, `localhost` or `[::1]`, which stops
  DNS rebinding.
- `/v1/focus?rev=N&wait=SECONDS` holds its answer until the focus timer has
  changed. Each such request waits on a thread of its own, 16 at most, and
  looks at the data file's time stamp, so it asks the window only when
  something was saved.
- It has no write routes. Writes go through MCP or the command line, where
  each becomes a `Command` with its refusals and undo step.

## The focus timer

`Data::focus` holds moments in UTC (when this part began, how long it lasts,
when it was paused), never a count that ticks. `focus_settle(now)` brings it
to `now` through every work and break in between and says what changed, so
sleep, a restart or a clock change need no code of their own.
`focus_next(now)` says when to look again.

- Only the window starts it by the plan, in `App::focus_tick`, from `logic`
  and from the wait on the tray. The command line, MCP and HTTP settle what
  is there and read it.
- It is kept beside the data but is not part of what syncs, and an undo step
  leaves it alone. The one exception is undoing the tick that ended it: the
  timer goes on in its round (`Data::focus_go_on`).
- It follows its block. A new end is read from the block; a new start makes
  `focus_follow` begin the timer again there, so its rounds and the time
  worked are what the plan now says. Pauses and skipped breaks still count.
- Its notifications are shown through `notify`, under one key, so the next
  takes the place of the last. A reminder set for the very start of a block
  is left out where the timer speaks for it.

## Speed

Measure before claiming. `cargo build --timings` writes
`target/cargo-timings/cargo-timing.html`. When the window feels slow, the
places to look first are the grid's layout (`views/time_grid.rs`), the
planner (`model/plan.rs`) and taking in a sync (`Data::apply`).
