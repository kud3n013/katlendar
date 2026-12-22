# Architecture

How Katlendar's code is laid out, why, and where new code goes. It is
written for a person maintaining the app by hand. It describes the shape of
the code, not every file, so it should rarely need to change. Read it again
when a stage of the migration below lands, or twice a year.

## The problem in one paragraph

Katlendar keeps one person's events, tasks, task lists, calendars, frames
and settings in two JSON files. It shows them in an egui window, plans tasks
into free time, and syncs with Google, Microsoft 365, CalDAV, Proton and
Todoist on background threads. The workspace also provides a `katlendar-cli`
command line and a `katlendar-mcp` stdio server. Both use the same egui-free
core and local data, without depending on egui.

## Where the code stood (0.1.0-beta.3)

One crate of about 27,600 lines. The module graph was already better than
its size suggests:

| Module | Lines | Owns | egui? |
|---|---|---|---|
| `model/` | 4,100 | the data types, `Data` and its rules, the planner, quick-add parsing, repeats, places | no |
| `ics.rs` | 1,500 | reading and writing iCalendar | no |
| `sync/` | 4,400 | one `Provider` per service (CalDAV, Graph, Proton, Todoist, OAuth) | no |
| `strings`, `tz`, `platform`, `secrets`, `icons`, `worker` | 900 | translation, time zones, folders, keyring, glyph names, threads | no |
| `app.rs` | 1,200 | the `App` struct: window state **and** the actions on data | yes |
| `syncing/` | 1,400 | the window's side of sync: starting threads, taking results, noting edits | yes |
| `views.rs`, `panel.rs`, `dialogs.rs`, `settings.rs`, … | 10,000 | drawing | yes |
| `maps/` | 2,200 | place lookups (no egui) and the map widget (egui) | mixed |

What was wrong:

- Everything was one crate, so the egui-free part could not be built or
  used without egui, and touching one view recompiled the model too.
- The actions on data lived on `App` and took an `egui::Context`, because
  they also showed a toast: `toggle_task`, `delete_event`, `schedule_task`,
  `reschedule_session`, `follow_up`, `split_session`, `plan`. A CLI could
  not call them.
- Noting edits for sync (`note_edits`: comparing data to a shadow copy to
  find what to send) lived on `App`, so a change made outside the window
  would never reach the server.
- `Data::save` wrote the file in place. A second process reading at that
  moment could see half a file.
- `views.rs`, `dialogs.rs` and `settings.rs` are 1,800 to 2,700 lines each.

## Ideas weighed

**Functional core, imperative shell** (Gary Bernhardt, *Boundaries*, 2012).
Logic is plain functions on values; a thin shell does the I/O and drawing.
*Taken, at the crate level.* `model` is already mostly this: the planner,
quick-add and repeats take data and a time and return data. The rule we
keep: the core never reads the clock, the screen or the network on its own
behalf; `now` is passed in. That is what makes the core testable and
callable from a CLI.

**Hexagonal architecture / ports and adapters** (Alistair Cockburn, 2005).
The application should be "driven equally" by users, programs, tests and
scripts, through ports, with adapters for each device. *Taken in spirit,
not in ceremony.* Our ports are few and real: the `sync::Provider` trait
(one adapter per service) and the command/query API (one front door for
the window, the CLI and the MCP server). We do **not** put storage behind
a trait or add repository/use-case layers: there is one store, two JSON
files, and an interface with one implementation is only indirection.

**A Cargo workspace with a core crate** (matklad, *Large Rust Workspaces*
and *Fast Rust Builds*, 2021). Crates are the unit of compilation and of
enforced boundaries: the compiler, not a code review, stops the core from
calling egui. *Taken.* We keep the app at the repository root, as
ripgrep does with `rg`, instead of matklad's all-in-`crates/` layout,
because the release workflow, `cargo deb` and `cargo run` all expect the
binary there. We split into two crates, not twenty: Zed's ~200 crates pay
off for a team; for one person each extra crate is another manifest and
another place to look. Split again only when a measurement says so.

**A command/query layer.** One enum of everything that changes data, one of
everything that reads it. *Taken.* It is the one place that lists what the
app can do. The CLI's subcommands and the MCP server's tools become a thin
mapping onto it, and because the enums are `serde`, a second process can
send them as JSON. Kept small: the window still reads `Data` directly for
drawing (an immediate-mode UI reads its state every frame, and wrapping
every read would only slow it down). Commands are for changes and for the
reads a CLI needs.

**Deep modules** (John Ousterhout, *A Philosophy of Software Design*).
A module should hide a lot behind a small interface. *Taken as the test
for every split.* `Data::run(Command, now)` is deep: a one-line call hides
repeats, due-date rules and sync bookkeeping. Splitting `views.rs` into
fifteen 100-line files with a dozen `pub(crate)` helpers each would be
shallow, and worse. Big UI files are split by what a person looks for
(the week grid, the month grid, the agenda), not by line count.

