# Restructuring Katlendar, November 2026

A dated note: its file paths, line counts and timings are from the time it describes. How the code
is laid out now is in [architecture.md](../architecture.md), where this text used to be. It was
written on 2026-11-30 and moved here on 2026-12-24, with the outcome of the stages added.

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

## Migration stages

Each stage was one PR (stage 4 took two), kept behaviour and visible text unchanged, and had to pass
`cargo test` (including the sibling layout test) and a before/after screenshot comparison.

| Stage | Pull request | Merged |
|---|---|---|
| 1 and 2: this plan, the workspace and the core crate | [#43](https://github.com/kud3n013/katlendar/pull/43) | 2026-11-29 |
| 3: the command/query API | [#44](https://github.com/kud3n013/katlendar/pull/44) | 2026-11-29 |
| 4: the editors, then the settings, through the API | [#47](https://github.com/kud3n013/katlendar/pull/47), [#48](https://github.com/kud3n013/katlendar/pull/48) | 2026-11-29 |
| 5: sync orchestration in the core | [#49](https://github.com/kud3n013/katlendar/pull/49) | 2026-11-30 |
| 6: the big UI files split into folders | [#50](https://github.com/kud3n013/katlendar/pull/50) | 2026-11-30 |
| 7: the command line, the MCP server and the local socket | [#70](https://github.com/kud3n013/katlendar/pull/70) | 2026-12-15 |

The local HTTP API came after the plan, in [#75](https://github.com/kud3n013/katlendar/pull/75),
merged on 2026-12-22.

The stages as they were planned and noted down at the time:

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

Not built: a `sync` command for the command line, and the general `SetPref` command. Both were ideas
for stage 7.

## Build times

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
