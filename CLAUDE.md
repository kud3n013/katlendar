# Katlendar

A desktop calendar and task planner in Rust and egui.

## Layout

A Cargo workspace of two packages; `docs/architecture.md` explains why and says where new code goes.

- `crates/katlendar-core`: everything that is not drawing, with no egui: `model/` (the data and its rules, the planner, quick-add, repeats), `sync/` (one `Provider` per service, and `SyncEngine`: what is due, backoff, taking in what a server sent), `ics`, `tz`, `strings` (`tr`, `trf`, `trn`), `secrets`, `platform`, `icons`, `worker`, and the front door: `api` (`Data::run` carries out a `Command`, `Data::ask` answers a `Query`), `edits` (the `Shadow` that notes changes for sync) and `store` (a second process's way in, refused while the window holds `katlendar.lock`). A command line or MCP server will use it the way the window does. `cargo tree -p katlendar-core` must show no egui.
- The root package `katlendar` (`src/`): the egui app, the window's state and its drawing, in folders by feature (`views/`, `panel/`, `dialogs/`, `settings/`, one file per page or editor). `src/main.rs` re-exports the core's modules, so app code writes `crate::model::Task` as before.

Code that changes data takes `now` as an argument and returns what happened; the app shows the toast, takes the undo step and saves around the call. A new action people can take is a `Command` variant handled in `Data::run`, with its `Outcome` and `Refusal` messages in `api.rs`, so the window and a command line do it the same way; `crates/katlendar-core/tests/api.rs` drives it with no window.

## Siblings

Most features come in pairs that do one job for events and for tasks. Before changing either half of a pair, open its **sibling** and match it: placement, row order, spacing, label and tooltip wording, and the helper it is built with. A change is finished when a picture of each sibling shows the same layout (see Checks).

Known pairs:

- Settings › Active calendars (`page_active`) ↔ Settings › Task lists (`page_lists`), both in `src/settings/collections.rs` and topped by `collection_top`
- Default calendar ↔ Default task list
- Event editor (`src/dialogs/event_form.rs`) ↔ task editor (`src/dialogs/task_form.rs`)
- The Event tab ↔ the Task tab of the new block window (`dlg_create`, `src/dialogs/create.rs`)
- An event's card of details ↔ a task's, opened by one click on a block or a task (`dlg_peek`, `src/dialogs/peek.rs`); both are one `Card`, and `dialogs::tests::the_event_and_task_cards_line_up` checks them

A new feature that has an events half and a tasks half gets both, built alike, and a line here.

## Settings pages

Build settings rows from the helpers in `src/settings/mod.rs`: `heading`, `row` (a named setting with its tooltip), `combo`, `add_row` (a name field with a "+ Add …" button), `collection_top` (title, description, default picker, add row), `row_lead` (the show box and colour button in front of a calendar's or list's name) and `color_button` (that colour button alone, as a tag's on the Tags page). When two pages need the same widget, it becomes a helper there.

## Text

A text a person reads goes through `tr`, or `trf` when values are filled in. A text that counts something goes through `trn`, so 1 reads as one ("1 open task", not "1 open tasks").

## Notes

Notes are Markdown. `notes` in the core reads them (`blocks`, `inline`) and owns the checklist: a `- [ ]` line is a subtask, ticked through `Command::TickSubtask` and moved through `Command::MoveSubtask`. Tasks keep the order they are dragged into (`Command::MoveTask`): the order of `Data::tasks` is the panel's "My order". A double click on a task's name or a subtask's words in the panel renames it in place (`Command::RenameTask`, `Command::RenameSubtask`). `src/markdown.rs` draws them; editors take their notes field from `editor_notes`, which shows them drawn until clicked, so the event and task editors stay alike.

## Guide

The guide at katlendar.date/guide/ explains every feature; its pages live in the site repo's `guide/`. A feature that works in an unusual way gets an (i) beside its name, built with `guide::info` (or `info_sized` on a smaller line). Hovering it shows a short note and clicking it opens the guide at the heading that explains it. Settings rows get theirs from `row` without extra work. A new (i) or settings row needs its heading on the guide page, and the heading goes into `REQUIRED` in the site's `scripts/build-guide.mjs`.

## Checks

`cargo test` passes; at the root it tests both packages. `settings::tests::calendars_and_task_lists_pages_line_up` draws sibling pages headless and fails when their rows are out of order or at different heights; each new sibling page goes into it.

To look at the UI, take a picture and read the PNG:

```bash
KATLENDAR_SHOW_SETTINGS=lists cargo run -q -- --screenshot /tmp/lists.png
```

A picture uses sample data and saves nothing, so it runs beside the user's open copy. `src/testaid.rs` lists every `KATLENDAR_*` aid (open editors, menus, pages, window size, theme).

## Web addresses

The app links only to addresses on `katlendar.date`, served by the site repo (`kud3n013/katlendar-site`). Shipped copies keep them forever, so they never change or go away; the site sends each on to wherever its page lives:

- `https://katlendar.date/releases.json`: the release list the update check reads (GitHub's API is its fallback), `update::FEED`
- `https://katlendar.date/download`: the downloads page, `update::RELEASES_PAGE`
- `https://katlendar.date/help/google`, `https://katlendar.date/help/microsoft`: the sign-in setup guides of older copies; the site sends them to the guide
- `https://katlendar.date/guide/`: the guide, opened by Guide in the help (?) button's menu beside the settings cog (`guide::HOME`)
- `https://katlendar.date/guide/<page>/#<heading>`: a guide page at a heading, opened by each (i) (`guide::url`; the pages are in `guide::page`). A settings row's (i) opens the heading named like the row in English, so a page named there is never renamed and its headings keep their words. The site's build fails when one goes missing.
- `https://katlendar.date/api/feedback`: where Send feedback in the help menu posts its report (`feedback::ENDPOINT`); the site's Worker mails it to the developer
- `https://katlendar.date/issues/new`: the feedback window's Open GitHub issue, when a report could not be sent; the site sends it on to GitHub's new-issue form with its `title` and `body` (`feedback::GITHUB_ISSUES`)

This repo's `site/` only sends visitors of the old GitHub Pages address on to katlendar.date; the website and the sign-in guide are edited in the site repo.

A new link in the app gets a new address here and in the site repo's README. A change people see in the app also needs its page in the site repo updated.