**egui and immediate-mode state.** egui keeps no app state of its own
beyond small widget memory (scroll, open windows); the app owns
everything. The egui README's advice for slow work is to keep the UI thread
free and hand results back over channels. That is what `worker` and
`syncing` do already. *Kept.* The split we add: `App` holds window state
(what is selected, open, dragged, the toast) and a `Data`; the rules about
data live on `Data`. A handler in the UI is "call the core, then show what
came of it".

**How others lay out crates.** helix splits `helix-core` ("functional"
editing primitives), `helix-view` (editor state, "imperative shell") and
`helix-term` (the terminal front end, which owns `main`). That maps well:
our `katlendar-core` is helix-core plus the state-changing parts of
helix-view; the egui app is helix-term. ripgrep keeps the binary at the
root and libraries under `crates/`. Zed pairs logic crates with `_ui`
crates (`git` / `git_ui`). We take helix's split and ripgrep's layout.

## The layout

```
Cargo.toml              the workspace, and the `katlendar` app package
src/                    the egui app (the shell): window state and drawing
  app.rs                the App struct
  syncing/              the window's side of sync: threads, toasts
  views/                the calendar: time_grid, month, agenda, menu
  panel/                the task panel: toolbar, lists, rail
  dialogs/              pop-ups: event_form beside task_form, create,
                        frame_form, pickers, bars, toast
  settings/             mod.rs holds the row helpers; one file per page,
                        collections.rs holds Active calendars beside Task lists
crates/
  katlendar-core/       everything that is not drawing; no egui
    src/
      model/            data types, Data and its rules, planner, quick-add
      api.rs            Command, Query and their answers: the front door
      store.rs          a second process's way in: lock, load, run, save
      edits.rs          what changed since the last sync (the shadow)
      sync/             one Provider per service
        engine.rs       SyncEngine: what is due, backoff, taking in reports
      ics.rs, tz.rs     iCalendar, time zones
      strings.rs        tr / trf / trn
      secrets.rs        the keyring
      platform.rs       folders, opening links
      icons.rs          glyph names stored in data (list icons)
      worker.rs         named background threads
```

The workspace also contains `crates/katlendar-cli` for the `katlendar-cli` command
line and `crates/katlendar-mcp` for the `katlendar-mcp` stdio MCP server.
They share `katlendar-core`; the MCP setup workflow and client config paths
are documented in [docs/mcp.md](mcp.md). Every release package ships both
binaries beside `katlendar`, because Settings › MCP points agents at the
`katlendar-mcp` next to the running app.

The app reaches the core through `use katlendar_core::...`; `src/main.rs`
re-exports the core's modules, so `crate::model::Task` still works in app
code and moves did not touch every file.

## Rules for where code goes

1. **Does it need egui?** No: it goes in `katlendar-core`. Yes: in `src/`.
   The core must build without egui; `cargo tree -p katlendar-core` shows
   no `egui`.
2. **Does it change data?** It is a method on `Data` (or a `Command` when
   a CLI should be able to do it too), and it returns what happened. It
   does not show a toast, take an undo step or save; the app does that
   around the call.
3. **Does it need the time?** It takes `now` as an argument. Only the app
   (`App::now`) and the CLI read the clock.
4. **Does it talk to a server?** A `Provider` method in `core/sync`. What
   to sync when, backoff, and taking a report into `Data` (a pulled delta,
   pushed results, the outbox) is `SyncEngine` in `core/sync/engine.rs`: it
   hands out `Job`s and turns each `Report` into a `Taken` that says what
   happened. The window's side (running jobs on threads, the toast, the
   sign-in forms and the account flows that open a browser) stays in
   `src/syncing`.
5. **Is it a new action people can take?** Add a `Command` variant, handle
   it in `Data::run`, test it in the core, and call it from the UI. If
   it has an events half and a tasks half, add both, built alike: the
   same placement, row order, wording and helper.
6. **A UI file past ~1,500 lines** gets split into a folder by what a
   person would look for, keeping each file's helpers private to it.
7. **Comments say why**, not what. A name that needs a comment to say
   what it is gets a better name.

## Two processes and the data files

The decision: **one writer at a time, and the window is the writer while it
is open.**

- The window takes `katlendar.lock` (an OS file lock) at start and holds it
  until it quits. This was already so; it stops two windows overwriting each
  other.
- A CLI or MCP server opens the data through `core::store::Store`, which
  takes the same lock. If it gets it, it loads, runs commands, notes edits
  for sync and saves, then lets go. A one-shot CLI command holds it for
  milliseconds; an MCP server takes it per request, not for its lifetime.
- If the window holds the lock, the second process does not write the
  files. Reads are safe: saves now write a temporary file and rename it
  over the old one, so a reader sees the old file or the new one, never
  half. Writes are sent to the window (a later stage: a local socket
  carrying `Command` as JSON, answered with the `Outcome`), because the
  window holds the undo history and unsaved state that a write behind its
  back would lose.

Rejected: locking per save with both processes writing (the window would
need to notice and reload, and its undo history would break); a database
(SQLite would solve locking but means a migration and a new dependency for
a one-person data set that fits in memory).

