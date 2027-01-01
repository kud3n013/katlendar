# System notifications for katlendar

> A dated note, gathered 2026-12-25: its file paths, and what it says is built or not, are from that time.

Research notes, gathered 2026-12-25. Scope: what the notification services of Linux desktops,
Windows and macOS can do for a program that reminds of events and tasks, how calendar services keep
the reminders set on an event, and what katlendar does with both.

Citation conventions used below:

- A bare link after a claim is the **primary source** (a specification, vendor docs or the
  program's own source) and was read for this note.
- **(tested)** means it was tried with katlendar on Linux.
- **(unverified)** means no primary source was found, or the behaviour was not tried.

---

## 1. TL;DR

- **All three systems show a title, a text and buttons, and tell a running program what was
  pressed.** None of them needs a server or a background service of our own.
- **Buttons can't be counted on under Linux.** A server may take them and show none. A click on the
  notification then opens katlendar at the event or the task; only snoozing is missing there.
- **Do not disturb is respected by leaving the notification ordinary.** Every system has a way for
  urgent ones to break through; katlendar uses none of them.
- **Katlendar has to run** for a reminder to come. It may be closed to the tray.
- **Reminders set in Google, Microsoft 365, CalDAV and Proton are read and never written.**

## 2. Linux and the BSDs

The interface is `org.freedesktop.Notifications` on the session bus:
https://specifications.freedesktop.org/notification-spec/latest-single/

- Everything beyond a title is optional. `GetCapabilities` says whether a server takes `actions`,
  a `body`, and markup in the body (`body-markup`), in which case `&` and `<` must be escaped.
- An action is a key and a label. The key `default` stands for a click on the notification itself.
- `ActivationToken` comes just before `ActionInvoked` and carries the leave a Wayland compositor
  wants to see before it lets a window take the front.
- Urgency is low, normal or critical.

| Server | Takes buttons | Shows them | Sends an activation token | Source |
|---|---|---|---|---|
| GNOME Shell | yes | yes | yes | [notificationDaemon.js](https://github.com/GNOME/gnome-shell/blob/main/js/ui/notificationDaemon.js) |
| KDE Plasma | yes | yes | yes | [server_p.cpp](https://github.com/KDE/plasma-workspace/blob/master/libnotificationmanager/server_p.cpp) |
| SwayNotificationCenter | yes | yes | not looked into | [notiDaemon.vala](https://github.com/ErikReider/SwayNotificationCenter/blob/main/src/notiDaemon/notiDaemon.vala) |
| dunst | yes | no: a middle click runs one, or opens a menu | probably | [dunst(5)](https://github.com/dunst-project/dunst/blob/master/docs/dunst.5.pod), [dbus.c](https://github.com/dunst-project/dunst/blob/master/src/dbus.c) |
| mako | yes | no: a click runs `default`, `makoctl` the others | yes | [mako(5)](https://github.com/emersion/mako/blob/master/doc/mako.5.scd), [xdg.c](https://github.com/emersion/mako/blob/master/dbus/xdg.c) |
| xfce4-notifyd, notify-osd | (unverified) | (unverified) | (unverified) | |

- GNOME takes a program's notifications away when its connection to the bus ends, so the connection
  is kept open. It ignores the time a program asks for, and finds the program's settings by the
  `desktop-entry` hint.
- GNOME and KDE hold ordinary notifications back in Do not disturb, and let critical ones through.
  For KDE this was read from its defaults, not tried.
- What a lock screen shows is the desktop's own setting (GNOME's and KDE's defaults: unverified).

## 3. Windows

- A toast belongs to an app id. A program without an installer can write one under
  `HKCU\Software\Classes\AppUserModelId\<id>`, with `DisplayName` and `IconUri`. Microsoft's pages
  describe the id for packaged and installed programs; that the registry key alone is enough is
  shown by the example of
  [tauri-winrt-notification](https://github.com/tauri-apps/winrt-notification), not by Microsoft
  (unverified on a machine).
- Up to five buttons:
  https://learn.microsoft.com/en-us/uwp/schemas/tiles/toastschema/element-action
- `ToastNotifier.Setting` says when the person or their organization has switched them off:
  https://learn.microsoft.com/en-us/uwp/api/windows.ui.notifications.toastnotifier.setting
- `scenario="reminder"` keeps a toast on the screen until it is answered, and `urgent` breaks through
  Do not disturb: https://learn.microsoft.com/en-us/uwp/schemas/tiles/toastschema/element-toast
  Katlendar uses neither.
- A program run as administrator can't send any (from the pages on other frameworks:
  https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/app-notifications-other-frameworks).
- While the program runs, a press arrives as the toast's `Activated` event (unverified on a machine).
  After it has quit, nothing would; so toasts are taken back on quitting.

## 4. macOS

- `UNUserNotificationCenter` is the way in, and works only for a program in an app bundle:
  https://developer.apple.com/documentation/usernotifications/unusernotificationcenter
- The person is asked once for leave. Asking again answers at once with what they chose:
  https://developer.apple.com/documentation/usernotifications/asking-permission-to-use-notifications
- Buttons are declared beforehand as a category:
  https://developer.apple.com/documentation/usernotifications/declaring-your-actionable-notification-types
- Without a delegate that says otherwise, nothing is shown while the program is in front:
  https://developer.apple.com/documentation/usernotifications/unusernotificationcenterdelegate
- Whether buttons show at once or on hover follows the person's choice of banner or alert.
- That an app signed ad hoc, as katlendar's is, is given leave like any other: (unverified).

## 5. Reminders set on events

| Service | Where | Katlendar reads |
|---|---|---|
| CalDAV, iCalendar links, Google | `VALARM` ([RFC 5545, 3.6.6](https://datatracker.ietf.org/doc/html/rfc5545#section-3.6.6)) | what shows or sounds; not the ones by e-mail, nor Google's `ACTION:NONE` |
| Microsoft 365 | `isReminderOn`, `reminderMinutesBeforeStart` ([event](https://learn.microsoft.com/en-us/graph/api/resources/event)) | one lead time |
| Proton | `Notifications` on the event, else the calendar's defaults ([WebClients](https://github.com/ProtonMail/WebClients)) | the device's; not the ones by e-mail |

Calendars synced before this was there are read whole once more, so their reminders come along.

## 6. What katlendar does

- **What is due** is worked out in the core, from the data, the time and `reminders.json`, which
  remembers what was shown. It is written before a notification goes out, so a restart repeats none.
- **Where buttons are missing**, a click opens katlendar with the event's or the task's card.
  Where nothing on a desktop shows notifications, Settings › Notifications says so.
- **Missed ones** come only while they still matter: an event that isn't over, a day that is still
  today. More than three at once become one.
- **On quitting**, what still shows is taken back, as its buttons would do nothing any more.
- **Starting at login** is a switch in Settings › General. It writes an autostart file, a `Run` value
  or a launch agent (`SMAppService` wants a signed app), which runs `katlendar --hidden`. Hyprland, niri and
  other window managers don't read autostart files, so on Linux a systemd user unit, tied to
  `graphical-session.target`, stands beside it. Plain Sway, and Hyprland before 0.57 without UWSM,
  start neither; there the page shows a command for the window manager.

### Why not a ready-made crate

[notify-rust](https://github.com/hoodie/notify-rust) covers all three. Under Linux it blocks a thread
for each notification and does not hand over the activation token, without which Wayland won't bring
the window up, and it would add a second version of zbus. The three small files in `src/notify/`
speak to the systems through crates that were in the tree already, but for one on macOS.

### Tried on Linux (tested)

On a private session bus with a stand-in server and tray, with made-up events: shown on the minute
while closed to the tray; snoozed, ticked off and opened from the notification; taken back when the
event was deleted and on quitting; not repeated after a crash; a snooze kept over a restart; no
buttons sent to a server that takes none; names left out; no server at all.

With KDE Plasma 6.8's own notification service, off screen: shown with icon and all three buttons.
Quickshell 1.2 took one without a complaint.
