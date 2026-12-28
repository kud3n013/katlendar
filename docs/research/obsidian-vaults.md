# Tasks in Obsidian vaults

> A dated note, gathered 2026-12-24: the plugin versions, and what it says is built or not, are from that time.

How people keep tasks in Obsidian, in which formats, and what a second
program has to respect when it writes into the same files. Every format below
was read in the plugin's own documentation or source.

## A vault

A vault is a folder of Markdown files. Obsidian's settings for it are in
`.obsidian`, its bin is `.trash`; Obsidian hides files and folders whose name
starts with a dot. It watches the folder and shows a change another program
makes, and it saves a note by itself a moment after typing stops. So no
account, server or plugin is needed to read tasks, but the files can change
at any time: by Obsidian, by a sync program, by a script.

[How Obsidian stores data](https://github.com/obsidianmd/obsidian-help/blob/master/en/Files%20and%20folders/How%20Obsidian%20stores%20data.md)

- **Properties** are YAML between two `---` lines at the very start of a note.
  `tags` is a list; `tag` is an old name for it. A date is `2020-08-21`, a
  date with a time `2020-08-21T10:30:00`. Obsidian rewrites JSON between the
  lines as YAML.
  ([Properties](https://github.com/obsidianmd/obsidian-help/blob/master/en/Editing%20and%20formatting/Properties.md))
- **Tags** ignore upper and lower case. `#task/home` lies inside `#task`, and
  a search for `#task` finds it.
  ([Tags](https://github.com/obsidianmd/obsidian-help/blob/master/en/Editing%20and%20formatting/Tags.md))
- **Links into the app:** `obsidian://open?path=<absolute path>` finds the
  vault that holds the file, so neither the vault's name nor its id is needed.
  Values are percent-encoded, `/` as `%2F`. A link can jump to a heading or to
  a block with an id, not to any line.
  ([Obsidian URI](https://github.com/obsidianmd/obsidian-help/blob/master/en/Extending%20Obsidian/Obsidian%20URI.md))

## A line is a task: the Tasks plugin

Read in [obsidian-tasks](https://github.com/obsidian-tasks-group/obsidian-tasks)
(`docs/Reference/Task Formats`, `src/TaskSerializer/DefaultTaskSerializer.ts`,
`src/Task/TaskRegularExpressions.ts`).

A task is a list item (`-`, `*`, `+`, `1.` or `1)`) with a box, which may hold
any one character. It may be indented, and it may stand in a quote or callout
(`> - [ ] …`). The plugin's *global filter* can narrow tasks to those with a
certain text, by convention the tag `#task`.

| Meaning | Emoji format | Dataview format |
|---|---|---|
| due | `📅 2027-01-15` (also read: `📆`, `🗓`) | `[due:: 2027-01-15]` |
| scheduled | `⏳` (also read: `⌛`) | `[scheduled:: …]` |
| start | `🛫` | `[start:: …]` |
| created | `➕` | `[created:: …]` |
| done | `✅` | `[completion:: …]` |
| cancelled | `❌` | `[cancelled:: …]` |
| priority, highest to lowest | `🔺` `⏫` `🔼` `🔽` `⏬` | `[priority:: highest]`, `high`, `medium`, `low`, `lowest` |
| repeats | `🔁 every week when done` | `[repeat:: …]` |
| on completion | `🏁 delete` | `[onCompletion:: …]` |
| id, depends on | `🆔 dcf64c`, `⛔ dcf64c,0h17ye` | `[id:: …]`, `[dependsOn:: …]` |

- **Marks count only at the end of the line.** The plugin takes them off the
  end one by one, in any order, with tags allowed between them. A date in the
  middle of a sentence is text.
- An emoji may be followed by the invisible variation selector U+FE0F.
- Dataview fields may be in `[]` or `()`; the plugin writes `[]`.
- A block id (` ^abc123`) stays the very last thing on the line.
- Ticking a repeating task makes a new line for the next time. The rule is
  English text for a library, so another program can only follow simple ones.
- `[x]` is done and `[ ]` is to do. `[/]` and `[-]` are by custom in progress
  and cancelled; people can define more.

## A note is a task: the TaskNotes plugin

Read in [tasknotes](https://github.com/callumalpass/tasknotes)
(`docs/core-concepts.md`, `src/settings/defaults.ts`,
`src/utils/taskIdentificationFrontmatter.ts`) and its published model package,
`@tasknotes/model` 0.3.2.

A note tagged `task` in its properties is a task. The names can be changed in
the plugin's settings; these are its defaults:

| Property | Holds |
|---|---|
| `title` | the title, when the file name can't hold it exactly; otherwise the file name is the title |
| `status` | `none`, `open`, `in-progress` or `done`; only `done` counts as finished; people add their own |
| `priority` | `none`, `low`, `normal` or `high` |
| `due`, `scheduled` | a date, or a date with a time |
| `timeEstimate` | minutes |
| `completedDate` | the date it was finished |
| `tags` | with `task` among them; `archived` marks an archived one |
| `recurrence`, `complete_instances` | an iCalendar rule, and the days it was done |
| `contexts`, `projects`, `reminders`, `timeEntries`, … | more, which another program should leave alone |

There is no start date and no field for planned blocks.

## What can go wrong when writing

- **A half-written file.** Programs that save by emptying a file and filling
  it again show, for a moment, an empty or cut file. Read then, all its tasks
  seem gone. A file changed in the last moments has to be left to settle.
- **A folder that isn't there.** An unplugged disk or a cloud folder not yet
  mounted looks like an empty vault. Nothing may be concluded from it.
- **Both sides change a note.** Different lines can be merged; the same line
  can't.
- **A sync program's copies** (`….sync-conflict-…`, `… (conflicted copy …)`)
  hold every task a second time.
- **Replacing a file by a rename** keeps a reader from ever seeing half of it,
  but drops what belongs to the old file: its rights, a second hard link, and
  on some systems its extended attributes. A read-only file would be replaced
  all the same, because the rename only asks the folder.
- **Checking and replacing are two steps.** Between the last look at the file
  and the rename another program can write, and the rename goes over that. It
  is microseconds on an idle machine, but 45 ms and three lost lines were seen
  on a busy one. Linux (`renameat2`) and macOS (`renameatx_np`) can let two
  files swap places in one step: what comes out is then looked at, and put
  back if it is not what was read. Name the note first in that call, so that
  what watches the folder hears of its new text last. Obsidian takes it for a
  plain change. Not every file system can do it: btrfs and tmpfs can, Linux's
  own NTFS driver (`ntfs3`, 7.4) answers `EINVAL`, and there the gap stays.
- **Putting back takes a moment as well.** Until then others see our text in
  the note. One that reads it there and writes after the note is back writes
  over what was put back: 26 of 2400 runs on a very busy machine. No step
  prevents that, so a copy of what is put back is kept.
- **Windows** has only `ReplaceFileW`, which takes the note away for a moment:
  another program found it missing in one look of ten during 3000 changes. A
  note opened without sharing its writing can't be written by others until the
  rename, which nobody sees; only a file renamed over it in that moment is
  still lost.
- **A copy** of the note from before the change is worth keeping all the same.
- **Links.** A symbolic link in a vault can lead anywhere.

## Checked in Obsidian 1.16.2

A made-up vault (`cargo run -p katlendar-core --example sample_vault`) was
opened in Obsidian itself, which was asked what it had read.

- A checkbox in a callout is drawn as one, but is not among the note's list
  items in Obsidian's own index.
- A tag inside a comment (`%%`), and one right after a box with no space
  (`- [ ]#task`), count as tags of the note.
- `obsidian://open?path=` opens a note by its whole path without `.md`, also
  with spaces, accents (composed or not) and emoji in it.
- When Obsidian changes one property itself, it writes all of them anew:
  `[home]` becomes a list over two lines, and comments are gone. A program
  that changes only the one line is gentler than that.
- Properties that are not valid YAML are ignored as a whole, and the lines
  under them are read as usual.
- Links to folders and notes outside the vault are followed.

## Not found

No setting, plugin or property in wide use names the time a task was planned
for in a way a calendar could share. `⏳` and `scheduled` hold a day.
