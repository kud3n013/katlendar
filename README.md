<p align="center"><img src="assets/icon.png" alt="Katlendar icon: a blue cat holding a pocket watch" width="160"></p>

# Katlendar

A fast desktop calendar and task planner for Linux, Windows and macOS,
written in Rust with [egui](https://github.com/emilk/egui). Everything is
local: your data stays in files on your computer, and Katlendar has no account
of its own.

**Katlendar is in beta.** Website: <https://katlendar.date> · Guide: <https://katlendar.date/guide/>

## Download

Builds for every release are on the
[releases page](https://github.com/kud3n013/katlendar/releases):

| System | File |
| --- | --- |
| Debian, Ubuntu, Mint | `katlendar_<version>_amd64.deb` |
| Arch, CachyOS and other Linux (x86_64) | `katlendar-<version>-linux-x86_64.tar.gz` |
| Windows 10 and 11 | `katlendar-<version>-windows-x86_64.zip` |
| macOS 11+ (Apple silicon and Intel) | `katlendar-<version>-macos-universal.dmg` |

The Windows and macOS builds are not signed by a paid certificate yet:
Windows SmartScreen may warn about an unknown publisher ("More info" →
"Run anyway"), and on macOS right-click the app and choose Open the first
time. `SHA256SUMS.txt` on each release lists the files' checksums.

Each package also holds two agent binaries beside `katlendar`:
`katlendar-mcp`, the local MCP server, and `katlendar-cli`, the command line
(`/usr/bin` in the `.deb`; next to the app in the tarball, the zip and
`Katlendar.app/Contents/MacOS`).

## Features

- **Calendar views**: 1–9 days, week, two weeks, month, and agenda; ISO week
  numbers; a live clock line; Ctrl+wheel zoom; Shift+wheel to pan by days.
- **Direct editing**: click or drag to create events, drag to move, drag an
  edge to resize, with 15-minute snapping and side-by-side layout of
  overlapping events.
- **Tasks**: an Inbox plus your own coloured lists, tags with filter chips,
  priority, duration, due dates (with repeats), earliest-start dates, and
  pinned Overdue / Due today / Due tomorrow / Due soon sections.
- **Time blocking**: drag a task onto the calendar to book a session; a task
  can have several sessions; reschedule, follow-up, and split actions move
  work to the next free slot.
- **Frames**: blocks of time set aside for certain kinds of work, such as
  "Deep work" on weekday mornings or "Quick wins" for tasks under 30 minutes.
  A frame repeats on chosen days and can take only tasks from certain lists,
  with certain tags, or up to a length. Make one from the + menu (`B`) or by
  right-clicking the calendar.
- **Planner**: one click fits open tasks into your frames, or free working
  time (Mon–Fri, 08:00–18:00), splitting long tasks into chunks.
- **Quick entry**: press `Ctrl+T` and type
  `Write report #deep-work !high >Work 90m .tomorrow` to set tags, priority,
  list, duration, and due date in one line.
- **Notifications**: reminders before events and planned tasks, and of due and
  overdue ones, also while closed to the tray; open, snooze or tick off right
  there. Reminders already set on events in your calendars are used.
- **Calendar subscriptions**: subscribe to read-only `.ics` feeds
  (`https://` or `webcal://`), refreshed automatically.
- **Accounts**: two-way sync of calendars with Google, Microsoft 365 /
  Outlook.com, Nextcloud, other CalDAV servers and Proton, and of tasks with
  Nextcloud, other CalDAV servers, Todoist and ClickUp. Issues and pull
  requests assigned to you on GitHub come in as tasks, read-only. Google,
  Microsoft and GitHub sign you in on their own page in your browser; Todoist
  and ClickUp take an API token. See [Accounts](https://katlendar.date/guide/accounts/) in the
  guide.
- **Obsidian**: the tasks in a vault's notes as a task list, both ways: notes
  tagged `#task`, `- [ ]` lines, or both. Nothing leaves your computer. See
  [Obsidian](https://katlendar.date/guide/obsidian/) in the guide.
- **Comfort**: command bar (Ctrl+K), search, undo with a grace toast,
  light/dark themes, a task panel that can sit on the left or the right,
  and a full keyboard shortcut set (press `.`). Every shortcut can be
  changed in Settings → Shortcuts; `Ctrl+,` opens settings.
- **MCP**: a local `katlendar-mcp` server for Claude Code, Claude Desktop,
  Codex, Cursor, Google Antigravity and Hermes. See the [MCP setup guide](docs/mcp.md); the server
  ships beside the app and does not edit agent configuration files.

## Build and run

Requires a Rust toolchain (edition 2021).

```
cargo build --release
./target/release/katlendar
```

`cargo run` starts a debug build and `cargo test` runs the tests.
`katlendar --version` prints the version and `katlendar --check-update` asks
whether a newer one is out.

[docs/architecture.md](docs/architecture.md) says how the code is laid out and
where new code goes. [docs/releasing.md](docs/releasing.md) says how to make a
release. [docs/README.md](docs/README.md) lists every document and when to read
it.

## Data and privacy

Events, tasks and calendars are kept in `katlendar/data.json` and settings
and shortcuts in `katlendar/config.json`, inside:

| System | Data | Settings |
| --- | --- | --- |
| Linux | `$XDG_DATA_HOME` (usually `~/.local/share`) | `$XDG_CONFIG_HOME` (usually `~/.config`) |
| Windows | `%APPDATA%` | `%APPDATA%` |
| macOS | `~/Library/Application Support` | `~/Library/Application Support` |

`XDG_DATA_HOME` and `XDG_CONFIG_HOME` are honoured on every system when set.

Older versions kept settings inside `data.json`; they are read from there
once and then saved to `config.json`.

A damaged file, or one with something this version doesn't know, is copied to
`data.json.unreadable` or `config.json.unreadable` beside it before anything
is saved in its place, and the window says so. It then starts with an empty
calendar; settings that can still be read are kept. A file that can't be
opened just now is left alone, and nothing is saved over it.

Passwords, sign-ins, API keys and the links of Proton Calendar feeds are kept
in your system's keyring (Secret Service on Linux, Credential Manager on
Windows, the Keychain on macOS). On a system with no keyring running you can
allow a file, `secrets.json`, beside `data.json` instead. It is guarded in the
same way: a damaged one is copied to `secrets.json.unreadable`, which may still
hold passwords, before a new one is saved. The links of other subscribed
calendars are stored in `data.json` in plain text. Some providers put an access
key in the link, so treat that file as private.

Katlendar has no server that sees your calendars or tasks, and it sends no
usage statistics or crash reports. It connects to:

- **The accounts and `.ics` feeds you add**, directly.
- **Maps**, when you use them: map pictures come from OpenStreetMap. What you
  type in a place search, roughly where the map is and a spot you pick on it go
  to komoot's Photon server, or to a Photon server you name. With a Google Maps
  API key of your own, the search can go to Google instead.
- **The update check**: when it starts and every 12 hours after, Katlendar
  asks katlendar.date for the list of releases, or GitHub if the site can't be
  reached. The request holds the app's version and nothing about your data.
  Turn it off in Settings → Info → Check for updates.
- **Feedback**, only when you press Send report: what you wrote, an email
  address and a picture if you add them, and technical details if you leave
  that box ticked. It goes through katlendar.date to the developer.

The [privacy statement](https://katlendar.date/privacy/) has the details.

A portable mode is supported: if a folder named like the program with `.home`
after it (`katlendar.home`, or `katlendar.exe.home` on Windows) exists next to
the program, data and settings are kept inside it instead.

## License

GPL-2.0 — see [LICENSE](LICENSE).

The icons are from [Tabler Icons](https://tabler.io/icons), MIT-licensed — see
[assets/tabler/LICENSE](assets/tabler/LICENSE). A few are
katlendar's own, put together from parts of theirs.
The service logos in `assets/brands/` (shown in the settings and as the icon
of a synced task list) are from [Simple Icons](https://simpleicons.org), CC0,
except Google's and Microsoft's; the logos are trademarks of their owners. `assets/brands/build.py` makes the font of them.
