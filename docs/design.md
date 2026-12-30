# Design

How katlendar looks and reads. The sources and the reasoning are in `docs/research/design-system.md`.
The values live in `src/theme.rs`, and app code names a role there, never a number.

## Principles

1. **Calm.** Content comes first and chrome second. Tinted blocks, thin lines, and one accent.
2. **One way per job.** A settings row, a button, a menu item and a block are each built by one
   helper and look the same everywhere.
3. **Siblings match.** An events half and its tasks half share layout, order, wording and helper.
4. **Style shows importance.** The preferred action is coloured, and size and weight stay the
   same. A view has at most one primary button.
5. **Readable in both themes.** Text has 4.5:1 contrast, and a control's edge and state have 3:1.
   Light and dark each get their own values, and neither is the other inverted.

## Tokens

`theme.rs` names each value by its role. The ramps below say what values exist. The roles
(`space::ITEM`) say what a value is for. App code uses the roles; a number stays only where it is geometry, such as an indent that lines text up with a checkbox.

### Spacing

The ramp is 2, 4, 6, 8, 12, 16, 24 and 32, with nothing in between.

| Role | px | Use |
|---|---|---|
| `HAIR` | 2 | between an icon and its badge; a chip's inner gap |
| `TIGHT` | 4 | between the parts of one control (icon and label, value and unit) |
| `SNUG` | 6 | between the lines of one item, such as a task and its chips |
| `ITEM` | 8 | between neighbouring controls in a row; egui's item spacing |
| `INSET` | 12 | inside a card, popup or menu; a row's side padding |
| `GROUP` | 16 | between groups on a page or in a dialog |
| `SECTION` | 24 | above a settings heading |
| `PAGE` | 32 | a settings page's side margin |

### Type

There are six sizes in one family. Weight and colour show hierarchy, and size changes only when
the role does.

| Role | px | Use |
|---|---|---|
| `CAPTION` | 11 | week number, hour labels, chip text, counters |
| `SMALL` | 12 | block times, hints under a field, toasts' second line |
| `LABEL` | 13 | field labels, descriptions, menu shortcuts |
| `BODY` | 14 | block titles, list rows, editor fields |
| `UI` | 15 | settings rows, menu items, buttons, the task panel's rows |
| `TITLE` | 17 | page and window titles, the calendar's date range (bold for page titles) |

Today's 10, 11.5, 16 and 18 go: 10 becomes 11, 11.5 becomes 12, 16 becomes 15 and 18 becomes 17.
Nothing is lighter than regular.

### Colour roles

| Role | Light | Dark | Use |
|---|---|---|---|
| `bg` | #ffffff | #222222 | calendar, dialogs, settings page |
| `side` | #ffffff | #1c1c1c | task panel |
| `rail` | #f7f7f7 | #1c1c1c | settings sidebar, rail |
| `raised` | #ffffff | #2a2a2a | menus, popups, windows |
| `fill` | #f0f0f2 | #34343a | secondary button, field, combo |
| `fill_hover` | #e6e6ea | #3e3e46 | the same, hovered |
| `border` | #e1e0e0 | #3a3a3a | dividers, card edges, the grid |
| `border_minor` | #ececec | #303030 | quarter-hour lines |
| `control_edge` | #8a8d92 | #75757b | checkbox, radio and field edges at rest (3:1) |
| `text` | #1f2328 | #f4f4f5 | primary text |
| `muted` | #6a6d71 | #9c9ba6 | secondary text and placeholders (4.5:1 on `bg`, `rail`, `raised` and `fill`) |
| `accent` | #625efc | #625efc | primary fill, selection, toggles on |
| `on_accent` | #ffffff | #ffffff | text on `accent` (4.6:1); on a pale main colour, `INK` (`theme::on`) |
| `accent_text` | #5652e8 | #a5a3ff | accent used as text or an icon, made from the person's main colour by `theme::accent_text` |
| `danger` | #d14343 | #eb6262 | destructive text and icons (4.5:1) |
| `today` | #f3f7fe | #2a2d35 | today's column |
| `weekend` | #f9f9f9 | #292929 | weekend columns |
| `now` | #ea4335 | #ea4335 | the now line, and nothing else |

