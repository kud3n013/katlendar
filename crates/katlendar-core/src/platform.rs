//! What differs between Linux, Windows and macOS: where files are kept and
//! how a link is opened in the browser.

use std::path::{Path, PathBuf};

/// The supported MCP clients. Keep the variants stable: the settings UI uses
/// them as its client selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum McpClient {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
    GoogleAntigravity,
    Hermes,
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
    pub const ALL: [Self; 6] = [
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Codex,
        Self::Cursor,
        Self::GoogleAntigravity,
        Self::Hermes,
    ];

    /// Set up by running a command rather than by editing a file.
    pub const fn is_command(self) -> bool {
        matches!(self, Self::ClaudeCode)
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::GoogleAntigravity => "Google Antigravity",
            Self::Hermes => "Hermes",
        }
    }
}

/// The installed MCP server executable next to the running Katlendar binary.
///
/// Every package puts `katlendar-mcp` in the same folder as `katlendar`:
/// /usr/bin, the unpacked tarball or zip, and `Katlendar.app/Contents/MacOS`;
/// a build leaves both in `target/<profile>`. Cargo puts test executables one
/// level deeper, in `target/<profile>/deps`, so from there the folder above is
/// tried too, but only after the sibling. If none exists, the sibling path is
/// returned, so the page still shows where the server belongs.
pub fn mcp_executable() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| mcp_executable_from(&exe))
}

/// The file name of the MCP server on this system.
pub const MCP_EXECUTABLE_NAME: &str = if cfg!(windows) {
    "katlendar-mcp.exe"
} else {
    "katlendar-mcp"
};

fn mcp_executable_from(app_executable: &Path) -> Option<PathBuf> {
    let parent = app_executable.parent()?;
    let direct = parent.join(MCP_EXECUTABLE_NAME);
    if direct.is_file() {
        return Some(direct);
    }
    let above_deps = (parent.file_name() == Some("deps".as_ref()))
        .then(|| parent.parent())
        .flatten()
        .map(|dir| dir.join(MCP_EXECUTABLE_NAME))
        .filter(|path| path.is_file());
    above_deps.or(Some(direct))
}

/// Whether pacman installed this copy, so that its updates come from pacman
/// and not from a download. The .deb puts the program in /usr/bin too, but
/// leaves nothing in pacman's database.
pub fn from_pacman() -> bool {
    cfg!(target_os = "linux")
        && std::env::current_exe()
            .is_ok_and(|exe| from_pacman_at(&exe, Path::new("/var/lib/pacman/local")))
}

/// pacman's database has a folder for each package, named `name-version-release`.
fn from_pacman_at(app_executable: &Path, database: &Path) -> bool {
    app_executable.parent() == Some(Path::new("/usr/bin"))
        && std::fs::read_dir(database).is_ok_and(|packages| {
            packages
                .flatten()
                .any(|p| p.file_name().to_string_lossy().starts_with("katlendar-"))
        })
}

/// Build the platform-specific config file path for an MCP client.
pub fn mcp_config_path(client: McpClient) -> Option<PathBuf> {
    let home = home()?;
    Some(match client {
        McpClient::ClaudeCode => home.join(".claude.json"),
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
        McpClient::Cursor => home.join(".cursor/mcp.json"),
        // Antigravity reads its global servers from ~/.gemini/config
        McpClient::GoogleAntigravity => home.join(".gemini/config/mcp_config.json"),
        McpClient::Hermes => home.join(".hermes/config.yaml"),
    })
}

