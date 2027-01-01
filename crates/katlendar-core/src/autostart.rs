//! Starting Katlendar when the person logs in, without a window: an entry
//! in the place each system has for it. Linux has a file in
//! `~/.config/autostart`, Windows a value under the person's `Run` key, and
//! macOS a launch agent.
//!
//! Full desktops read the Linux file, but window managers such as Hyprland
//! don't. Those that tell systemd of their session (Hyprland from 0.57,
//! niri, anything under UWSM) start a user unit instead, so there is one
//! beside the file. The file stays the setting: the unit runs `--login`,
//! which ends at once when the file is gone or switched off.
//!
//! The entry is the setting: nothing about it is kept in `config.json`, so
//! what the system's own settings say and what Katlendar shows agree.
//! `id` names the entry, so a debug build has one of its own.

use std::io;
use std::path::PathBuf;

/// The option that starts Katlendar in the tray, without its window.
pub const HIDDEN: &str = "--hidden";

/// What the systemd unit runs: `HIDDEN`, as long as the entry is on.
pub const AT_LOGIN: &str = "--login";

/// How a copy started by the unit ends to be started again: the session has
/// not handed its display to systemd yet, and only a new start would see it.
pub const TRY_AGAIN: i32 = 75;

/// Whether Katlendar starts at login.
pub fn is_on(id: &str) -> bool {
    system::read(id).is_some_and(|e| e.on)
}

/// Has the program that runs now start at login, or not any more.
pub fn set(id: &str, on: bool) -> io::Result<()> {
    if on {
        let program = program()?;
        system::write(id, &system::entry(id, &program)?)?;
        unit::write(id, &program)
    } else {
        system::remove(id)?;
        unit::remove(id)
    }
}

/// Points the entry, when it is on, at the program that runs now: an update
/// unpacked into a new folder would otherwise leave the old one starting.
pub fn refresh(id: &str) -> io::Result<()> {
    let Some(now) = system::read(id).filter(|e| e.on) else {
        return Ok(());
    };
    let program = program()?;
    let want = system::entry(id, &program)?;
    if now.text != want {
        system::write(id, &want)?;
    }
    if !unit::is_current(id, &program) {
        unit::write(id, &program)?;
    }
    Ok(())
}

/// Whether neither the file nor the unit may be started here: a window
/// manager that doesn't tell systemd of its session, such as plain Sway.
pub fn may_be_ignored() -> bool {
    // asked with every frame, and it holds for the whole session
    static IGNORED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(not(any(windows, target_os = "macos")))
        && *IGNORED.get_or_init(|| {
            !reads_entries(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
                && !unit::session_is_known()
        })
}

/// Whether one of the desktops in `XDG_CURRENT_DESKTOP` is known to start
/// what is in the autostart folder.
fn reads_entries(desktops: &str) -> bool {
    const KNOWN: [&str; 15] = [
        "gnome",
        "kde",
        "xfce",
        "lxqt",
        "lxde",
        "mate",
        "cinnamon",
        "x-cinnamon",
        "budgie",
        "pantheon",
        "unity",
        "cosmic",
        "deepin",
        "dde",
        "enlightenment",
    ];
    desktops
        .split(':')
        .any(|d| KNOWN.contains(&d.to_ascii_lowercase().as_str()))
}

/// What a person can have their window manager run at the start instead.
pub fn command() -> Option<String> {
    let program = program().ok()?;
    Some(format!(
        "{} {HIDDEN}",
        crate::platform::shell_word(&program)
    ))
}

fn program() -> io::Result<String> {
    let path: PathBuf = std::env::current_exe()?;
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::other("the program's path is not valid text"))?;
    // what Linux says of a program that was replaced while it runs
    Ok(path.strip_suffix(" (deleted)").unwrap_or(path).to_string())
}

/// An entry as it was found.
struct Found {
    text: String,
    /// false when it is there but switched off in the system's settings
    on: bool,
}