### The local HTTP API

`core::http` serves read-only `GET` requests on `127.0.0.1` for scripts and
desktop widgets that cannot speak MCP. It turns each request into a `Query`
and answers through `agent::Client`, the same GUI-first client the CLI and
MCP server use, so it never writes the files and never holds the lock.

- The window runs it while Settings › MCP has it on (`prefs.local_api`),
  and only when it owns the IPC endpoint: a picture or a second copy does
  not serve. `katlendar-cli serve` runs the same server without a window.
- Every route but `/v1/health` needs `Authorization: Bearer <token>`. The
  token is a random file beside the data (`api-token`, `0600` on Unix),
  made on first use and compared in constant time.
- A browser page cannot use it: a request carrying `Origin` is refused, and
  so is a `Host` other than `127.0.0.1`, `localhost` or `[::1]`, which stops
  DNS rebinding.
- It has no write routes. Writes go through MCP or the CLI, where each
  becomes a `Command` with its refusals and undo step.

## Migration plan

Each stage is one PR, keeps behaviour and visible text unchanged, and
passes `cargo test` (including the sibling layout test) and a before/after
screenshot comparison. Stages 1 and 2 landed in #43, stage 3 in #44,
stage 4 in #47 (editors) and #48 (settings), stage 5 in #49, stage 6 in
#50.

1. **This document.**
2. **Workspace and core crate.** Move the egui-free modules (`model`,
   `ics`, `sync`, `strings`, `tz`, `platform`, `secrets`, `icons`,
   `worker`) into `crates/katlendar-core`; re-export them from the app.
   Measure clean and incremental build times before and after.
3. **The command/query API.** Add `api.rs` (`Command`, `Query`, `Outcome`,
   `Answer`) and move the data rules out of `App` into `Data::run`, the
   reads into `Data::ask` (`Data::apply` already names applying a sync
   delta): task done/undone with repeats, delete task/event/series,
   schedule a task, reschedule, follow-up, split, plan. Move `note_edits` into the core as
   `edits.rs`. Add `store.rs` and atomic saves. Add a core test that runs
   commands with no egui in the build.
4. **Editors through the API.** The event, task and frame editors and the
   new block window save through `Command::SaveEvent` / `SaveTask` /
   `SaveFrame` / `AddEvent` / `AddTaskBlock` instead of writing `Data`
   fields directly. Settings adds and removes calendars and lists, sets
   the default calendar and list, and renames or removes tags through
   `AddCalendar` / `RemoveCalendar` / `AddList` / `RemoveList` /
   `SetDefaultCalendar` / `SetDefaultList` / `RenameTags` / `RemoveTags`.
   A field typed into or toggled on a settings page (a name, a colour, a
   show box, a preference) still writes `Data` directly; the page saves
   when its prefs, calendars, frames or lists changed. Those edits are
   one value each and need no rule, so a `Command` per keystroke would
   add a variant without moving any logic. A command line sets them with
   a general `SetPref` when it needs to (stage 7).
5. **Sync orchestration in the core.** The work in `syncing/run.rs`
   and `take.rs` that is not about the window (applying a pulled delta,
   backoff, the outbox) becomes a core `SyncEngine`. A `Job` reports
   through whatever function it is given: the window sends each `Report`
   over its channel; `SyncEngine::sync_now` runs the jobs in place, so
   the CLI can run `katlendar sync`. `crates/katlendar-core/tests/sync.rs`
   syncs a feed served from the test, with no window.
6. **Split the big UI files** (`dialogs.rs`, `settings.rs`, `views.rs`,
   `panel.rs`) into folders by feature, keeping sibling pairs side by side
   (`dialogs/event_form.rs` next to `dialogs/task_form.rs`,
   `settings/collections.rs` holding both collection pages). Each `mod.rs`
   keeps what its files share; a method called from another file is
   `pub(super)`. No file in `src/` is over 1,200 lines now.
7. **Later: the CLI and MCP server**, and the local socket for talking to
   an open window.

## Speed

Measure before claiming. Build time: `cargo build --timings` writes
`target/cargo-timings/cargo-timing.html`.

Stage 2, measured on one 16-thread Linux machine (debug profile, median of
three):

| | one crate | core + app |
|---|---|---|
| clean build | 1m53s | 1m49s |
| the `katlendar` unit in a clean build | 20.6s | 12.3s (core: 17.9s, beside eframe) |
| after changing a view (`src/views.rs`) | 1.75s | 1.37s |
| after changing the planner (`model/plan.rs`) | 1.80s | 2.08s |

Drawing code, the part changed most often, builds faster; a change in the
core rebuilds both crates and costs a little more. Clean builds are
dominated by dependencies (egui, the font and image stack, zbus, pgp)
either way. Runtime hot paths are the grid
layout (`views/time_grid.rs`), the planner (`model/plan.rs`) and applying a sync
delta (`Data::apply`). Each now sits behind a boundary where it can be
benchmarked alone; the core can take `criterion` benches without pulling in
egui.
