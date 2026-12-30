//! Settings › Calendars: accounts, feeds and signing in.

use super::*;
use crate::syncing::GitHubStep;
use crate::views::Menu;
use eframe::egui::{Rect, Vec2};

/// The kinds of calendar and task service that can be connected, by their
/// `App::sub_kind`. All but the first are named as `Account::service` does.
pub(super) const KINDS: [(u8, &str); 10] = [
    (1, later("Calendar feed")),
    (2, "CalDAV"),
    (3, "Nextcloud"),
    (4, "Google"),
    (5, "Microsoft"),
    (6, "Proton"),
    (7, "Todoist"),
    (8, "ClickUp"),
    (10, "GitHub"),
    (9, "Obsidian"),
];

/// `all` in `n` lines, none more than one longer than another.
fn shared_lines(all: &[f32], n: usize) -> Vec<&[f32]> {
    let (each, longer) = (all.len() / n, all.len() % n);
    let mut rest = all;
    (0..n)
        .map(|i| {
            let (line, after) = rest.split_at(each + usize::from(i < longer));
            rest = after;
            line
        })
        .collect()
}

impl App {
    pub(super) fn page_calendars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if finding(ui) {
            let names: Vec<&str> = self
                .data
                .calendars
                .iter()
                .filter(|c| c.url.is_some())
                .map(|c| c.name.as_str())
                .collect();
            let words = [
                &[
                    "integration",
                    "subscription",
                    "link",
                    "url",
                    "ics",
                    "webcal",
                    "feed",
                    "proton",
                    "import",
                    "refresh",
                    "unsubscribe",
                    "account",
                    "caldav",
                    "nextcloud",
                    "fastmail",
                    "radicale",
                    "sync",
                    "password",
                    "keyring",
                    "sign in",
                    "server",
                    "google",
                    "gmail",
                    "oauth",
                    "client id",
                    "microsoft",
                    "outlook",
                    "office 365",
                    "entra",
                    "todoist",
                    "clickup",
                    "github",
                    "issues",
                    "pull requests",
                    "api token",
                    "obsidian",
                    "vault",
                    "notes",
                    "markdown",
                    "tasks",
                    "to-do",
                ][..],
                &names,
            ]
            .concat();
            page_result(
                ui,
                Page::Calendars,
                tr("Subscribe to a calendar"),
                tr("Bring other calendars in by their link, such as Proton Calendar"),
                &words,
            );
            return;
        }
        let (muted, border, side, text) = (
            self.pal.muted,
            self.pal.border,
            self.pal.side,
            self.pal.text,
        );
        page_top(
            ui,
            tr("Calendars"),
            tr("Bring calendars in from a link or from an account. Pick a kind to set it up."),
        );
        // one button per kind; the chosen one shows its form below
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(theme::space::ITEM, theme::space::ITEM);
            // each as wide as its name needs, and what is left of the row
            // shared out, so they fill one line where they fit; where they
            // don't, the lines share them evenly, none left on its own
            let font = FontId::proportional(theme::size::UI);
            let natural: Vec<f32> = KINDS
                .iter()
                .map(|(_, l)| {
                    ui.painter()
                        .layout_no_wrap(tr(l).to_string(), font.clone(), Color32::WHITE)
                        .size()
                        .x
                        + logos::SIZE
                        + ui.spacing().icon_spacing
                        + 2.0 * ui.spacing().button_padding.x
                })
                .collect();
            let room = ui.available_width();
            // what is left of a line of these, shared out among them, less
            // a point each that rounding to whole pixels may take
            let extra = |line: &[f32]| {
                let gaps = theme::space::ITEM * (line.len() - 1) as f32;
                ((room - gaps - line.iter().sum::<f32>()) / line.len() as f32 - 1.0).floor()
            };
            let lines = (1..=KINDS.len())
                .map(|n| shared_lines(&natural, n))
                .find(|lines| lines.iter().all(|line| extra(line) >= 0.0))
                .unwrap_or_else(|| shared_lines(&natural, KINDS.len()));
            let mut starts = vec![];
            let mut widths = vec![];
            for line in lines {
                starts.push(widths.len());
                let more = extra(line).max(0.0);
                widths.extend(line.iter().map(|w| w + more));
            }
            for (i, ((kind, label), width)) in KINDS.into_iter().zip(widths).enumerate() {
                if i > 0 && starts.contains(&i) {
                    ui.end_row();
                }
                let on = self.sub_kind == kind;
                let fill = mix(side, text, if on { 0.2 } else { 0.09 });
                let logo = egui::Atom::paint(Vec2::splat(logos::SIZE), move |ui, args| {
                    logos::paint(ui, args.rect, label, fill, muted)
                });
                let name = RichText::new(tr(label)).size(theme::size::UI);
                let b = egui::Button::new((logo, name))
                    .min_size(vec2(width, 48.0))
                    .corner_radius(theme::radius::CONTROL)
                    .fill(fill)
                    .stroke(Stroke::new(
                        theme::stroke::HAIR,
                        if on {
                            self.pal.accent
                        } else {
                            Color32::TRANSPARENT
                        },
                    ));
                if ui.add(b).clicked() {
                    self.sub_kind = if on { 0 } else { kind };
                    self.acct_error = None;
                }
            }
        });
        if self.sub_kind != 0 {
            ui.add_space(theme::space::INSET);
            egui::Frame::new().fill(mix(side, text, 0.04)).stroke(Stroke::new(theme::stroke::HAIR, border)).corner_radius(theme::radius::BLOCK).inner_margin(Margin::same(16)).show(ui, |ui| {
                let help = |ui: &mut egui::Ui, t: &str| {
                    ui.add(egui::Label::new(RichText::new(t).size(theme::size::LABEL).color(muted)).wrap());
                    ui.add_space(theme::space::SNUG);
                };
                let field = |ui: &mut egui::Ui, value: &mut String, hint: &str, secret: bool| {
                    let r = ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text(hint)
                            .password(secret)
                            .font(FontId::proportional(theme::size::UI))
                            .margin(Margin::symmetric(10, 8))
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(theme::space::TIGHT);
                    r
                };
                let go = |ui: &mut egui::Ui, label: &str, enabled: bool| {
                    ui.add_space(theme::space::HAIR);
                    ui.add_enabled(enabled, controls::button(ui, Btn::Primary, label)).clicked()
                };
                let waiting = self.nextcloud_wait.is_some();
                let both_ways = tr("Its calendars come in and stay in step both ways: what you change here is sent to the server. Repeating events can’t be changed here yet.");
                match self.sub_kind {
                    1 => {
                        // one field takes every kind of link: plain .ics feeds, webcal,
                        // and shared links from Proton, Google, Outlook or iCloud
                        help(ui, tr("Paste the calendar’s link: an https://, http:// or webcal:// address, such as a .ics feed or a shared link from Proton, Google, Outlook or iCloud. A calendar brought in by its link is read-only. For Proton Calendar, open Settings > Calendars, pick the calendar, choose “Share with anyone” and copy the link."));
                        let r = field(ui, &mut self.sub_url, "https://…/calendar.ics  or  webcal://…", false);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ics::normalize_url(&self.sub_url).ok().as_deref().map(ics::is_proton).unwrap_or(false) {
                            ui.horizontal(|ui| ok_status(ui, tr("Proton Calendar link recognised"), theme::size::LABEL, muted));
                        }
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.sub_name).hint_text(tr("Name (optional)")).font(FontId::proportional(theme::size::UI)).margin(Margin::symmetric(10, 8)).desired_width(260.0));
                            let b = controls::button(ui, Btn::Primary, tr("Subscribe"));
                            if ui.add(b).clicked() || enter {
                                let count = self.data.calendars.len();
                                self.subscribe(ctx);
                                if self.data.calendars.len() > count {
                                    self.sub_kind = 0;
                                }
                            }
                        });
                    }
                    2 => {
                        help(ui, &trf("Sign in to a calendar server that speaks CalDAV, such as Fastmail, Radicale or Baïkal. {}", &[&both_ways]));
                        field(ui, &mut self.acct_server, tr("Server address, such as https://cloud.example.org"), false);
                        field(ui, &mut self.acct_user, tr("User name"), false);
                        let r = field(ui, &mut self.acct_pass, tr("App password"), true);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        help(ui, tr("Make an app password in the server’s security settings and use it here, not your main password. It is kept in your desktop’s keyring, never in Katlendar’s files."));
                        let connecting = self.data.accounts.iter().any(|a| a.home.is_none() && self.sync.syncing.contains(&a.id));
                        ui.horizontal(|ui| {
                            if (go(ui, tr("Connect"), !connecting) || enter) && !connecting {
                                self.connect_account(ctx);
                            }
                            if connecting {
                                ui.spinner();
                                ui.label(RichText::new(tr("Connecting…")).size(theme::size::UI).color(muted));
                            }
                        });
                    }
                    3 => {
                        help(ui, &trf("Only the server’s address is needed. Nextcloud’s own sign-in page opens in your browser and hands Katlendar an app password of its own, which goes into your desktop’s keyring. {}", &[&both_ways]));
                        field(ui, &mut self.acct_server, tr("Server address, such as https://cloud.example.org"), false);
                        if go(ui, tr("Sign in with Nextcloud…"), !waiting) {
                            self.connect_nextcloud(ctx);
                        }
                    }
                    4 => {
                        let builtin = !crate::sync::google::CLIENT_ID.is_empty();
                        let guide = crate::guide::url(crate::guide::page::GOOGLE, if builtin { "Use your own app registration" } else { "" });
                        let clients = "https://console.cloud.google.com/auth/clients";
                        let own = |ui: &mut egui::Ui, id: &mut String, secret: &mut String| {
                            field(ui, id, tr("Client ID, ending in .apps.googleusercontent.com"), false);
                            // the client file Google offers for download fills both fields
                            if id.trim_start().starts_with('{') {
                                if let Some((i, s)) = crate::sync::google::from_client_json(id) {
                                    *id = i;
                                    *secret = s;
                                }
                            }
                            field(ui, secret, tr("Client secret"), true);
                        };
                        if !builtin {
                            help(ui, tr("Katlendar has no registration of its own with Google, so you bring one: in the Google Cloud console, make a project, switch on the CalDAV API, set up the sign-in screen, choose Publish app under Audience, and make an OAuth client ID of the type “Desktop app”. Paste its client ID and client secret here, or the whole JSON file it lets you download. Google then says the app isn’t verified, because it hasn’t reviewed a project you made yourself; go on through Advanced. A project left in Testing asks you to sign in again every 7 days."));
                            field(ui, &mut self.g_email, tr("Your Google address"), false);
                            setup_links(ui, &[(tr("Step-by-step guide"), &guide), (tr("Google Cloud console"), clients)]);
                            own(ui, &mut self.g_client_id, &mut self.g_secret);
                        } else {
                            help(ui, tr("For Gmail and Google Workspace accounts. Google’s sign-in page opens in your browser; Katlendar is asked only to read and change your calendars, and the sign-in goes into your desktop’s keyring. Changes go both ways."));
                            field(ui, &mut self.g_email, tr("Your Google address"), false);
                            egui::CollapsingHeader::new(RichText::new(tr("Use your own app registration")).size(theme::size::BODY).color(muted)).id_salt("g-own-app").show(ui, |ui| {
                                help(ui, tr("Only if your organisation allows no outside apps. Make an OAuth client in the Google Cloud console as the guide shows and paste its client ID and secret, or its downloaded JSON file; leave these empty to sign in as Katlendar."));
                                setup_links(ui, &[(tr("Step-by-step guide"), &guide), (tr("Google Cloud console"), clients)]);
                                own(ui, &mut self.g_client_id, &mut self.g_secret);
                            });
                        }
                        if go(ui, tr("Sign in with Google…"), !waiting) {
                            self.connect_google(ctx);
                        }
                    }
                    6 => {
                        help(ui, tr("Proton has no official way in for other calendar programs. Katlendar signs in the way Proton’s own apps do and decrypts your events on this computer. Your password is used once to sign in and is not kept; the keyring holds the session. Calendars of your own stay in step both ways; calendars shared with you, events with guests and repeating events can only be read. Proton may stop this from working at any time."));
                        field(ui, &mut self.pr_user, tr("Your Proton address or user name"), false);
                        field(ui, &mut self.pr_pass, tr("Password"), true);
                        field(ui, &mut self.pr_code, tr("Two-factor code, if you use one"), false);
                        field(ui, &mut self.pr_second, tr("Second (mailbox) password, if your account has one"), true);
                        if self.pr_busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new(tr("Signing in to Proton…")).size(theme::size::BODY).color(muted));
                            });
                        } else if go(ui, tr("Sign in to Proton"), true) {
                            self.connect_proton(ctx);
                        }
                    }
                    7 => {
                        help(ui, tr("Each Todoist project comes in as a task list, and stays in step both ways: tasks you add, change, finish or delete here are sent to Todoist."));
                        help(ui, tr("Paste your API token. In Todoist, open Settings > Integrations > Developer and copy it. It is kept in your desktop’s keyring, never in Katlendar’s files. Anyone with the token can read and change your tasks, so don’t share it."));
                        setup_links(ui, &[(tr("Open Todoist’s developer settings"), crate::sync::todoist::TOKEN_PAGE)]);
                        let r = field(ui, &mut self.acct_pass, tr("API token"), true);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let connecting = self.data.accounts.iter().any(|a| a.todoist && a.home.is_none() && self.sync.syncing.contains(&a.id));
                        ui.horizontal(|ui| {
                            if (go(ui, tr("Connect"), !connecting) || enter) && !connecting {
                                self.connect_todoist(ctx);
                            }
                            if connecting {
                                ui.spinner();
                                ui.label(RichText::new(tr("Connecting…")).size(theme::size::UI).color(muted));
                            }
                        });
                        ui.add_space(theme::space::TIGHT);
                        ui.label(RichText::new(tr("Katlendar is not created by, affiliated with, or supported by Todoist.")).size(theme::size::LABEL).color(muted));
                    }
                    8 => {
                        help(ui, tr("Each ClickUp List comes in as a task list, and stays in step both ways: tasks you add, change, finish or delete here are sent to ClickUp."));
                        help(ui, tr("Paste your personal API token. In ClickUp, open Settings > Apps, generate it under API Token and copy it; it starts with pk_. It is kept in your desktop’s keyring, never in Katlendar’s files. Anyone with the token can read and change your tasks, so don’t share it."));
                        setup_links(ui, &[(tr("Open ClickUp’s app settings"), crate::sync::clickup::TOKEN_PAGE)]);
                        let r = field(ui, &mut self.acct_pass, tr("API token"), true);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let connecting = self.data.accounts.iter().any(|a| a.clickup && a.home.is_none() && self.sync.syncing.contains(&a.id));
                        ui.horizontal(|ui| {
                            if (go(ui, tr("Connect"), !connecting) || enter) && !connecting {
                                self.connect_clickup(ctx);
                            }
                            if connecting {
                                ui.spinner();
                                ui.label(RichText::new(tr("Connecting…")).size(theme::size::UI).color(muted));
                            }
                        });
                        ui.add_space(theme::space::TIGHT);
                        ui.label(RichText::new(tr("Katlendar is not created by, affiliated with, or supported by ClickUp.")).size(theme::size::LABEL).color(muted));
                    }
                    9 => self.vault_form_ui(ui, ctx),
                    10 => {
                        use crate::sync::github;
                        let builtin = !github::CLIENT_ID.is_empty();
                        let syncing = |app: &App, fresh: bool| app.data.accounts.iter().any(|a| a.github && a.home.is_none() == fresh && app.sync.syncing.contains(&a.id));
                        help(ui, tr("The open issues and pull requests assigned to you come in as tasks, in a list called GitHub. So do pull requests that wait for your review, with the tag “review”, and your own pull requests when a reviewer asks for changes. A task is done once its issue is closed, its pull request is merged or closed, your review is sent, or you have asked for a new review of your changes. Nothing you do here changes anything on GitHub."));
                        let connected = self.data.accounts.iter().any(|a| a.github && a.home.is_some());
                        let guide = crate::guide::url(crate::guide::page::GITHUB, "");
                        help(ui, tr("What is in a milestone with a date is due that day, until you change the due date here."));
                        let token = |ui: &mut egui::Ui, app: &mut App| {
                            help(ui, tr("Paste a personal access token. A fine-grained one with read access to Issues and Pull requests is enough. It covers what one owner has, you or one organisation; the guide says what to do about others. It is kept in your desktop’s keyring, never in Katlendar’s files. Anyone with the token can read those issues, so don’t share it."));
                            if connected {
                                help(ui, tr("GitHub is connected. Paste a new token here when the old one runs out: your tasks stay as you planned them."));
                            }
                            setup_links(ui, &[
                                (tr("Make a token on GitHub"), github::TOKEN_PAGE),
                                (tr("Which token to make"), guide.as_str()),
                            ]);
                            let r = field(ui, &mut app.acct_pass, tr("Access token"), true);
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let connecting = syncing(app, true);
                            ui.horizontal(|ui| {
                                // one primary button in a form: signing in, where there is that
                                let kind = if builtin { Btn::Secondary } else { Btn::Primary };
                                let free = !connecting && !waiting;
                                let b = controls::button(ui, kind, tr("Connect"));
                                if (ui.add_enabled(free, b).clicked() || enter) && free {
                                    app.connect_github(ctx);
                                }
                                if connecting {
                                    ui.spinner();
                                    ui.label(RichText::new(tr("Connecting…")).size(theme::size::UI).color(muted));
                                }
                            });
                        };
                        if builtin {
                            help(ui, tr("GitHub’s page opens in your browser. You paste a short code there, which Katlendar copies for you, then choose the repositories it may see. It can only read their issues and pull requests, and the sign-in goes into your desktop’s keyring."));
                            if connected {
                                help(ui, tr("GitHub is connected. Signing in again keeps your tasks as you planned them, except those from repositories Katlendar may not see: they leave the list."));
                                setup_links(ui, &[(tr("Choose repositories on GitHub"), github::INSTALL_PAGE)]);
                            }
                            egui::CollapsingHeader::new(RichText::new(tr("Use a token instead")).size(theme::size::BODY).color(muted)).id_salt("gh-token").show(ui, |ui| token(ui, self));
                            if go(ui, tr("Sign in with GitHub…"), !waiting && !syncing(self, true)) {
                                self.sign_in_github(ctx);
                            }
                        } else {
                            token(ui, self);
                        }
                        ui.add_space(theme::space::TIGHT);
                        ui.label(RichText::new(tr("Katlendar is not created by, affiliated with, or supported by GitHub.")).size(theme::size::LABEL).color(muted));
                    }
                    _ => {
                        let builtin = !crate::sync::graph::CLIENT_ID.is_empty();
                        let guide = crate::guide::url(crate::guide::page::MICROSOFT, if builtin { "Use your own app registration" } else { "" });
                        let registrations = "https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade";
                        if !builtin {
                            help(ui, tr("For Microsoft 365 and Outlook.com. Katlendar has no registration of its own with Microsoft, so you bring one: in the Microsoft Entra admin center, register an app for accounts in any organisation and personal accounts, add the platform “Mobile and desktop applications” with the redirect address http://localhost, and allow the delegated Graph permission Calendars.ReadWrite. Paste its Application (client) ID here; there is no secret."));
                            field(ui, &mut self.ms_email, tr("Your Microsoft address"), false);
                            setup_links(ui, &[(tr("Step-by-step guide"), &guide), (tr("App registrations"), registrations)]);
                            field(ui, &mut self.ms_client_id, tr("Application (client) ID"), false);
                        } else {
                            help(ui, tr("For Microsoft 365 work and school accounts and for Outlook.com, Hotmail and Live. Microsoft’s sign-in page opens in your browser; Katlendar is asked only to read and change your calendars, and the sign-in goes into your desktop’s keyring. Changes go both ways."));
                            field(ui, &mut self.ms_email, tr("Your Microsoft address"), false);
                            egui::CollapsingHeader::new(RichText::new(tr("Use your own app registration")).size(theme::size::BODY).color(muted)).id_salt("ms-own-app").show(ui, |ui| {
                                help(ui, tr("Only if your organisation allows no outside apps. Register an app in the Microsoft Entra admin center as the guide shows and paste its Application (client) ID; leave this empty to sign in as Katlendar."));
                                setup_links(ui, &[(tr("Step-by-step guide"), &guide), (tr("App registrations"), registrations)]);
                                field(ui, &mut self.ms_client_id, tr("Application (client) ID"), false);
                            });
                        }
                        if go(ui, tr("Sign in with Microsoft…"), !waiting) {
                            self.connect_microsoft(ctx);
                        }
                    }
                }
                // a sign-in that is waiting for the browser
                if let Some((login, _)) = self.nextcloud_wait.clone().filter(|_| self.sub_kind >= 3) {
                    ui.add_space(theme::space::SNUG);
                    let step = self.github_step.clone();
                    // as tall as the button at the end, so all of it is centred
                    let line = ui.ctx().fonts_mut(|f| f.row_height(&FontId::proportional(theme::size::BODY)));
                    let row = (line + 2.0 * ui.spacing().button_padding.y).max(controls::COMPACT);
                    if let Some(GitHubStep::Code(code)) = &step {
                        ui.horizontal(|ui| {
                            ui.set_min_height(row);
                            ui.label(RichText::new(tr("Your code:")).size(theme::size::BODY));
                            ui.add(egui::Label::new(RichText::new(code).font(FontId::monospace(theme::size::TITLE)).color(text)).selectable(true));
                            if ui.add(controls::compact(ui, Btn::Secondary, tr("Copy"))).clicked() {
                                ui.ctx().copy_text(code.clone());
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(row);
                        ui.spinner();
                        ui.label(RichText::new(match step {
                            Some(GitHubStep::Code(_)) => tr("Waiting for you to paste the code on the page that opened in your browser…"),
                            Some(GitHubStep::Choose) => tr("Signed in. Now choose the repositories Katlendar may see…"),
                            None => tr("Waiting for you to sign in on the page that opened in your browser…"),
                        }).size(theme::size::BODY).color(muted));
                        if ui.add(controls::compact(ui, Btn::Secondary, tr("Cancel"))).clicked() {
                            self.cancel_nextcloud();
                        }
                    });
                    if !login.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr("If no page opened, open this one:")).size(theme::size::LABEL).color(muted));
                            page_link(ui, if self.github_step.is_some() { tr("GitHub’s page") } else { tr("the sign-in page") }, &login);
                        });
                    }
                }
                if let Some(e) = self.acct_error.as_ref().filter(|_| self.sub_kind >= 2) {
                    ui.add_space(theme::space::TIGHT);
                    ui.add(egui::Label::new(RichText::new(e).size(theme::size::BODY).color(theme::danger(ui.visuals().dark_mode))).wrap());
                }
            });
        }
        heading(ui, tr("Manage integrations"));
        let mut refresh: Option<u64> = None;
        let mut remove: Option<u64> = None;
        let mut ask: Option<Option<u64>> = None;
        let subs: Vec<(u64, Calendar)> = self
            .data
            .calendars
            .iter()
            .filter(|c| c.url.is_some())
            .map(|c| (c.id, c.clone()))
            .collect();
        if subs.is_empty() && !self.data.accounts.iter().any(|a| a.home.is_some()) {
            ui.label(
                RichText::new(tr("Nothing is connected yet."))
                    .size(theme::size::UI)
                    .color(muted),
            );
        }
        for (i, c) in subs {
            let url = c.url.clone().unwrap_or_default();
            let asked = self.confirm_remove == Some(i);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 70.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if asked {
                        match row_question(ui, tr("Unsubscribe")) {
                            Some(true) => remove = Some(i),
                            Some(false) => ask = Some(None),
                            None => {}
                        }
                    } else {
                        ui.menu_button(
                            RichText::new(icons::ELLIPSIS)
                                .size(theme::size::TITLE)
                                .color(muted),
                            |ui| {
                                let mut m = Menu::start(ui);
                                if m.item(ui, icons::REFRESH, tr("Refresh"), false).clicked() {
                                    refresh = Some(i);
                                    ui.close();
                                }
                                m.line(ui);
                                if m.item(ui, icons::TRASH, tr("Unsubscribe"), true).clicked() {
                                    ask = Some(Some(i));
                                    ui.close();
                                }
                                m.end(ui);
                            },
                        );
                        ui.add_space(theme::space::INSET);
                        if self.sync.syncing.contains(&i) {
                            ui.label(
                                RichText::new(tr("Refreshing…"))
                                    .size(theme::size::UI)
                                    .color(muted),
                            );
                            ui.spinner();
                        } else if let Some(e) = &c.error {
                            ui.label(
                                RichText::new(tr("Not connected"))
                                    .size(theme::size::UI)
                                    .color(theme::danger(ui.visuals().dark_mode)),
                            )
                            .on_hover_text(e);
                        } else if c.last_sync.is_some() {
                            ok_status(ui, tr("Connected"), theme::size::UI, muted);
                        } else {
                            ui.label(
                                RichText::new(tr("Waiting"))
                                    .size(theme::size::UI)
                                    .color(muted),
                            );
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 7.0, rgb(c.color));
                        ui.painter()
                            .circle_stroke(r.center(), 13.0, Stroke::new(1.5, muted));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = theme::space::HAIR;
                            ui.add_space(theme::space::INSET);
                            ui.add(
                                egui::Label::new(RichText::new(&c.name).size(theme::size::UI))
                                    .truncate(),
                            );
                            let kind = if url == SECRET_URL {
                                tr("Private link, kept in the keyring").to_string()
                            } else if ics::is_proton(&url) {
                                tr("Proton Calendar").to_string()
                            } else {
                                trf("Feed from {}", &[&ics::default_name(&url)])
                            };
                            let when = c
                                .last_sync
                                .as_ref()
                                .map(|t| format!("  ·  {}", trf("refreshed {}", &[t])))
                                .unwrap_or_default();
                            ui.add(
                                egui::Label::new(
                                    RichText::new(trf("{}{}", &[&kind, &when]))
                                        .size(theme::size::BODY)
                                        .color(muted),
                                )
                                .truncate(),
                            );
                        });
                    });
                },
            );
            if asked {
                leaving_note(ui, &self.data.leaves_with_calendar(i));
                ui.add_space(theme::space::SNUG);
            } else if let Some(e) = &c.error {
                ui.add(
                    egui::Label::new(
                        RichText::new(crate::sync::plain(e))
                            .size(theme::size::LABEL)
                            .color(theme::danger(ui.visuals().dark_mode)),
                    )
                    .wrap(),
                );
            }
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, border);
        }
        if let Some(id) = refresh {
            self.sync_feed(ctx, id);
        }
        if let Some(a) = ask {
            self.confirm_remove = a;
        }
        if let Some(i) = remove {
            self.drop_calendar(ctx, i);
        }
        self.accounts_section(ui, ctx);
    }

    /// The accounts the person signed in to, each with its calendars.
    fn accounts_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (muted, border, bg) = (self.pal.muted, self.pal.border, self.pal.bg);
        let mut sync_now: Option<u64> = None;
        let mut remove: Option<u64> = None;
        let mut ask: Option<Option<u64>> = None;
        let mut changed = false;
        let mut vault_opts: Option<(u64, VaultOptions)> = None;
        // a calendar whose tasks are to be brought in, or no longer
        let mut tasks_toggle: Option<(u64, bool)> = None;
        let with_tasks: std::collections::HashSet<u64> = self
            .data
            .calendars
            .iter()
            .filter(|c| self.data.calendar_tasks_on(c.id))
            .map(|c| c.id)
            .collect();
        // accounts still signing in for the first time are not listed yet
        let accounts: Vec<Account> = self
            .data
            .accounts
            .iter()
            .filter(|a| a.home.is_some())
            .cloned()
            .collect();
        for a in &accounts {
            let asked = self.confirm_remove == Some(a.id);
            // there is no signing out of a folder
            let out = if a.vault.is_some() {
                tr("Disconnect and remove")
            } else {
                tr("Sign out and remove")
            };
            ui.add_space(theme::space::SNUG);
            // the status and menu first; the name takes what is left
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 64.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    if asked {
                        match row_question(ui, out) {
                            Some(true) => remove = Some(a.id),
                            Some(false) => ask = Some(None),
                            None => {}
                        }
                    } else {
                        ui.menu_button(
                            RichText::new(icons::ELLIPSIS)
                                .size(theme::size::TITLE)
                                .color(muted),
                            |ui| {
                                let mut m = Menu::start(ui);
                                if m.item(ui, icons::REFRESH, tr("Sync now"), false).clicked() {
                                    sync_now = Some(a.id);
                                    ui.close();
                                }
                                m.line(ui);
                                if m.item(ui, icons::TRASH, out, true).clicked() {
                                    ask = Some(Some(a.id));
                                    ui.close();
                                }
                                m.end(ui);
                            },
                        );
                        ui.add_space(theme::space::INSET);
                        let busy = self.sync.syncing.contains(&a.id)
                            || self.data.calendars.iter().any(|c| {
                                c.account == Some(a.id) && self.sync.syncing.contains(&c.id)
                            });
                        if busy {
                            ui.label(
                                RichText::new(tr("Syncing…"))
                                    .size(theme::size::UI)
                                    .color(muted),
                            );
                            ui.spinner();
                        } else if let Some(e) = &a.error {
                            ui.label(
                                RichText::new(tr("Not connected"))
                                    .size(theme::size::UI)
                                    .color(theme::danger(ui.visuals().dark_mode)),
                            )
                            .on_hover_text(e);
                        } else {
                            ok_status(ui, tr("Connected"), theme::size::UI, muted);
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        // where a subscription has its colour
                        let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                        let r = Rect::from_center_size(r.center(), Vec2::splat(24.0));
                        logos::paint(ui, r, a.service(), bg, muted);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = theme::space::HAIR;
                            ui.add_space(theme::space::INSET);
                            ui.add(
                                egui::Label::new(RichText::new(a.label()).size(theme::size::UI))
                                    .truncate(),
                            );
                            let when = a
                                .last_sync
                                .as_ref()
                                .map(|t| format!("  ·  {}", trf("synced {}", &[t])))
                                .unwrap_or_default();
                            let kind = if a.vault.is_some() {
                                tr("Obsidian vault")
                            } else if a.todoist {
                                tr("Todoist account")
                            } else if a.clickup {
                                tr("ClickUp account")
                            } else if a.github {
                                tr("GitHub account")
                            } else if a.proton {
                                tr("Proton account")
                            } else if a.microsoft {
                                tr("Microsoft account")
                            } else if a.google {
                                tr("Google account")
                            } else if a.nextcloud {
                                tr("Nextcloud account")
                            } else {
                                tr("CalDAV account")
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(trf("{}{}", &[&kind, &when]))
                                        .size(theme::size::BODY)
                                        .color(muted),
                                )
                                .truncate(),
                            );
                        });
                    });
                },
            );
            if asked {
                leaving_note(ui, &self.data.leaves_with_account(a.id));
                ui.add_space(theme::space::SNUG);
            } else if let Some(e) = &a.error {
                ui.add(
                    egui::Label::new(
                        RichText::new(crate::sync::plain(e))
                            .size(theme::size::LABEL)
                            .color(theme::danger(ui.visuals().dark_mode)),
                    )
                    .wrap(),
                );
            }
            if let Some(why) = self.sync.unsaved.get(&a.id).filter(|_| !asked) {
                ui.add(
                    egui::Label::new(
                        RichText::new(why)
                            .size(theme::size::LABEL)
                            .color(theme::danger(ui.visuals().dark_mode)),
                    )
                    .wrap(),
                );
            }
            // its calendars: a tick brings one in and keeps it in step
            for c in self
                .data
                .calendars
                .iter_mut()
                .filter(|c| c.account == Some(a.id))
            {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(theme::space::INSET);
                    if crate::controls::checkbox(ui, &mut c.visible, "")
                        .on_hover_text(tr("Show and sync this calendar"))
                        .changed()
                    {
                        changed = true;
                        if c.visible {
                            sync_now = Some(a.id);
                        }
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, rgb(c.color));
                    ui.label(RichText::new(&c.name).size(theme::size::UI));
                    if c.read_only {
                        ui.label(
                            RichText::new(tr("read-only"))
                                .size(theme::size::LABEL)
                                .color(muted),
                        );
                    }
                    if let Some(e) = &c.error {
                        ui.label(
                            RichText::new(tr("could not sync"))
                                .size(theme::size::LABEL)
                                .color(theme::danger(ui.visuals().dark_mode)),
                        )
                        .on_hover_text(e);
                    }
                    if c.holds_tasks {
                        let mut on = with_tasks.contains(&c.id);
                        if crate::controls::checkbox(
                            ui,
                            &mut on,
                            RichText::new(tr("tasks too"))
                                .size(theme::size::LABEL)
                                .color(muted),
                        )
                        .on_hover_text(tr(
                            "Bring the tasks kept in this calendar in as a task list",
                        ))
                        .changed()
                        {
                            tasks_toggle = Some((c.id, on));
                        }
                    }
                });
            }
            // lists on the server that hold only tasks
            for l in self.data.lists.iter().filter(|l| {
                l.account == Some(a.id)
                    && !self
                        .data
                        .calendars
                        .iter()
                        .any(|c| c.account == l.account && c.remote_id == l.remote_id)
            }) {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(42.0);
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, rgb(l.color));
                    ui.label(RichText::new(&l.name).size(theme::size::UI));
                    ui.label(
                        RichText::new(if l.read_only {
                            tr("task list, read-only")
                        } else {
                            tr("task list")
                        })
                        .size(theme::size::LABEL)
                        .color(muted),
                    );
                    if let Some(e) = &l.error {
                        ui.label(
                            RichText::new(tr("could not sync"))
                                .size(theme::size::LABEL)
                                .color(theme::danger(ui.visuals().dark_mode)),
                        )
                        .on_hover_text(e);
                    }
                });
            }
            if let Some(new) = a.vault.as_ref().and_then(|v| vault::reading(ui, a.id, v)) {
                vault_opts = Some((a.id, new));
            }
            ui.add_space(theme::space::SNUG);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, border);
        }
        if let Some((id, opts)) = vault_opts {
            self.set_vault_options(ctx, id, opts);
        }
        if changed {
            self.commit();
        }
        if let Some((cal, on)) = tasks_toggle {
            self.set_calendar_tasks(ctx, cal, on);
        }
        if let Some(id) = sync_now {
            self.sync.backoff.remove(&id);
            self.sync_account(ctx, id, None);
        }
        if let Some(a) = ask {
            self.confirm_remove = a;
        }
        if let Some(id) = remove {
            self.remove_account(ctx, id);
        }
        ui.add_space(theme::space::INSET);
        crate::controls::checkbox(ui, &mut self.data.prefs.plaintext_secrets, RichText::new(tr("Keep passwords in a file when no keyring is running")).size(theme::size::BODY))
            .on_hover_text(trf("Off by default. When on, and only if no keyring answers, passwords go to {} as plain text that only you can read.", &[&secrets::file_path().display()]));
    }
}

