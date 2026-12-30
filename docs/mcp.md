# MCP setup

Katlendar includes a local Model Context Protocol (MCP) server. It uses
stdio: an MCP client starts `katlendar-mcp` and exchanges newline-delimited
JSON-RPC messages with it. The server reads and changes the local Katlendar
data; it does not connect to a remote MCP service.

This page covers Claude Code, Claude Desktop, Codex, Cursor, Google
Antigravity and Hermes. It describes
the setup implemented in this repository. It does not install an agent or
edit an agent's configuration file for you.

## Where the server is

Every release package installs `katlendar-mcp` beside the `katlendar` app,
together with the `katlendar-cli` command line:

| Package | `katlendar-mcp` |
| --- | --- |
| `.deb`, the Arch package | `/usr/bin/katlendar-mcp` |
| Linux tarball | `katlendar-mcp` in the unpacked folder, beside `katlendar` |
| Windows zip | `katlendar-mcp.exe` in the unpacked folder, beside `katlendar.exe` |
| macOS `.dmg` | `Katlendar.app/Contents/MacOS/katlendar-mcp` |

Packages from 0.1.0-beta.7 and earlier hold only the app; with those, build
the server yourself as below.

## Build the local server

The MCP executable is a separate workspace binary. Build it from the
repository:

```sh
cargo build --release -p katlendar-mcp
```

The exact executable produced is:

- Linux and macOS: `target/release/katlendar-mcp`
- Windows: `target/release/katlendar-mcp.exe`

For a debug build, use `cargo build -p katlendar-mcp`; the corresponding path
is `target/debug/katlendar-mcp` (or `.exe`). A plain `cargo build` at the
root builds the app, `katlendar-mcp` and `katlendar-cli` into the same folder,
which is the layout Settings › MCP expects. Katlendar does not register the
server with any agent for you.

An absolute path is safest in an agent configuration. JSON and TOML require
backslashes and quotes to be escaped according to their respective syntax.
The server takes no command-line arguments, so its `args` value is an empty
array when the client supports one.

## Settings page and generated snippets

In Katlendar, open **Settings → MCP**, choose a client, and use **Copy**.
The page displays the client-specific config path and copies a snippet to the
clipboard. It does **not** create, edit, merge, or validate the config file.
Save the snippet in the existing config file, merge it with other servers
rather than replacing them, and restart the agent.

The generated templates use the resolved `katlendar-mcp` executable path next
to the running Katlendar binary and no arguments. If that path is unavailable,
the page displays an error instead of copying a misleading command; if the
path is known but no `katlendar-mcp` is there, the page says so under the
snippet:

**Claude Code** (a command; it writes `~/.claude.json`):

```sh
claude mcp add --scope user katlendar -- /path/to/katlendar-mcp
```

`--scope user` makes Katlendar available in every folder. A project's own
`.mcp.json` entry of the same name takes precedence inside that project.

**Claude Desktop, Cursor and Google Antigravity** (JSON):

```json
{
  "mcpServers": {
    "katlendar": {
      "command": "/path/to/katlendar-mcp",
      "args": []
    }
  }
}
```

**Codex** (TOML):

```toml
[mcp_servers.katlendar]
command = "/path/to/katlendar-mcp"
args = []
```

**Hermes** (YAML):

```yaml
mcp_servers:
  katlendar:
    command: "/path/to/katlendar-mcp"
    args: []
```

**Any other MCP client** that starts a stdio server: the command is the
absolute path of `katlendar-mcp`, with no arguments and no environment.

The snippets are examples of the wire shape; the app inserts the concrete
absolute path it finds. They do not claim that a missing binary was installed.

## Configuration files

The client paths are different. The path shown by Settings → MCP is based on
the current user's home/config environment:

| Client | Configuration file |
| --- | --- |
| Claude Desktop on Linux | `$XDG_CONFIG_HOME/Claude/claude_desktop_config.json`, or `~/.config/Claude/claude_desktop_config.json` when `XDG_CONFIG_HOME` is unset |
| Claude Desktop on macOS | `~/Library/Application Support/Claude/claude_desktop_config.json` |
| Claude Desktop on Windows | `%APPDATA%\\Claude\\claude_desktop_config.json` |
| Claude Code | `~/.claude.json`, written by `claude mcp add` |
| Codex | `~/.codex/config.toml` |
| Cursor | `~/.cursor/mcp.json` |
| Google Antigravity | `~/.gemini/config/mcp_config.json` |
| Hermes | `~/.hermes/config.yaml` |

The clients other than Claude Desktop use the paths above directly;
`XDG_CONFIG_HOME` does not relocate them in the current implementation. On Windows,
`HOME`-style notation in examples means the user's profile; use the concrete
path shown by the app.

The JSON clients use the `mcpServers` object. Codex uses the TOML
`mcp_servers.<name>` table and Hermes the YAML `mcp_servers` map. Keep the
rest of an existing file and merge the `katlendar` entry into it.

## The focus timer

The focus timer counts work and breaks while the time planned for a task
lasts. It starts by itself when the block begins, and an agent can read and
control it:

| Tool | What it does |
| --- | --- |
| `focus_timer` | reads it: the task, `work`, `break` or `off`, paused or not, the round, when this part ends, the seconds left |
| `start_focus_timer` | starts it for `task`, or with no `task` for the one planned now |
| `pause_focus_timer`, `continue_focus_timer` | |
| `skip_break` | goes on with work at once; during work it is refused |
| `stop_focus_timer` | ends it, and it does not start again for the blocks that are on now |
| `set_task_focus_timer` | `on: false` keeps it from starting by itself for one task |

Each answers with the timer as it then is. A block's start is only acted on
by the window, open or closed to the tray: with no Katlendar running, an
agent can start the timer itself, but nothing starts by the plan.

The same is there for scripts as `katlendar-cli focus`, and to read as
`GET /v1/focus` in the local HTTP API. Both can wait for a change instead of
asking every second. This prints a line for each change and one every
30 seconds, in the form Waybar's custom modules read:

```sh
katlendar-cli --json focus watch --every 30 | jq --unbuffered -c \
  '{text: (if .state == "off" then "" else "\(.title) \((.left_s + 59) / 60 | floor)m" end), class: .state}'
```

And this runs a program whenever a round of work begins:

```sh
katlendar-cli --json focus watch | jq --unbuffered -r '"\(.state) \(.round)"' |
while read -r state round; do
  if [ "$state" = work ] && [ "$round" != "$last" ]; then ./work-begins.sh; fi
  [ "$state" = work ] && last=$round || last=
done
```

Over HTTP, `rev` counts the changes: `/v1/focus?rev=4&wait=60` answers as
soon as it is no longer 4, or after 60 seconds (300 at most). Other requests
are answered meanwhile.

## Opening an event or a task in the window

A script or a desktop widget can bring the Katlendar window forward with one
event or task open in its editor:

```sh
katlendar-cli show event 123
katlendar-cli show task 45
```

The ids are those of `katlendar-cli --json agenda`, `task list` and the local
HTTP API. Each time a repeating event happens has an id of its own, so the id
alone opens the right one. An event that can't be changed opens to be read.
Nothing being typed is lost: an editor with unsaved changes asks about them
first, and the item opens after Save or Discard.

It needs the window, open or closed to the tray, and does not start
Katlendar. The exit code says what came of it:

| Code | Means |
| --- | --- |
| 0 | it is open, or opens once the person has answered about unsaved changes (`"shown": "asking"` with `--json`) |
| 3 | the window did not answer, or is an older version that can't do this |
| 4 | nothing has that id, or a new block is being filled in, which opening it would drop |
| 5 | Katlendar is not open: start it, then ask again |

On Wayland the desktop decides which window may come to the front. A launcher
or bar that has an activation token passes it on as `XDG_ACTIVATION_TOKEN`.
Without one, a window that is open on another workspace may only be marked as
wanting attention, and the item is open when you go to it. Hyprland brings it
forward only with a token and `misc:focus_on_activate` on, which is off by
default. A window closed to the tray opens where you are in any case. A bar that can focus windows itself focuses Katlendar's first, then calls
`show`, so that the editor opens last and has the keyboard.

There is no MCP tool for this. An agent works in the background, and a window
that takes the front while the person types elsewhere would be in the way.

## stdout and stderr

`katlendar-mcp` reserves **stdout** for newline-delimited JSON-RPC protocol
messages. Do not wrap it in a command that prints banners, progress, shell
prompts, or logs to stdout: those bytes break the MCP connection. Diagnostics
must go to stderr. The protocol tests expect successful EOF shutdown, valid
JSON-RPC output on stdout, and no stderr output from a normal server session.

The separate `katlendar-cli` command line has human-readable output and a `--json` mode;
it is not the MCP server and must not be used as the MCP command in these
snippets.

## When the desktop window is open

The desktop window owns the Katlendar data lock and also listens on a
per-user local IPC endpoint. Agent and MCP requests try the GUI first:

- Unix: `$XDG_RUNTIME_DIR/katlendar.sock`, or a temporary
  `katlendar-runtime/katlendar.sock` location when `XDG_RUNTIME_DIR` is unset.
- Windows: the named pipe `\\.\pipe\katlendar-<USERNAME>`.

A request that reaches the GUI is handled by the window's current in-memory
data. Changes therefore keep the GUI's undo history, save behavior and toast
feedback. A listener thread takes each request in and wakes the window, which
handles the requests one at a time in its logic step. That step also runs
while the window is not drawn (hidden on another workspace, minimised or
covered), so a hidden window still answers, typically within a quarter of a
second. A request the window has not taken up within the timeout (3 seconds)
is answered with an error and never runs; that is also what happens while the
window is closed to the tray.

If no GUI endpoint is available, the shared agent client can fall back to a
direct store operation. The direct operation must acquire the same data lock;
it is not a second writer alongside an open window. A timeout, broken pipe,
protocol error or other post-connection failure is not treated as safe
permission to write the files, because the GUI may already have accepted the
request. Close the desktop window before relying on direct-store fallback.

## What is and is not verified

The repository tests cover the MCP stdio protocol, JSON/TOML snippet shape,
local IPC routing and direct-store fallback on the development host. The
release workflow builds the desktop packages for Linux, Windows and macOS,
but this documentation does not claim that agent setup or runtime IPC has
been exercised on every operating system. Verify the selected client and
binary on the machine where you configure them.