The light muted text was #7f8285 (3.9:1) and danger text was #eb6262 (3.3:1). Both fail 4.5:1
and are darkened above. `SUCCESS` and `WARNING` stay as status dots and icons, never as text.

Measured (WCAG relative luminance), light / dark:

- `muted` on `bg` 5.2 / 5.8, on `rail` 4.9 / 6.2, on `raised` 5.2 / 5.2, on `fill` 4.6 / 4.5.
  It was #6e7175 / #9695a0, 4.3 / 4.45 on `fill`, short for a placeholder.
- On anything stronger, such as the count badge or a planned task's wash, `theme::readable` moves
  `muted` towards `text` until it has 4.5:1.
- An orange icon is `theme::warning`, which is darker in light so that it has 3:1.
- `control_edge` on `bg` 3.3 / 3.5, on `rail` 3.1 / 3.7, on `raised` 3.3 / 3.1. It was
  #8e9196 / #6e6e74, 2.95 on light `rail` and 2.8 on dark `raised`.

### Shape, stroke and shadow

| Token | Value | Use |
|---|---|---|
| `radius::CHIP` | 4 | chips, badges, the all-day task pill |
| `radius::CONTROL` | 6 | buttons, fields, combos, menu rows, colour cells |
| `radius::BLOCK` | 8 | event and task blocks, list cards |
| `radius::POPUP` | 12 | menus, popups, windows, the quick-add bar |
| `radius::FULL` | half the height | toggles, dots, the count badge |
| `stroke::HAIR` | 1 | borders, dividers, the grid |
| `stroke::FOCUS` | 2 | keyboard focus, the now line, a selected block |
| `shadow::MENU` | blur 8, y 2, 14% black (28% in dark) | menus, combos, tooltips |
| `shadow::WINDOW` | blur 28, y 8, 18% black (36% in dark) | dialogs, quick add |

A nested radius is the outer one minus the padding. A menu row inside a 12 px menu with 6 px of
padding gets 6. Corners stay squircles.

### Icons

The icons are Tabler's outline drawings in the regular weight, a 2 px line on a 24 px grid. Tabler
leaves more room around a drawing than text of the same size does, so `assets/tabler/build.py`
draws each 6% larger. The font holds only the icons that `icons.rs` names. The filled drawings and
the other weights are not used.

An icon is chosen by what it stands for here, and one meaning has one icon in every place. Its
code point is the app's own and is saved in people's data as a list's icon, so it is never given
to another meaning. A service's logo comes from `assets/brands/`, a little smaller than
an icon because it is filled.

Icons are read at 11 to 16 px, mostly on a screen at scale 1, where a line is about one pixel. An
icon that fills in or runs together there is replaced by a simpler one of Tabler's, or enlarged on
its own (`SCALES` in `assets/tabler/build.py`). Only where Tabler has neither is one drawn in that
script (`DRAWN`), on the same grid and with the same line: the calendars button, "Collapse all
lists", the scheduled mark, "Re-sync" and "Turn off the focus timer". Look at a new icon at scale 1.

### Motion

| Token | ms | Use |
|---|---|---|
| `motion::HOVER` | 100 | hover, press, switches flipping |
| `motion::FOLLOW` | 60 | a dragged block catching up with the pointer |
| `motion::NORMAL` | 175 | opening and folding, fading, blocks settling |
| `motion::LONG` | 275 | a window resizing, another view fading in |
| `motion::SLIDE` | 550 | one calendar page sliding to the next |

These live in `src/motion.rs`. All motion eases out and stops when Appearance › Animations is off.

## Components

### Buttons

Every button is 28 px tall, or 24 px in the task panel and rail, with 12 px of side padding and
the `CONTROL` radius.

- **Primary:** an `accent` fill with `on_accent` text. It is the action Return runs. Use one per
  window, and never for a destructive action. It goes rightmost in the button row.
- **Secondary:** a `fill` background with `text` text. Use it for Cancel and every other action.
- **Ghost:** no fill until hovered. Use it for toolbar icons, the task panel's header, "+ Add …"
  and inline links.
- **Danger** is a role, not a style. A secondary or ghost button with `danger` text and icon.
  Danger goes leftmost in a dialog's button row, apart from the others.