/// Linux and the BSDs: the desktop's autostart folder.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    fn file(id: &str) -> Option<PathBuf> {
        Some(
            crate::platform::config_base()?
                .join("autostart")
                .join(format!("{id}.desktop")),
        )
    }

    pub fn read(id: &str) -> Option<Found> {
        let text = std::fs::read_to_string(file(id)?).ok()?;
        let on = is_on(&text);
        Some(Found { text, on })
    }

    /// The two ways a desktop's settings switch an entry off.
    pub(super) fn is_on(text: &str) -> bool {
        !text.lines().any(|l| {
            l.split_once('=').is_some_and(|(k, v)| {
                matches!(
                    (k.trim(), v.trim()),
                    ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false")
                )
            })
        })
    }

    pub fn entry(_id: &str, program: &str) -> io::Result<String> {
        if program.contains('\n') {
            return Err(io::Error::other("the program's path has a line break"));
        }
        Ok(format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Katlendar\n\
             Comment=Starts Katlendar in the system tray\n\
             Exec={} {HIDDEN}\n\
             Icon=katlendar\n\
             Terminal=false\n",
            quoted(program)
        ))
    }

    /// A program's path as `Exec` takes it: in quotes, where four characters
    /// get a backslash; then, as in any value, each backslash is doubled. A
    /// percent sign is doubled too, or it would begin a field code.
    pub(super) fn quoted(path: &str) -> String {
        let mut out = String::from("\"");
        for c in path.chars() {
            match c {
                '\\' => out.push_str(r"\\\\"),
                '"' | '`' | '$' => {
                    out.push_str(r"\\");
                    out.push(c);
                }
                '%' => out.push_str("%%"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    pub fn write(id: &str, entry: &str) -> io::Result<()> {
        write_file(file(id), entry)
    }

    pub fn remove(id: &str) -> io::Result<()> {
        remove_file(file(id))
    }
}

/// Linux: the systemd user unit, for sessions where nothing reads the file.
#[cfg(not(any(windows, target_os = "macos")))]
mod unit {
    use super::*;
    use std::process::{Command, Stdio};

    /// What every graphical session that systemd knows of brings up.
    const SESSION: &str = "graphical-session.target";

    fn folder() -> Option<PathBuf> {
        Some(crate::platform::config_base()?.join("systemd/user"))
    }

    fn name(id: &str) -> String {
        format!("{id}-autostart.service")
    }

    /// The link that has the session start the unit, as `systemctl enable`
    /// makes it.
    fn link(id: &str) -> Option<PathBuf> {
        Some(folder()?.join(format!("{SESSION}.wants")).join(name(id)))
    }

    pub(super) fn text(program: &str) -> String {
        // KillMode: a browser opened from Katlendar outlives it
        format!(
            "[Unit]\n\
             Description=Starts Katlendar in the system tray\n\
             PartOf={SESSION}\n\
             After={SESSION}\n\
             StartLimitIntervalSec=60\n\
             StartLimitBurst=20\n\
             \n\
             [Service]\n\
             ExecStart={} {AT_LOGIN}\n\
             RestartForceExitStatus={TRY_AGAIN}\n\
             RestartSec=1\n\
             KillMode=process\n\
             Slice=app.slice\n\
             \n\
             [Install]\n\
             WantedBy={SESSION}\n",
            quoted(program)
        )
    }

    /// A program's path as `ExecStart` takes it. A percent sign is doubled,
    /// or it would begin a specifier; a dollar sign means nothing in it.
    fn quoted(path: &str) -> String {
        let path = path
            .replace('\\', r"\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
        format!("\"{path}\"")
    }

    pub fn is_current(id: &str, program: &str) -> bool {
        let found = folder().and_then(|f| std::fs::read_to_string(f.join(name(id))).ok());
        found.is_some_and(|t| t == text(program))
            && link(id).is_some_and(|l| l.symlink_metadata().is_ok())
    }

    pub fn write(id: &str, program: &str) -> io::Result<()> {
        write_file(folder().map(|f| f.join(name(id))), &text(program))?;
        let link = link(id).ok_or_else(|| io::Error::other("there is no home folder"))?;
        if let Some(dir) = link.parent() {
            std::fs::create_dir_all(dir)?;
        }
        remove_file(Some(link.clone()))?;
        std::os::unix::fs::symlink(format!("../{}", name(id)), link)?;
        reload();
        Ok(())
    }

    pub fn remove(id: &str) -> io::Result<()> {
        if link(id).is_none_or(|l| l.symlink_metadata().is_err())
            && folder().is_none_or(|f| !f.join(name(id)).exists())
        {
            return Ok(());
        }
        remove_file(link(id))?;
        remove_file(folder().map(|f| f.join(name(id))))?;
        reload();
        Ok(())
    }

    /// The person's systemd may live on after they log out, and then reads
    /// the units again only when told to. Without systemd nothing happens.
    fn reload() {
        crate::worker::spawn("autostart", || {
            let _ = systemctl(&["daemon-reload"]);
        });
    }

    pub fn session_is_known() -> bool {
        systemctl(&["is-active", "--quiet", SESSION]).is_ok_and(|s| s.success())
    }

    fn systemctl(args: &[&str]) -> io::Result<std::process::ExitStatus> {
        Command::new("systemctl")
            .arg("--user")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    }
}

/// Windows and macOS start their entry by themselves.
#[cfg(any(windows, target_os = "macos"))]
mod unit {
    use super::io;

    pub fn is_current(_id: &str, _program: &str) -> bool {
        true
    }

    pub fn write(_id: &str, _program: &str) -> io::Result<()> {
        Ok(())
    }

    pub fn remove(_id: &str) -> io::Result<()> {
        Ok(())
    }

    pub fn session_is_known() -> bool {
        true
    }
}

/// macOS: a launch agent, which needs no signed app as `SMAppService` does.
#[cfg(target_os = "macos")]
mod system {
    use super::*;

    fn label(id: &str) -> String {
        format!("io.github.kud3n013.{id}")
    }

    fn file(id: &str) -> Option<PathBuf> {
        Some(
            crate::platform::home()?
                .join("Library/LaunchAgents")
                .join(format!("{}.plist", label(id))),
        )
    }

    pub fn read(id: &str) -> Option<Found> {
        let text = std::fs::read_to_string(file(id)?).ok()?;
        Some(Found { text, on: true })
    }

    pub fn entry(id: &str, program: &str) -> io::Result<String> {
        // opened straight from where it was downloaded, macOS runs a copy
        // at a path that is gone by the next login
        if program.contains("/AppTranslocation/") {
            return Err(io::Error::other(crate::tr(
                "move Katlendar to the Applications folder first",
            )));
        }
        let program = program
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        Ok(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{}</string>
  <key>ProgramArguments</key>
  <array><string>{program}</string><string>{HIDDEN}</string></array>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#,
            label(id)
        ))
    }

    pub fn write(id: &str, entry: &str) -> io::Result<()> {
        write_file(file(id), entry)
    }

    pub fn remove(id: &str) -> io::Result<()> {
        remove_file(file(id))
    }
}

/// Windows: a value under the person's own `Run` key. Task Manager and the
/// Settings app switch it off in a second place.
#[cfg(windows)]
mod system {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
        RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    /// UTF-16 with the zero at its end.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// A value's bytes, when it is there and of the `kind` asked for.
    fn value(key: &str, id: &str, kind: u32) -> Option<Vec<u8>> {
        let (key, name) = (wide(key), wide(id));
        // a command line is at most 32767 characters long
        let mut buf = vec![0u8; 65536];
        let mut len = buf.len() as u32;
        // SAFETY: both names end in a zero, and `len` is the buffer's length
        let res = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                kind,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if res != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(len as usize);
        Some(buf)
    }

    pub fn read(id: &str) -> Option<Found> {
        let units: Vec<u16> = value(RUN, id, RRF_RT_REG_SZ)?
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .take_while(|u| *u != 0)
            .collect();
        // the first byte is odd for one that is switched off
        let off = value(APPROVED, id, RRF_RT_REG_BINARY)
            .is_some_and(|b| b.first().is_some_and(|f| f % 2 == 1));
        Some(Found {
            text: String::from_utf16_lossy(&units),
            on: !off,
        })
    }

    pub fn entry(_id: &str, program: &str) -> io::Result<String> {
        // a path on Windows holds no quotes
        Ok(format!("\"{program}\" {HIDDEN}"))
    }

    pub fn write(id: &str, entry: &str) -> io::Result<()> {
        let (key, name, text) = (wide(RUN), wide(id), wide(entry));
        // SAFETY: the strings live through the call and end in a zero, and
        // the length is that of the last one in bytes
        let res = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                text.as_ptr().cast(),
                (text.len() * 2) as u32,
            )
        };
        said(res)?;
        // one switched off in Task Manager would stay off
        delete(APPROVED, id)
    }

    pub fn remove(id: &str) -> io::Result<()> {
        delete(RUN, id)?;
        delete(APPROVED, id)
    }

    fn delete(key: &str, id: &str) -> io::Result<()> {
        let (key, name) = (wide(key), wide(id));
        // SAFETY: both strings live through the call and end in a zero
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            res => said(res),
        }
    }

    fn said(res: u32) -> io::Result<()> {
        if res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(res as i32))
        }
    }
}

