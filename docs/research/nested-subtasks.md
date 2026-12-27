# Subtasks inside subtasks

> A dated note, gathered 2026-12-24: its file paths, and what it says is built or not, are from that time.

How other programs nest subtasks, what Markdown says about nested lists, and what Katlendar does with both.
**(unverified)** marks what no primary source was found for.

## What others do

| Program | Depth | Counts | Ticking a parent |
|---|---|---|---|
| [Todoist](https://www.todoist.com/help/articles/introduction-to-sub-tasks-kMamDo) | four levels of indent; a sub-task can have its own date | | the API's `item_complete` completes the sub-tasks too ([task-integrations.md](task-integrations.md)); the help page doesn't say |
| [Org mode](https://orgmode.org/manual/Checkboxes.html) | no limit | `[n/m]` counts direct children, or all of them with a setting | the parent's box follows its children, `[-]` when some are done |
| [Obsidian Tasks](https://publish.obsidian.md/tasks/Queries/Layout) | as the file nests them, shown with `show tree` | | not said **(unverified)** |
| OmniFocus | no limit **(unverified)** | | a setting for each project completes it with its last action (forum posts only) |
| [ClickUp](https://developer.clickup.com/docs/tasks) | subtasks are tasks with a `parent`, and can have subtasks | | not said **(unverified)** |

## What Markdown says

- [CommonMark 0.31.2](https://spec.commonmark.org/0.31.2/): a nested list starts where the words of the item above
  start: 2 columns in under `- `, 3 under `1. `. A tab goes to the next multiple of 4. A fenced code block ends
  with the same character, at least as many of them, and nothing after them.
- [GitHub's Markdown](https://github.github.com/gfm/): `- [ ]` and `- [x]` items may nest to any depth. `[ ]` without
  a list marker is not one.
- [Obsidian](https://help.obsidian.md/syntax) takes any character in the box, and by itself counts each but the
  space as complete. The Tasks plugin and many themes read `[/]` as in progress and `[-]` as cancelled **(unverified)**.

## What Katlendar does, and why

- **The notes are the only place the tree is kept.** It is read anew from the Markdown each time
  (`checklist.rs`), into one flat list in reading order. No saved data changes, an older version reads the same
  notes, and nothing calls itself, so there is no depth it breaks at.
- **An edit changes only the lines it must.** Lines that aren't understood, blank lines and line ends stay as
  written. A moved item takes all that is under it along, indented for its new level.
- **Two columns further in is nested**, also under `1. `, where CommonMark wants three. People write it that way, and
  Katlendar showed it as nested before. What Katlendar writes itself is always far enough in for CommonMark.
- **Signs in the box are kept.** `[/]`, `[>]` and the like are open, `[-]` is done, and the sign stays until the item is
  ticked or unticked. That follows the plugin's reading, since a step in progress is not done. `- [1] The book` stays words, since a digit there is more likely a source.
- **Ticking a parent ticks only the parent.** Ticking a task leaves its subtasks alone too, an edit stays one
  line, and nothing has to be remembered to undo it. The count beside the parent shows what is still open.
- **A count takes in everything under an item**, not only its direct children, as the task's own count does.
- **A subtask has no date, length or place on the calendar of its own.** That would need a syntax of ours in the notes, or
  saved data that points at a line which can change in another program. A step that needs a date is a
  task. Dates written in the words stay there as words.
- **What is folded is not saved.** It belongs to neither the notes nor the services they are sent to.

A list of 3,000 items first took about 40 ms a frame, since every row was laid out. Rows out of sight are now
only measured, which takes about 8 ms a frame, and about 85 ms once when the list is first drawn (an optimised build on
a desktop PC; `how_long_a_long_list_takes` measures it).

## Subtasks of ClickUp and Todoist

There a subtask is a task: it has its own id, date, status and people. The two ways to show the nesting:

1. **Fold them into the parent's notes as a checklist.** Not built. A task would then be two things, a line here and a
   task there. Each edit of the notes would have to be told apart into edits of several tasks, and a line renamed
   while its task changes on the server could end as a second task or a lost one. Dates, priorities and sessions on the
   calendar would have nowhere to go.
2. **Keep them as tasks and draw them under their parent.** Built. The sync already gets each parent's id with the task, and
   `Data::nested` only orders what is drawn. Nothing about the parent is sent, and which tasks exist does not depend on it, so
   nesting can't double or lose one. A parent that is missing, in another list or in a ring leaves the task
   on the outermost level.

Not possible from Katlendar for now: giving a task another parent. ClickUp's
[update call](https://developer.clickup.com/reference/updatetask) can change `parent` to another task but can't clear it,
so a subtask could be moved in but never out again. A dragged subtask therefore stays under its parent.

Tasks synced before this keep no parent until they are read again: ClickUp's at the next full read, Todoist's when the
task changes there.