A dialog's buttons sit in one row at the bottom, in the order [Delete] … [Cancel] [Save]. An
action that changes the item at once and leaves the dialog open, such as "Skip event", is a ghost
button right after Delete, named with its object so it can't be read as a way out of the dialog.
A button that opens another window ends with "…". An icon-only button has a tooltip. A button that
opens a menu keeps its hover fill while the menu is open.

A question at a dialog's foot ("Discard unsaved changes?", "Delete which events?") has a line of
its own above its buttons, so it is never cut, and they keep the same order.

A question about a settings row sits in the row: [Remove …] [Cancel] at its end in place of its
menu or button. Signing out and unsubscribing say below the row what goes and how much of it
(`Leaving` in the core), and in `danger` what was not sent yet.

In the main window a message stands in the middle of the calendar, clear of the panel's tools.
A message (toast) shows in the window the person acted in, and in the main window when that one is
gone. What a sync says shows in the settings while those are in use.

There is one event, one task and one frame editor. Opening another over unsaved changes has the open one
ask "Discard unsaved changes?"; the new one opens after Discard or Save, and Keep editing drops it.
Everything that opens an editor goes through `App::open_editor`, which does the asking.

Anything clickable takes clicks across at least 24 × 24 px (WCAG 2.5.8). A small mark, such as a
colour dot or the "+" beside an agenda day, keeps its size but sits in a 24 px target, and a row of
them is laid out on a 24 px pitch or wider.

All of them are made in `src/controls.rs`: `button(ui, Btn::…, text)`, `compact(…)` for the 24 px
size, and `button_row` for a dialog's foot. A bare `ui.button` is left only inside menus and for
inline icon links.

### Fields and combos

They are 28 px tall, with a `fill` background and the `CONTROL` radius. A field has a 1 px
`control_edge` at rest, since `fill` alone is 1.1:1 against `bg`, too faint to find the field by;
when focused the edge becomes a 2 px `accent` ring. Combos are buttons and have no edge. A
placeholder is `muted` and shows the shape of the input ("Frame name, e.g. Deep work"); a date
field shows today's date in the form it takes. A time reads "09:00" (or "9:00 AM"), with no room
around the colon. Combos in one column share one width, set by the widest choice. A multi-line
field such as Notes gets the same fill and edge.

Wherever a calendar or a task list is chosen, `choices::Choices` draws the choices: `dropdown` in a
form, `toggles` and `picks` in a menu. See "Lists of calendars" under Menus.

### Toggles and checkboxes

A settings row whose value is yes/no uses `switch` (an `accent` track when on, a `control_edge`
edge when off), not a Yes/No combo. A yes/no inside a dialog or list is a checkbox with a
`control_edge` box and an `accent` fill when checked, always made with `controls::checkbox`; a test
keeps a bare `ui.checkbox` out. A field's edge comes from `controls::FocusRing`, so a bare
`TextEdit` gets it. Day pickers (Mo … Su) are toggle chips: `fill` when off,
`accent` when on.

A picked thing in a menu, dropdown or row of chips has an `accent` fill with `on_accent` text and
icon, whatever colour it has at rest. A list or calendar at rest shows its colour in its icon only,
with the name in `text`. `controls::pick`, `pick_value` and `pick_look` draw them all; a test keeps
`ui.selectable_label` out. `accent` is the person's main colour everywhere, today's mark included.

A task's tick box is a squircle, like every other box in the app. Open, it is a 16 px box with a
1.5 px `control_edge` edge (3.2:1 on `side` in light, 3.4:1 in dark) and no fill. Under the
pointer the edge turns `accent` and a faint `accent` tick shows what a click does. Done, it is
filled with `accent` (in a block, the block's colour) under the icon font's tick in `theme::on` of
that fill, laid down twice, one pixel apart, since the font's line is thin. The whole 24 px square
around it takes the click. `controls::task_check` is the box and `controls::paint_tick_box` draws
it, for `controls::checkbox` too, and the same box smaller for a subtask (13 px) and in a
task's block (12 px, in the block's colour).

A task carried in the panel (the drag that also reaches the calendar) moves the list around it,
all over `motion::NORMAL`, easing out:

- **Lift.** Its row fades to a placeholder (35 %) where it was. Once it is over a list's rows it
  folds out of the list, its height closing from the bottom. It does so over another list too: its
  own closes just as the other opens, so what is after both stays. A day's group (Overdue, Due
  today) keeps the placeholder, as the task stays in it.
