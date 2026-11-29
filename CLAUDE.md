# Katlendar

A desktop calendar and task planner in Rust and egui.

## Siblings

Most features come in pairs that do one job for events and for tasks. Before changing either half of a pair, open its **sibling** and match it: placement, row order, spacing, label and tooltip wording, and the helper it is built with. A change is finished when a picture of each sibling shows the same layout (see Checks).

Known pairs:

- Settings › Active calendars (`page_active`) ↔ Settings › Task lists (`page_lists`), both topped by `collection_top`
- Default calendar ↔ Default task list
- Event editor (`event_form`) ↔ task editor (`task_form`), both in `src/dialogs.rs`
- The Event tab ↔ the Task tab of the new block window (`dlg_create`)

A new feature that has an events half and a tasks half gets both, built alike, and a line here.

## Settings pages

Build settings rows from the helpers in `src/settings.rs`: `heading`, `row` (a named setting with its tooltip), `combo`, `add_row` (a name field with a "+ Add …" button), `collection_top` (title, description, default picker, add row), `row_lead` (the show box and colour button in front of a calendar's or list's name) and `color_button` (that colour button alone, as a tag's on the Tags page). When two pages need the same widget, it becomes a helper there.

## Text

A text a person reads goes through `tr`, or `trf` when values are filled in. A text that counts something goes through `trn`, so 1 reads as one ("1 open task", not "1 open tasks").

## Checks

`cargo test` passes. `settings::tests::calendars_and_task_lists_pages_line_up` draws sibling pages headless and fails when their rows are out of order or at different heights; each new sibling page goes into it.

To look at the UI, take a picture and read the PNG:

```bash
KATLENDAR_SHOW_SETTINGS=lists cargo run -q -- --screenshot /tmp/lists.png
```

A picture uses sample data and saves nothing, so it runs beside the user's open copy. `src/testaid.rs` lists every `KATLENDAR_*` aid (open editors, menus, pages, window size, theme).

## Web addresses

The app links only to addresses on `katlendar.date`, served by the site repo (`kud3n013/katlendar-site`). Shipped copies keep them forever, so they never change or go away; the site sends each on to wherever its page lives:

- `https://katlendar.date/releases.json`: the release list the update check reads (GitHub's API is its fallback), `update::FEED`
- `https://katlendar.date/download`: the downloads page, `update::RELEASES_PAGE`
- `https://katlendar.date/help/google`, `https://katlendar.date/help/microsoft`: the sign-in setup guides, in `src/settings.rs`

This repo's `site/` only sends visitors of the old GitHub Pages address on to katlendar.date; the website and the sign-in guide are edited in the site repo.

A new link in the app gets a new address here and in the site repo's README. A change people see in the app also needs its page in the site repo updated.
