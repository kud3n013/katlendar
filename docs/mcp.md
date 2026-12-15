# MCP setup

Katlendar includes a local Model Context Protocol (MCP) server. It uses
stdio: an MCP client starts `katlendar-mcp` and exchanges newline-delimited
JSON-RPC messages with it. The server reads and changes the local Katlendar
data; it does not connect to a remote MCP service.

This page covers Claude Desktop, Codex and Google Antigravity. It describes
the setup implemented in this repository. It does not install an agent or
edit an agent's configuration file for you.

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
is `target/debug/katlendar-mcp` (or `.exe`). The release packaging workflow
currently packages the desktop `katlendar` binary, not `katlendar-mcp`, so use
the locally built path or put that binary on `PATH`. There is no automatic MCP
installation.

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
the page displays an error instead of copying a misleading command:

**Claude Desktop and Google Antigravity** (JSON):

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
| Codex | `~/.codex/config.toml` |
| Google Antigravity | `~/.gemini/antigravity/mcp_config.json` |

Codex and Google Antigravity use the paths above directly; `XDG_CONFIG_HOME`
does not relocate those two paths in the current implementation. On Windows,
`HOME`-style notation in examples means the user's profile; use the concrete
path shown by the app.

The JSON clients use the `mcpServers` object. Codex uses the TOML
`mcp_servers.<name>` table. Keep the rest of an existing JSON/TOML file and
merge the `katlendar` entry into it.

## stdout and stderr

`katlendar-mcp` reserves **stdout** for newline-delimited JSON-RPC protocol
messages. Do not wrap it in a command that prints banners, progress, shell
prompts, or logs to stdout: those bytes break the MCP connection. Diagnostics
must go to stderr. The protocol tests expect successful EOF shutdown, valid
JSON-RPC output on stdout, and no stderr output from a normal server session.

The separate `katlendar` CLI has human-readable output and a `--json` mode;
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
feedback. The GUI polls this endpoint without blocking its event loop and
handles one request at a time.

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