- **Landing slot.** Where it would land, a gap as tall as its row opens and the rows under it
  slide down: a `BLOCK` squircle washed in `accent` at 10 % with a hairline `accent` edge at
  60 %. The slot follows the middle of the rows as they are drawn, so it does not flicker.
  The panel has one slot: over a heading it is at the top of the list, between two lists it stays
  where it was, and a list without tasks opens one too. A folded list only lights up.
- **Ghost.** The card under the pointer has a soft shadow (6 px down, 18 px blur), lifted off the
  page. Over a landing slot its edge turns `accent` and grows to 2 px (`motion::HOVER`).
- **Settle.** Let go, the task takes the slot's place with nothing sliding back, and its row
  glows `accent` (16 % wash, 70 % edge) fading out over 0.7 s.

Over the calendar's hours the card gets a ghost block under it, as long as the block will be. A task
that is planned already moves its block instead of getting a second one: the block is see-through
where it still is, like a skipped one, and glides to its new place when the task is let go. A block
that is over stays, and the task gets a new one. The rule is `Data::block_to_move`. A deadline's
flag pulled into the hours does the same, after a question.

With Animations off it all happens at once and nothing glows. `panel::section` does this. A task
with subtasks of its server under it takes them along.

A subtask carried in the panel, the editor or the card moves its list the same way: it folds out
with all that is under it, a slot opens where it would land, the card is under the pointer
(with how much under it is done), and it glows where it is let go. The slot starts at the level
the row would get; dragging sideways slides it to another level (`motion::HOVER`).
`subtasks::Rows` does this. For both, the slot is one row tall however much goes along, and what
is under the row unfolds again once it is let go. The looks of slot, card and glow are `paint_slot`, `paint_card` and
`settle_glow` in `controls`, for tasks and subtasks alike.

A subtask under another is a step further in, with a 1 px line down from the one it is under; the
step gets smaller when the levels would not fit. A chevron before the box folds what is under it,
and a `muted` count behind the words says how much of that is done. `subtasks::Rows` draws this in
all three places. A task that is a subtask on its server is a step further in the same way.

### The task panel

Every section of the panel is drawn alike, flat on `side` with no card: a 34 px header row (icon,
bold `UI` name, the count badge, then its actions on hover and the chevron), then its tasks, then
`SNUG` space. The header's icon stands over the tasks' tick boxes and its name lines up with their
titles; a task's chips line up with its title. A 1 px `border` line, with `TIGHT` space on each
side, parts the pinned groups (Overdue, Due today …), the lists and Completed. A list shows as a
`BLOCK` card (a faint wash of its colour and a thin edge) only while a task from another list is
held, as the place to drop it, and lights up while the task is over it. An open list without tasks
says "No open tasks". "Nothing here" is `SMALL` `muted`, aligned left, wherever it is said.

### Settings rows

Pages are built from the helpers in `src/settings/mod.rs` only.

- Each page opens with `page_top`: the title (`TITLE`, bold), then a one-line description (`LABEL`,
  `muted`). Every page has both, and no page repeats its title as a heading.
- A page's content is at most 680 px wide (`PAGE_MAX_W`), so in a wide window a row's name and
  its control stay close enough to read across.
- A `heading` is `LABEL` bold `muted` text, with `SECTION` space above. Groups are separated by
  space, not dividers. A page with more than one group names each with a heading.
- A good status ("Connected") is a `SUCCESS` tick followed by `muted` words.
- A `row` is the name on the left, with its (i) right after it, and the control right-aligned in
  a fixed-width column. A row of one line is 36 px (`ROW_H`), one of two lines 56 px (`ROW2_H`),
  with no lines between.
- `add_row` is a field and a ghost "+ Add …" button (`add_button`). Frames is the exception: a new
  frame needs more than a name, so "+ New frame…" opens the frame editor.
- A calendar row, a task list row and a tag row are built alike: show box, colour button, icon,
  name, count, then Remove. `row_end` gives the counts one column on every page, and `row_remove`
  shows Remove while the pointer is on the row or the keyboard on the button.
