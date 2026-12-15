//! What differs between Linux, Windows and macOS: where files are kept and
//! how a link is opened in the browser.

use std::path::{Path, PathBuf};

/// The supported MCP clients. Keep the variants stable: the settings UI uses
/// them as its client selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum McpClient {
    ClaudeDesktop,
    Codex,
    GoogleAntigravity,
}

/// A copyable, client-specific MCP configuration entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpConfigSnippet {
    pub client: McpClient,
    pub config_path: PathBuf,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub snippet: String,
}

impl McpClient {
    pub const ALL: [Self; 3] = [Self::ClaudeDesktop, Self::Codex, Self::GoogleAntigravity];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex",
            Self::GoogleAntigravity => "Google Antigravity",
        }
    }
}

/// The installed MCP server executable next to the running Katlendar binary.
///
/// Cargo puts test executables in `target/*/deps`, so the lookup also checks
/// the parent of that directory. Installed packages put both binaries in the
/// same `bin` directory. The first existing candidate wins; if none exists,
/// the normal sibling path is returned so a freshly installed setup still has
/// a useful copyable snippet.
pub fn mcp_executable() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| mcp_executable_from(&exe))
}

fn mcp_executable_from(app_executable: &Path) -> Option<PathBuf> {
    let parent = app_executable.parent()?;
    let name = if cfg!(windows) {
        "katlendar-mcp.exe"
    } else {
        "katlendar-mcp"
    };
    let direct = parent.join(name);
    let from_deps = parent.parent().map(|dir| dir.join(name));

    from_deps
        .as_ref()
        .filter(|path| path.is_file())
        .cloned()
        .or_else(|| direct.is_file().then_some(direct.clone()))
        .or(Some(direct))
}

/// Build the platform-specific config file path for an MCP client.
pub fn mcp_config_path(client: McpClient) -> Option<PathBuf> {
    let home = home()?;
    Some(match client {
        McpClient::ClaudeDesktop => {
            #[cfg(target_os = "macos")]
            {
                home.join("Library/Application Support/Claude/claude_desktop_config.json")
            }
            #[cfg(windows)]
            {
                PathBuf::from(std::env::var_os("APPDATA")?)
                    .join("Claude/claude_desktop_config.json")
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                home.join(".config/Claude/claude_desktop_config.json")
            }
        }
        McpClient::Codex => home.join(".codex/config.toml"),
        McpClient::GoogleAntigravity => home.join(".gemini/antigravity/mcp_config.json"),
    })
}

/// Return a complete snippet to merge into the client's MCP configuration.
pub fn mcp_config_snippet(client: McpClient) -> Option<McpConfigSnippet> {
    let command = mcp_executable()?;
    let config_path = mcp_config_path(client)?;
    let args = Vec::new();
    let command_string = command.to_string_lossy();
    let snippet = match client {
        McpClient::Codex => format!(
            "[mcp_servers.katlendar]\ncommand = {}\nargs = []",
            toml_string(&command_string)
        ),
        McpClient::ClaudeDesktop | McpClient::GoogleAntigravity => {
            let command =
                serde_json::to_string(command.as_os_str().to_string_lossy().as_ref()).ok()?;
            format!(
                "{{\n  \"mcpServers\": {{\n    \"katlendar\": {{\n      \"command\": {command},\n      \"args\": []\n    }}\n  }}\n}}"
            )
        }
    };
    Some(McpConfigSnippet {
        client,
        config_path,
        command,
        args,
        snippet,
    })
}

fn toml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The folder the app's data folder goes in, before the portable home is
/// considered: `$XDG_DATA_HOME`, else ~/.local/share on Linux, %APPDATA% on
/// Windows and ~/Library/Application Support on macOS.
pub fn data_base() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| native_base(".local/share"))
}

/// The same for settings: `$XDG_CONFIG_HOME`, else ~/.config on Linux; on
/// Windows and macOS settings sit beside the data.
pub fn config_base() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| native_base(".config"))
}

#[cfg(windows)]
fn native_base(_unix: &str) -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn native_base(_unix: &str) -> Option<PathBuf> {
    home().map(|h| h.join("Library/Application Support"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn native_base(unix: &str) -> Option<PathBuf> {
    home().map(|h| h.join(unix))
}

#[cfg(not(windows))]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| {
            let drive = std::env::var_os("HOMEDRIVE")?;
            let path = std::env::var_os("HOMEPATH")?;
            Some(format!("{}{}", drive.to_string_lossy(), path.to_string_lossy()).into())
        })
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_mcp_beside_release_or_debug_binary() {
        let root = tempfile_dir("mcp-path");
        let debug = root.join("debug");
        fs::create_dir_all(debug.join("deps")).unwrap();
        let mcp = debug.join(if cfg!(windows) {
            "katlendar-mcp.exe"
        } else {
            "katlendar-mcp"
        });
        fs::write(&mcp, b"test").unwrap();

        let found = mcp_executable_from(&debug.join("deps/katlendar")).unwrap();
        assert_eq!(found, mcp);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn snippets_use_expected_wire_shapes_and_escape_command() {
        let json = mcp_config_snippet(McpClient::ClaudeDesktop).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json.snippet).unwrap();
        assert_eq!(
            value["mcpServers"]["katlendar"]["args"],
            serde_json::json!([])
        );
        assert_eq!(
            value["mcpServers"]["katlendar"]["command"],
            json.command.to_string_lossy().as_ref()
        );

        let toml = mcp_config_snippet(McpClient::Codex).unwrap();
        assert!(toml
            .snippet
            .starts_with("[mcp_servers.katlendar]\ncommand = \""));
        assert!(toml.snippet.ends_with("\nargs = []"));
        assert!(!json.snippet.contains("secret"));
        assert!(!toml.snippet.contains("secret"));
    }

    #[test]
    fn client_names_and_config_paths_are_stable() {
        assert_eq!(McpClient::ALL.len(), 3);
        assert_eq!(McpClient::ClaudeDesktop.display_name(), "Claude Desktop");
        assert!(mcp_config_path(McpClient::ClaudeDesktop)
            .unwrap()
            .ends_with("Claude/claude_desktop_config.json"));
        assert!(mcp_config_path(McpClient::Codex)
            .unwrap()
            .ends_with(".codex/config.toml"));
        assert!(mcp_config_path(McpClient::GoogleAntigravity)
            .unwrap()
            .ends_with(".gemini/antigravity/mcp_config.json"));
    }

    #[test]
    fn toml_command_escaping_preserves_windows_paths() {
        let command = r#"C:\\Program Files\\Katlendar\\katlendar-mcp.exe"#;
        assert_eq!(
            toml_string(command),
            r#""C:\\\\Program Files\\\\Katlendar\\\\katlendar-mcp.exe""#
        );
    }

    fn tempfile_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("katlendar-platform-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }
}

/// Opens a web page in the default browser, without waiting for it.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    let mut cmd = {
        // not `cmd /c start`, which would read & in the link as its own
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    if let Err(e) = cmd.arg(url).spawn() {
        eprintln!("could not open {url}: {e}");
    }
}