/// Return a complete snippet to merge into the client's MCP configuration.
pub fn mcp_config_snippet(client: McpClient) -> Option<McpConfigSnippet> {
    let command = mcp_executable()?;
    let config_path = mcp_config_path(client)?;
    let args = Vec::new();
    let command_string = command.to_string_lossy();
    let snippet = match client {
        McpClient::ClaudeCode => format!(
            "claude mcp add --scope user katlendar -- {}",
            shell_word(&command_string)
        ),
        McpClient::Codex => format!(
            "[mcp_servers.katlendar]\ncommand = {}\nargs = []",
            toml_string(&command_string)
        ),
        McpClient::Hermes => {
            // a JSON string is a valid double-quoted YAML scalar
            let command =
                serde_json::to_string(command.as_os_str().to_string_lossy().as_ref()).ok()?;
            format!("mcp_servers:\n  katlendar:\n    command: {command}\n    args: []")
        }
        McpClient::ClaudeDesktop | McpClient::Cursor | McpClient::GoogleAntigravity => {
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

/// A path as one word of a shell command, quoted when it has to be.
fn shell_word(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || "/\\._-:".contains(c))
    {
        value.to_string()
    } else {
        format!("\"{}\"", value.replace('"', "\\\""))
    }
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

/// The same for what can be fetched again: `$XDG_CACHE_HOME`, else ~/.cache
/// on Linux, %LOCALAPPDATA% on Windows and ~/Library/Caches on macOS.
pub fn cache_base() -> Option<PathBuf> {
    cache_base_on(
        std::env::consts::OS,
        |k| std::env::var_os(k).map(PathBuf::from),
        home(),
    )
}

fn cache_base_on(
    os: &str,
    var: impl Fn(&str) -> Option<PathBuf>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    var("XDG_CACHE_HOME").or_else(|| match os {
        "windows" => var("LOCALAPPDATA"),
        "macos" => home.map(|h| h.join("Library/Caches")),
        _ => home.map(|h| h.join(".cache")),
    })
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
pub(crate) fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
pub(crate) fn home() -> Option<PathBuf> {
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
    fn each_system_has_its_cache_folder() {
        let on = |os, set: &str| {
            cache_base_on(
                os,
                |k| (k == set).then(|| PathBuf::from("/set")),
                Some("/home/me".into()),
            )
        };
        assert_eq!(on("linux", ""), Some("/home/me/.cache".into()));
        assert_eq!(on("macos", ""), Some("/home/me/Library/Caches".into()));
        assert_eq!(on("windows", "LOCALAPPDATA"), Some("/set".into()));
        for os in ["linux", "macos", "windows"] {
            assert_eq!(on(os, "XDG_CACHE_HOME"), Some("/set".into()));
        }
    }

    #[test]
    fn a_web_address_reaches_the_opener_whole() {
        let url = "https://katlendar.date/issues/new#title=A%20b&body=1%0A2%23%26";
        let cmd = opener(url);
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(*args.last().unwrap(), url);
        let before = if cfg!(windows) { 1 } else { 0 };
        assert_eq!(args.len(), before + 1, "in one piece");
    }

    #[test]
    fn a_copy_is_from_pacman_when_it_has_the_package_and_the_place() {
        let root = tempfile_dir("pacman");
        let database = root.join("local");
        fs::create_dir_all(database.join("vim-9.1-1")).unwrap();
        let installed = Path::new("/usr/bin/katlendar");
        assert!(!from_pacman_at(installed, &database), "a .deb or a copy");
        fs::create_dir_all(database.join("katlendar-0.1.0beta.12-1")).unwrap();
        assert!(from_pacman_at(installed, &database));
        let unpacked = Path::new("/home/a/Downloads/katlendar/katlendar");
        assert!(!from_pacman_at(unpacked, &database), "a tarball beside it");
        assert!(!from_pacman_at(installed, &root.join("none")));
    }

    #[test]
    fn finds_mcp_beside_release_or_debug_binary() {
        let root = tempfile_dir("mcp-path");
        let debug = root.join("debug");
        fs::create_dir_all(debug.join("deps")).unwrap();
        let mcp = debug.join(MCP_EXECUTABLE_NAME);
        fs::write(&mcp, b"test").unwrap();

        // a test executable in target/debug/deps
        let found = mcp_executable_from(&debug.join("deps/katlendar")).unwrap();
        assert_eq!(found, mcp);
        // the app itself in target/debug
        assert_eq!(mcp_executable_from(&debug.join("katlendar")).unwrap(), mcp);
        let _ = fs::remove_dir_all(root);
    }

    /// /usr/bin, an unpacked tarball or zip, and Katlendar.app/Contents/MacOS
    /// all keep the server beside the app; one in the folder above is not it.
    #[test]
    fn packaged_layouts_use_the_sibling() {
        let root = tempfile_dir("mcp-packaged");
        for dir in [
            "usr/bin",
            "Downloads/katlendar-1.0-linux-x86_64",
            "Katlendar.app/Contents/MacOS",
        ] {
            let dir = root.join(dir);
            fs::create_dir_all(&dir).unwrap();
            let stray = dir.parent().unwrap().join(MCP_EXECUTABLE_NAME);
            fs::write(&stray, b"older copy").unwrap();
            let app = dir.join("katlendar");

            // not installed yet: the sibling path, not the stray one above
            assert_eq!(
                mcp_executable_from(&app).unwrap(),
                dir.join(MCP_EXECUTABLE_NAME)
            );

            let mcp = dir.join(MCP_EXECUTABLE_NAME);
            fs::write(&mcp, b"test").unwrap();
            assert_eq!(mcp_executable_from(&app).unwrap(), mcp);
        }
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
        for client in [McpClient::Cursor, McpClient::GoogleAntigravity] {
            let same: serde_json::Value =
                serde_json::from_str(&mcp_config_snippet(client).unwrap().snippet).unwrap();
            assert_eq!(same, value);
        }

        let yaml = mcp_config_snippet(McpClient::Hermes).unwrap();
        assert!(yaml
            .snippet
            .starts_with("mcp_servers:\n  katlendar:\n    command: \""));
        assert!(yaml.snippet.ends_with("\n    args: []"));
        assert!(!json.snippet.contains("secret"));
        assert!(!toml.snippet.contains("secret"));
    }

    #[test]
    fn client_names_and_config_paths_are_stable() {
        assert_eq!(McpClient::ALL.len(), 6);
        assert_eq!(
            shell_word("/usr/bin/katlendar-mcp"),
            "/usr/bin/katlendar-mcp"
        );
        assert_eq!(
            shell_word("C:\\Program Files\\katlendar-mcp.exe"),
            "\"C:\\Program Files\\katlendar-mcp.exe\""
        );
        let code = mcp_config_snippet(McpClient::ClaudeCode).unwrap();
        assert!(code
            .snippet
            .starts_with("claude mcp add --scope user katlendar -- "));
        assert!(McpClient::ClaudeCode.is_command());
        assert_eq!(McpClient::ClaudeDesktop.display_name(), "Claude Desktop");
        assert!(mcp_config_path(McpClient::ClaudeDesktop)
            .unwrap()
            .ends_with("Claude/claude_desktop_config.json"));
        assert!(mcp_config_path(McpClient::Codex)
            .unwrap()
            .ends_with(".codex/config.toml"));
        assert!(mcp_config_path(McpClient::GoogleAntigravity)
            .unwrap()
            .ends_with(".gemini/config/mcp_config.json"));
        assert!(mcp_config_path(McpClient::Cursor)
            .unwrap()
            .ends_with(".cursor/mcp.json"));
        assert!(mcp_config_path(McpClient::Hermes)
            .unwrap()
            .ends_with(".hermes/config.yaml"));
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
    if let Err(e) = opener(url).spawn() {
        eprintln!("could not open {url}: {e}");
    }
}

/// The system's command that opens `url`, which goes to it whole: no shell
/// reads its `&`, `%` or `#`.
fn opener(url: &str) -> std::process::Command {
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
    cmd.arg(url);
    cmd
}