/// A good status: a green tick, then its words in `color`. The green stays
/// on the tick alone, as it is too light to read as text. Drawn the same in
/// a left-to-right or a right-to-left row.
pub(super) fn ok_status(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    let tick =
        |ui: &mut egui::Ui| ui.label(RichText::new(icons::CHECK).size(size).color(theme::SUCCESS));
    let words = |ui: &mut egui::Ui| ui.label(RichText::new(text).size(size).color(color));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::TIGHT;
        if ui.layout().prefer_right_to_left() {
            words(ui);
            tick(ui);
        } else {
            tick(ui);
            words(ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    fn page(app: App) -> Harness<'static, App> {
        Harness::builder()
            .with_size(vec2(1100.0, 900.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, app: &mut App| {
                    let ctx = ui.ctx().clone();
                    app.page_calendars(ui, &ctx);
                },
                app,
            )
    }

    #[test]
    fn the_kinds_are_shared_out_evenly_among_their_lines() {
        let all = [1.0; 10];
        let lens = |n| {
            shared_lines(&all, n)
                .iter()
                .map(|l| l.len())
                .collect::<Vec<_>>()
        };
        assert_eq!(lens(1), [10]);
        assert_eq!(lens(3), [4, 3, 3]);
        assert_eq!(lens(4), [3, 3, 2, 2]);
        assert_eq!(lens(10), [1; 10]);
    }

    #[test]
    fn a_vaults_row_says_what_is_a_task_and_waits_for_a_typed_tag() {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.data.accounts.push(Account {
            id: 900,
            username: "Notes".into(),
            home: Some("/home/sam/Notes".into()),
            vault: Some(VaultOptions {
                folder: "/home/sam/Notes".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        app.data.lists.push(TaskList {
            id: 901,
            account: Some(900),
            ..Default::default()
        });
        app.data.tasks.push(Task {
            id: 902,
            list: 901,
            dirty: true,
            ..Default::default()
        });
        app.reshadow();
        let mut h = page(app);
        h.run_steps(3);
        h.get_by_label_contains("Obsidian vault");
        h.get_by_label("What is a task").click();
        h.run_steps(5);
        let tag = |h: &Harness<App>| h.state().data.accounts[0].vault.clone().unwrap().tag;
        // the first of the two fields, the other names a note
        let field = egui::accesskit::Role::TextInput;
        h.get_all_by_role(field).next().unwrap().focus();
        h.run_steps(2);
        h.get_all_by_role(field).next().unwrap().type_text("s");
        h.run_steps(3);
        assert_eq!(tag(&h), "task", "still typing");
        h.key_press(egui::Key::Tab);
        h.run_steps(3);
        assert_ne!(tag(&h), "task");
        // there is nothing to sign out of
        h.get_by_label(icons::ELLIPSIS).click();
        h.run_steps(3);
        h.get_by_label_contains("Disconnect and remove").click();
        h.run_steps(3);
        assert_eq!(h.state().data.accounts.len(), 1, "it asks first");
        h.get_by_label(
            "This removes 1 task list with 1 task from Katlendar. Your notes stay as they are. \
             You can’t undo this, but you can connect the folder again.",
        );
        h.get_by_label("1 change was not written to your notes yet and will be lost.");
        h.get_by_label("Disconnect and remove").click();
        h.run_steps(3);
        let app = h.state();
        assert!(app.data.accounts.is_empty() && app.data.lists.iter().all(|l| l.id != 901));
        let told = app.toast.as_ref().expect("a message");
        assert_eq!(
            (told.text.as_str(), told.undo),
            ("Disconnected Notes", false)
        );
    }

    #[test]
    fn an_accounts_menu_ends_with_the_removing_row_which_asks() {
        let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
        app.data.accounts.push(Account {
            id: 900,
            username: "sam".into(),
            server: "https://cloud.example.org".into(),
            home: Some("https://cloud.example.org/".into()),
            ..Default::default()
        });
        app.data.calendars.push(Calendar {
            id: 901,
            account: Some(900),
            ..Default::default()
        });
        let e = app.data.events.iter_mut().find(|e| e.task_id.is_none());
        let e = e.unwrap();
        (e.calendar, e.dirty) = (901, true);
        app.reshadow();
        let mut h = page(app);
        h.run_steps(3);
        h.get_by_label("Calendars");
        h.get_by_label(icons::ELLIPSIS).click();
        h.run_steps(3);
        let sync = h.get_by_label_contains("Sync now").rect();
        let remove = h.get_by_label_contains("Sign out and remove").rect();
        assert!(sync.max.y < remove.min.y);
        h.get_by_label_contains("Sign out and remove").click();
        h.run_steps(3);
        assert_eq!(h.state().data.accounts.len(), 1, "it asks first");
        h.get_by_label_contains("1 calendar with 1 event");
        h.get_by_label("1 change was not sent yet and will be lost.");
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert_eq!(h.state().data.accounts.len(), 1);
        assert!(h.query_by_label("Cancel").is_none());

        h.get_by_label(icons::ELLIPSIS).click();
        h.run_steps(3);
        h.get_by_label_contains("Sign out and remove").click();
        h.run_steps(3);
        h.get_by_label("Sign out and remove").click();
        h.run_steps(3);
        let app = h.state();
        assert!(app.data.accounts.is_empty() && app.data.calendar(901).is_none());
        let told = app.toast.as_ref().expect("a message");
        assert_eq!(told.text, "Signed out of sam @ cloud.example.org");
        assert!(!told.undo, "its password is gone, so there is no undo");
        assert!(app.data.outbox.is_empty(), "nothing is deleted there");
    }

    /// The same question on both pages that can unsubscribe.
    #[test]
    fn unsubscribing_asks_alike_on_both_pages_and_can_be_undone() {
        for active in [false, true] {
            let mut app = App::new(Some(std::path::PathBuf::from("unused.png")));
            app.data.calendars.push(Calendar {
                id: 940,
                name: "Football".into(),
                url: Some("https://example.org/f.ics".into()),
                read_only: true,
                ..Default::default()
            });
            app.data.events[0].calendar = 940;
            let events = app.data.events.len();
            app.commit();
            let mut h = if active {
                app.confirm_remove = Some(940);
                Harness::builder()
                    .with_size(vec2(1100.0, 900.0))
                    .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
                    .with_accessibility_check(false)
                    .build_ui_state(|ui, app: &mut App| app.page_active(ui), app)
            } else {
                page(app)
            };
            h.run_steps(3);
            if !active {
                h.get_by_label(icons::ELLIPSIS).click();
                h.run_steps(3);
                h.get_by_label_contains("Unsubscribe").click();
                h.run_steps(3);
            }
            assert!(h.state().data.calendar(940).is_some(), "it asks first");
            h.get_by_label(
                "This removes its 1 event from Katlendar. The calendar itself stays where it is.",
            );
            let (no, yes) = ("Cancel", "Unsubscribe");
            // the row's own buttons, beside each other
            let cancel = h.get_by_label(no).rect();
            let all = h.get_all_by_label(yes);
            let danger = all
                .into_iter()
                .find(|n| (n.rect().center().y - cancel.center().y).abs() < 2.0)
                .expect("the question's button");
            assert!(danger.rect().max.x <= cancel.min.x);
            danger.click();
            h.run_steps(3);
            let app = h.state_mut();
            assert!(app.data.calendar(940).is_none());
            let told = app.toast.as_ref().expect("a message");
            assert_eq!(told.text, "Calendar “Football” removed");
            assert!(told.undo);
            app.do_undo(&egui::Context::default());
            assert!(app.data.calendar(940).is_some());
            assert_eq!(app.data.events.len(), events);
        }
    }
}
