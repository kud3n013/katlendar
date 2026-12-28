//! Settings › MCP.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Agent {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
    Antigravity,
    Hermes,
}

impl Agent {
    fn client(self) -> crate::platform::McpClient {
        match self {
            Self::ClaudeCode => crate::platform::McpClient::ClaudeCode,
            Self::ClaudeDesktop => crate::platform::McpClient::ClaudeDesktop,
            Self::Codex => crate::platform::McpClient::Codex,
            Self::Cursor => crate::platform::McpClient::Cursor,
            Self::Antigravity => crate::platform::McpClient::GoogleAntigravity,
            Self::Hermes => crate::platform::McpClient::Hermes,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Antigravity => "Google Antigravity",
            Self::Hermes => "Hermes",
        }
    }

    fn config_path(self) -> std::path::PathBuf {
        crate::platform::mcp_config_path(self.client()).unwrap_or_default()
    }
}

impl App {
    pub(super) fn page_mcp(&mut self, ui: &mut egui::Ui) {
        if finding(ui) {
            page_result(
                ui,
                Page::Mcp,
                tr("MCP"),
                tr("Connect an AI agent to your local Katlendar data"),
                &[
                    "model context protocol",
                    "local server",
                    "Claude Code",
                    "Claude Desktop",
                    "Codex",
                    "Cursor",
                    "Google Antigravity",
                    "Hermes",
                    "copy",
                    "configuration",
                    "Local HTTP API",
                    "Port",
                    "token",
                    "widget",
                    "curl",
                ],
            );
            return;
        }

        page_top(
            ui,
            tr("MCP"),
            tr("Katlendar includes a local MCP server. It lets a supported agent read your calendars and tasks and, when you ask it, make changes through Katlendar. Nothing is sent to a remote MCP service."),
        );

        let id = ui.scope_id().with("mcp-agent");
        let mut agent = ui
            .data(|d| d.get_temp::<Agent>(id))
            .unwrap_or(Agent::ClaudeCode);
        row(
            ui,
            tr("Agent"),
            tr("Choose the agent whose configuration you want to set up."),
            |ui| {
                let options = [
                    (Agent::ClaudeCode, tr("Claude Code").to_string()),
                    (Agent::ClaudeDesktop, tr("Claude Desktop").to_string()),
                    (Agent::Codex, tr("Codex").to_string()),
                    (Agent::Cursor, tr("Cursor").to_string()),
                    (Agent::Antigravity, tr("Google Antigravity").to_string()),
                    (Agent::Hermes, tr("Hermes").to_string()),
                ];
                combo(ui, "mcp-agent", &mut agent, &options);
            },
        );
        ui.data_mut(|d| d.insert_temp(id, agent));

        heading(ui, tr("Configuration"));
        let ask = if agent.client().is_command() {
            trf(
                "Run this command to add Katlendar to {}:",
                &[&tr(agent.name())],
            )
        } else {
            trf("Add this to {}’s configuration file:", &[&tr(agent.name())])
        };
        ui.label(
            RichText::new(ask)
                .size(theme::size::LABEL)
                .color(self.pal.muted),
        );
        ui.add_space(theme::space::TIGHT);
        let config = crate::platform::mcp_config_snippet(agent.client());
        let snippet = config
            .as_ref()
            .map(|config| config.snippet.as_str())
            .unwrap_or(tr("MCP executable path is unavailable"));
        self.copy_box(
            ui,
            snippet,
            config.is_some(),
            tr("Copy this configuration to the clipboard"),
        );
        // the snippet names the server beside this app; say so when it is not there
        if let Some(missing) = config.as_ref().filter(|c| !c.command.is_file()) {
            ui.add_space(theme::space::TIGHT);
            ui.add(
                egui::Label::new(
                    RichText::new(trf(
                        "{} is not installed beside Katlendar. Install a Katlendar package that includes it, or build it with cargo build -p katlendar-mcp.",
                        &[&missing.command.display()],
                    ))
                    .size(theme::size::LABEL)
                    .color(theme::danger(ui.visuals().dark_mode)),
                )
                .wrap(),
            );
        }
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr("Configuration file location"))
                .size(theme::size::LABEL)
                .color(self.pal.muted),
        );
        ui.label(
            RichText::new(agent.config_path().display().to_string())
                .size(theme::size::UI)
                .monospace(),
        );
        ui.add_space(theme::space::ITEM);
        let after = if agent.client().is_command() {
            tr("The command writes this file. Start a new session of the agent afterwards.")
        } else {
            tr("Katlendar does not create or edit this file. Restart the agent after saving the snippet.")
        };
        ui.add(
            egui::Label::new(
                RichText::new(after)
                    .size(theme::size::LABEL)
                    .color(self.pal.muted),
            )
            .wrap(),
        );
        self.local_api_section(ui);
    }

    /// Settings › MCP › Local HTTP API: the switch, the port, and how a
    /// script reads the calendar through it.
    fn local_api_section(&mut self, ui: &mut egui::Ui) {
        heading(ui, tr("Local HTTP API"));
        ui.add(
            egui::Label::new(
                RichText::new(tr("For scripts and desktop widgets that can’t use MCP. Katlendar answers on this computer only, read-only, and every request needs a secret token that Katlendar keeps in a file."))
                    .size(theme::size::LABEL)
                    .color(self.pal.muted),
            )
            .wrap(),
        );
        ui.add_space(theme::space::ITEM);
        let accent = self.pal.accent;
        let p = &mut self.data.prefs;
        row(
            ui,
            tr("Serve the local HTTP API"),
            tr("While Katlendar runs, answer GET requests on 127.0.0.1 with your events, tasks, calendars, lists and focus timer. Nothing can be changed through it."),
            |ui| {
                switch(ui, &mut p.local_api, accent);
            },
        );
        row(
            ui,
            tr("Port"),
            tr("The port on 127.0.0.1 the API listens on. Change it when another program uses this one."),
            |ui| {
                ui.add(egui::DragValue::new(&mut p.local_api_port).range(1024..=65535));
            },
        );
        let port = p.local_api_port;
        if !p.local_api {
            return;
        }
        ui.add_space(theme::space::TIGHT);
        let status = match (&self.local_api.running, &self.local_api.error) {
            (Some(running), _) => (
                trf("Listening on http://127.0.0.1:{}", &[&running.port()]),
                self.pal.muted,
            ),
            (None, Some(error)) => (
                trf("Could not listen on port {}: {}", &[&port, error]),
                theme::danger(ui.visuals().dark_mode),
            ),
            (None, None) => (
                tr("Katlendar serves the API only from the copy that opened first.").to_string(),
                theme::danger(ui.visuals().dark_mode),
            ),
        };
        ui.add(
            egui::Label::new(
                RichText::new(status.0)
                    .size(theme::size::LABEL)
                    .color(status.1),
            )
            .wrap(),
        );
        ui.add_space(theme::space::ITEM);
        let token = crate::http::token_path();
        ui.label(
            RichText::new(tr("Token file"))
                .size(theme::size::LABEL)
                .color(self.pal.muted),
        );
        ui.label(
            RichText::new(token.display().to_string())
                .size(theme::size::UI)
                .monospace(),
        );
        ui.add_space(theme::space::ITEM);
        ui.label(
            RichText::new(tr("Try it from a terminal:"))
                .size(theme::size::LABEL)
                .color(self.pal.muted),
        );
        ui.add_space(theme::space::TIGHT);
        let example = format!(
            "curl -H \"Authorization: Bearer $(cat \"{}\")\" http://127.0.0.1:{port}/v1/agenda",
            token.display()
        );
        self.copy_box(ui, &example, true, tr("Copy this command to the clipboard"));
    }

    /// A box of monospaced text with a Copy button beside it.
    fn copy_box(&self, ui: &mut egui::Ui, text: &str, enabled: bool, tip: &str) {
        egui::Frame::new()
            .fill(self.pal.side)
            .stroke(Stroke::new(theme::stroke::HAIR, self.pal.border))
            .corner_radius(theme::radius::BLOCK)
            .inner_margin(Margin::same(theme::space::INSET as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // the button first, so the text wraps before it
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui
                            .add_enabled(enabled, controls::button(ui, Btn::Secondary, tr("Copy")))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            ui.output_mut(|o| {
                                o.commands
                                    .push(egui::output::OutputCommand::CopyText(text.to_string()))
                            });
                        }
                        ui.with_layout(Layout::left_to_right(Align::TOP), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text).monospace().size(theme::size::UI),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        });
                    });
                });
            });
    }
}