- Removing something says what went and where its content is now, with Undo.
- A page or list with nothing in it says so with `nothing_here`.
- A description is `LABEL` `muted`, also inside a sign-in form.
- A service has its logo in front of its name, in the service's own colours (`settings::logos`):
  18 px on the buttons that connect one, 24 px beside an account. A logo of one colour is moved
  towards `text` until it reads (3:1). A feed and a plain CalDAV server have a `muted` icon.

### Dialogs and windows

- An editor (event, task, frame, new block) opens in a window of its own, with the system's title
  bar. Inside, its first line is the title or name field, in `TITLE`. A prompt drawn inside the
  main window (discard changes, plan here) has no title bar of its own.
- It uses `raised` (`bg` in a window of its own) with the `POPUP` radius, `shadow::WINDOW`, and
  `GROUP` padding (16). `controls::dialog_frame` is the frame of one drawn inside the main window
  and `controls::dialog_title` its title. The command bar and the new task bar use the frame and
  have no title.
- Every form has its fields in one order: name, list, calendar, colour, date, all day, time,
  repeat, tags, due, priority, location, what only that form has, notes. A task's block has both
  its list and its calendar.
- Time is one "from – to" row with its length after it. Due has Today and Tomorrow beside it.
  A yes/no field ("All day", "Flexible", "Completed") has its name in the label column. Notes have
  no label; their placeholder names them.
- Enter in the name saves, and so does Ctrl+Enter anywhere, as Save's tooltip says.
- Labels sit in one column of one width, shared by sibling editors. The label is `LABEL` `muted`,
  aligned to the control's text baseline.
- Whatever is drawn inside the main window stays inside it, in a small tile too
  (`dialogs::popup_width`). In a low one the fields scroll and the buttons stay in view
  (`dialogs::popup_fields`), and Tab scrolls to what it reaches (`controls::follow_focus`).
- A click outside, Escape or Cancel closes an untouched editor at once. With something typed it
  asks "Discard unsaved changes?" first, the new block window too. Escape while something is
  dragged puts it back and does nothing else.
- Dialogs have no resize grip; they size to their content. That includes an editor drawn inside
  the main window where the system can't open one; a window of its own keeps the system's edges.
- Tabs (Task / Event / Frame) are a segmented control: one `fill` track, with the selected tab
  raised on `bg`, not an accent pill.
- A card of details (one click on a block or a task) sits beside what was clicked, with no title
  bar: icon buttons at the top right (Edit, Duplicate, Delete, a short line, then Close), the
  title in `TITLE` beside a 6 px bar of the item's colour with its time under it, then one row per
  fact: a `muted` icon in a 28 px column and `BODY` text. Events and tasks share one `Card`.
- The feedback window is as tall as its content, with its buttons at the foot. Closing it with
  something unsent asks as the editors do, with "Send report" in Save's place.
- A message and the notice of a new version are bars over the page: `controls::bar_frame` and
  `bar_row`, `raised`, 12 × 8 padding, `BODY` text and compact buttons.

### Menus

- Every menu is drawn by `views::menu::Menu`: right-click menus, the header's, the panel's and an
  account's.
- A menu uses `raised` with the `POPUP` radius, `shadow::MENU` and 6 px padding.
- Each item is a full-width ghost row, 28 px tall, with an icon, a label and a right-aligned
  shortcut in `LABEL` `muted`, at least 16 px from the label. The shortcut is the person's own
  binding (the first, when there are several), and shows only where the key does exactly what the
  row does. `Menu::item_keys` and `App::menu_keys` draw it.
- The rows take the menu's width. They show a `fill_hover` background on hover and no fill at rest.
- A picked row has the `accent` across the whole row (`Menu::pick`). A row that switches something
  has a tick box at its far end (`Menu::toggle`).
- A section label is `LABEL` `muted`, and sections are split by a 1 px `border` line inset by 6 px.
- Destructive items go last, in `danger`.

**Lists of calendars** and of task lists can be long, so in a menu or dropdown they are all drawn
by `src/choices.rs`:

- They stand under their account, with its logo, in the order of Settings › Calendars. With one
  group there are no headings.
- Only the list scrolls. The heading, the search and the rows below it are always in the window,
  and the scroll handle shows at rest when there is more. The list is at most 420 px tall and its
  rows 340 px wide; a longer name ends in "…".