#[cfg(not(windows))]
fn write_file(file: Option<PathBuf>, text: &str) -> io::Result<()> {
    let file = file.ok_or_else(|| io::Error::other("there is no home folder"))?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}

#[cfg(not(windows))]
fn remove_file(file: Option<PathBuf>) -> io::Result<()> {
    match file.map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_written_as_a_desktop_entry_takes_it() {
        let exec = |p| {
            let text = system::entry("x", p).unwrap();
            let line = text.lines().find(|l| l.starts_with("Exec=")).unwrap();
            line.to_string()
        };
        assert_eq!(
            exec("/usr/bin/katlendar"),
            r#"Exec="/usr/bin/katlendar" --hidden"#
        );
        assert_eq!(
            exec("/my apps/50%/a$b/katlendar"),
            r#"Exec="/my apps/50%%/a\\$b/katlendar" --hidden"#
        );
        assert_eq!(system::quoted(r#"a\b"c"#), r#""a\\\\b\\"c""#);
        assert!(system::entry("x", "/a\nExec=evil").is_err());
    }

    #[test]
    fn an_entry_switched_off_by_the_desktop_is_off() {
        let text = system::entry("x", "/usr/bin/katlendar").unwrap();
        assert!(system::is_on(&text));
        assert!(!system::is_on(&format!("{text}Hidden=true\n")));
        assert!(!system::is_on(&format!(
            "{text}X-GNOME-Autostart-enabled=false\n"
        )));
        assert!(system::is_on(&format!(
            "{text}X-GNOME-Autostart-enabled=true\n"
        )));
    }

    #[test]
    fn the_unit_runs_the_program_with_the_session() {
        let text = unit::text(r#"/my apps/50%/a$b"c\katlendar"#);
        assert!(text.contains(r#"ExecStart="/my apps/50%%/a$b\"c\\katlendar" --login"#));
        assert!(text.contains("\nWantedBy=graphical-session.target\n"));
        assert!(text.contains(&format!("\nRestartForceExitStatus={TRY_AGAIN}\n")));
    }

    #[test]
    fn known_desktops_read_the_entry() {
        assert!(reads_entries("KDE"));
        assert!(reads_entries("ubuntu:GNOME"));
        assert!(!reads_entries("Hyprland"));
        assert!(!reads_entries(""));
    }
}
