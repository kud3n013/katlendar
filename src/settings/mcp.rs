//! Settings › MCP.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Agent {
    ClaudeDesktop,
    Codex,
    Antigravity,
}

impl Agent {
    fn client(self) -> crate::platform::McpClient {
        match self {
            Self::ClaudeDesktop => crate::platform::McpClient::ClaudeDesktop,
            Self::Codex => crate::platform::McpClient::Codex,
            Self::Antigravity => crate::platform::McpClient::GoogleAntigravity,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Codex => "Codex",
            Self::Antigravity => "Google Antigravity",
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
                    "Claude Desktop",
                    "Codex",
                    "Google Antigravity",
                    "copy",
                    "configuration",
                ],
            );
            return;
        }

        page_top(
            ui,
            tr("MCP"),
            tr("Connect an AI agent to your local Katlendar data"),
        );
        ui.add(
            egui::Label::new(
                RichText::new(tr("Katlendar includes a local MCP server. It lets a supported agent read your calendars and tasks and, when you ask it, make changes through Katlendar. Nothing is sent to a remote MCP service."))
                    .size(theme::size::UI)
                    .color(self.pal.muted),
            )
            .wrap(),
        );
        ui.add_space(theme::space::GROUP);

        let id = ui.scope_id().with("mcp-agent");
        let mut agent = ui
            .data(|d| d.get_temp::<Agent>(id))
            .unwrap_or(Agent::ClaudeDesktop);
        row(
            ui,
            tr("Agent"),
            tr("Choose the agent whose configuration you want to set up."),
            |ui| {
                let options = [
                    (Agent::ClaudeDesktop, tr("Claude Desktop").to_string()),
                    (Agent::Codex, tr("Codex").to_string()),
                    (Agent::Antigravity, tr("Google Antigravity").to_string()),
                ];
                combo(ui, "mcp-agent", &mut agent, &options);
            },
        );
        ui.data_mut(|d| d.insert_temp(id, agent));

        heading(ui, tr("Configuration"));
        ui.label(
            RichText::new(trf(
                "Add this to {}'s configuration file:",
                &[&tr(agent.name())],
            ))
            .size(theme::size::UI),
        );
        ui.add_space(theme::space::TIGHT);
        let config = crate::platform::mcp_config_snippet(agent.client());
        let snippet = config
            .as_ref()
            .map(|config| config.snippet.as_str())
            .unwrap_or(tr("MCP executable path is unavailable"));
        egui::Frame::new()
            .fill(self.pal.side)
            .stroke(Stroke::new(theme::stroke::HAIR, self.pal.border))
            .corner_radius(8.0)
            .inner_margin(Margin::same(theme::space::INSET as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(RichText::new(snippet).monospace().size(theme::size::UI))
                            .selectable(true),
                    );
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui
                            .add_enabled(
                                config.is_some(),
                                controls::button(ui, Btn::Secondary, tr("Copy")),
                            )
                            .on_hover_text(tr("Copy this configuration to the clipboard"))
                            .clicked()
                        {
                            ui.output_mut(|o| {
                                o.commands.push(egui::output::OutputCommand::CopyText(
                                    snippet.to_string(),
                                ))
                            });
                        }
                    });
                });
            });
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
        ui.add(
            egui::Label::new(
                RichText::new(tr("Katlendar does not create or edit this file. Restart the agent after saving the snippet."))
                    .size(theme::size::LABEL)
                    .color(self.pal.muted),
            )
            .wrap(),
        );
    }
}