- From 8 entries there is a search on top. It has the keyboard as soon as the menu opens and takes
  every letter, so no shortcut runs. It looks in the names and the account, without case or
  accents, and is empty again the next time. `Esc` empties it, then closes the menu.
- The list keeps its size while it is searched, and its place when something is ticked.

### The calendar header

`[‹] [Today] [›]  December 2026 ▾  …  [calendars] [Week ▾]`. The date navigation sits beside
the dates it moves and shows in every window size. The dates are a ghost button in `TITLE` (the
month bold, the year `muted`) that opens the small month to go to a date. `dialogs::small_month` is the same one that date
fields drop down: today has today's marker, the picked day a 2 px `accent` ring, and the days in
view a dot. The calendars menu
(show, hide, subscribe, refresh, re-sync) has the layers icon, so no two header icons look alike.

- **When the window gets narrow**, the task panel folds to its strip as soon as a day beside it
  would be under 64 px (`DAY_MIN_W`), and comes back with the room. One opened by hand stays. Under
  700 px (`COMPACT_W`) the calendar shows one day. The dates get shorter before they would touch
  the icons, and go last.
- **While something is not synced**, a warning triangle (`theme::warning`) stands left of the
  layers icon until a sync works. Its tooltip names each account or calendar, why, and when it was
  last read; a click opens Settings › Calendars. An error is said in plain words; its technical
  part stands on a second line (`sync::plain`), shown only in a tooltip there.
- **The examples line** stands under the toolbar from a first start until the person answers: an
  outlined row with "These are examples.", Start empty, Connect a calendar and Keep them. An empty
  app names its first steps under the panel's lists instead (`src/first.rs`).
- **The focus timer** stands before the layers icon on a `fill` ground, only while it runs or
  has just run out: the task's tick box and name, a ring that fills, the time left in whole
  minutes (seconds only in the last one), pause, and its menu, which can also turn it off. Where
  the header has no room it gets a row of its own below. Nothing jumps to the front for it and it
  makes no sound.

### The task panel's tools

The bottom row (a column on the rail) holds one icon per job, each with a tooltip: plan my tasks,
search (which is the command bar too), help and settings. Help is a menu with the guide and the keyboard
shortcuts, so no two icons read as help.

A right click on the panel's empty space, its title or a heading without a menu of its own
(a pinned group, Completed) opens the panel's menu (`App::panel_menu`): new task and list, plan,
fold or open every list, the list options, archive, which side the panel sits on, and hiding it.
The rail has the same menu without the folding. A list's heading keeps its own menu.

### The (i) icon

It is 14 px, `muted`, and turns `text` on hover. It sits 4 px after the name it explains, on the
name's line, and never at the end of the row. `guide::info` draws it everywhere.

## Calendar visuals

- **Blocks** use the `BLOCK` radius, with 4 px between neighbouring blocks.
  - **On a light theme** an event's fill is the calendar colour at 50% on a pale grey, and stronger
    while hovered or selected, held back as far as its time line needs for 4.5:1
    (`theme::light_tint`).
  - **On a dark theme** an event's fill, a timed block's and an all-day chip's alike, is the colour
    at 50% (`DARK_TINT`) on `bg`, under `text`. It is held back further where needed, so that its
    time line (`text` 15% towards the fill) keeps 4.5:1 on every colour (`theme::dark_tint`).
    Bright pastel fills under `INK` are for the light theme only.
  - A planned task session is the colour at 18% on `bg`, with a 3 px left bar in the full colour
    and a 1 px edge in the colour at 75% on `bg`. That shows it is a task at a glance.
  - An event carries the same 1 px edge, darkened so it reads on the stronger fill: the colour
    at 35% toward black on a light theme, the colour itself on a dark theme. A stroke in the
    fill colour disappears.
  - Text uses `INK` on light fills and `text` on tinted and dark ones. The time is `SMALL`, and
    the title `BODY` bold.
  - Text that doesn't fit ends in "…" rather than being cut.
  - A block under 30 minutes shows the title only.
- **Frames** are the frame colour at 8% across the slot, with a 2 px top edge in the full colour
  and the name in `SMALL` `muted`. There is no bottom edge: it would read as the now line. A
  frame never draws over a block's text. A skipped day keeps the frame, greyed.
- **Today** is marked one way in every view: its date (the day's number in the week header, the
  month view and the small month, the word “Today” in the agenda) in `on_accent` on an `accent`
  capsule, round when it holds a number. `views::today_marker` draws it. Red is never used for
  today; it means the now line, and overdue in the task panel and on a due task's flag.
- **Hour labels** fade out as they meet the top or bottom of the scrolled grid, so half a label
  never shows under the header.
- **The now line** is 2 px `now`, with an 8 px dot at the left edge of today's column. It spans
  today only, over the blocks, and leaves out the words it would cross.
- **All-day items** are rows of chips 22 px tall with the `CHIP` radius.
  - An event is a colour fill: 55% on `bg` in light, the dark block tint in dark, under `text`.
  - A task is a `fill` chip with its flag icon.
  - Titles end in "…".
  - Events and deadlines share 3 rows; with more, the last one is a "+N more" chip that opens the
    day. A single day has rows on 30% of its height, and the chip opens the rest in place.
- **Past and dimmed:** a past block keeps its colour at 55% opacity, and its text stays at 4.5:1
  against what it sits on.
- **By keyboard:** the week and the month are one Tab stop. The arrow keys go through
  events, due tasks and “+N more” and turn the page past the last one. Enter opens the card, or the
  day behind “+N more”; Del deletes an event, Escape leaves. A 2 px `accent` ring outside the edge
  shows where the keyboard is (`views/keyboard.rs`). The agenda's rows are stops themselves.
- **Selected:** a stronger fill and a 1.5 px `text` line at the block's edge. Dragging lifts it with `shadow::MENU`.
- **A click on an empty time** makes a block of the “Default block length”.
- **Dragged onto the task panel:** a task's block is unscheduled when it is let go there, and the
  word "Unschedule" beside the pointer says so. An event has no place there: it shows where it was,
  with the "no drop" pointer, and stays.
- **Done tasks:** a checked box and struck-through title, at the past opacity.
- **Agenda rows** are three columns: a lead slot (the colour dot, or a task's box in its place),
  the time, as wide as the widest time and left-aligned like “All day”, and the title. Every title
  starts on one column, and the columns are `ITEM` apart.

## Copy

- Use sentence case everywhere: titles, buttons, menu items and headings. Proper names keep their
  capitals ("Google Calendar").
- Buttons start with a verb: "Save", "Delete event", "Add list". Never "OK" when a verb fits.
- Use "…" (one character) when more input follows and in placeholders that trail off. Never write
  "...".
- Use typographic quotes: "Work" and 'Inbox' become “Work” and ‘Inbox’, and an apostrophe is ’.
  Type them as characters, not `\u{…}`, so the catalogs match.
- One action has one name wherever it is offered: "Delete task" on the card and in the menu.
- A length reads "45m" or "1h 30m" (`fmt_duration`). A date reads "Wed, Nov 11", with the year when
  it is another one (`fmt_date`), and with a time "Wed, Nov 11, 10:28".
- A description is one line with no closing full stop. Two sentences get both full stops.
- Never use "we", "oops" or "please". An error says what to do next.
- Text that counts goes through `trn`, and every text goes through `tr` or `trf`.
- Dates in titles are capitalised as the locale does: "Nov – Dec", not "nov – dec".

## Before and after

```
Settings row                     before                         after
                 Dim past events            [ No        ▾]    Dim past events              [ ●]
                 (Yes/No combo, 56 px row)                    (switch, 36 px row)

Event editor buttons
                 [Save] [Cancel] [Skip] [Delete]             [Delete]          [Cancel] [ Save ]
                 (four grey buttons)                          danger ghost      secondary primary

Context menu
                 ( Edit )                                     ┌──────────────────────────────┐
                 ( Copy task session )                        │ ✎  Edit                      │
                 ( Unschedule session )                       │ ⧉  Copy task session         │
                 (grey pills, ragged widths)                  ├──────────────────────────────┤
                                                              │ ✕  Unschedule session        │
                                                              └──────────────────────────────┘
                                                              (full-width rows, fill on hover)

Week block
                 09:30 – 11:3                                 09:30 – 11:30
                 Design ses                                   Design session…
                 (cut off)                                    (ends in an ellipsis)
```

The screenshots that go with each change are in its PR.
