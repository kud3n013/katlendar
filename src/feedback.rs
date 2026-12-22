//! The private, user-submitted feedback form and its network payload.

use eframe::egui;
use serde::{Deserialize, Serialize};

pub const ENDPOINT: &str = "https://katlendar.date/api/feedback";
/// The site sends it on to GitHub's new-issue form, keeping `title` and `body`.
pub const GITHUB_ISSUES: &str = "https://katlendar.date/issues/new";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Bug,
    Suggestion,
    Question,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Category::Bug => "Report a problem",
            Category::Suggestion => "Suggest an improvement",
            Category::Question => "Ask a question",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Payload {
    pub category: Category,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub architecture: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_context: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Attachment {
    pub filename: String,
    pub content_type: &'static str,
    pub data_base64: String,
}

#[derive(Debug, Deserialize)]
struct Answer {
    ok: bool,
    report_id: Option<String>,
}

pub struct State {
    pub category: Category,
    pub message: String,
    pub email: String,
    pub diagnostics: bool,
    pub sending: bool,
    pub result: Option<Result<String, String>>,
    pub attachment: Option<Attachment>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            category: Category::Bug,
            message: String::new(),
            email: String::new(),
            diagnostics: true,
            sending: false,
            result: None,
            attachment: None,
        }
    }
}

impl State {
    pub fn payload(&self, view: String) -> Payload {
        Payload {
            category: self.category,
            message: self.message.trim().to_string(),
            email: (!self.email.trim().is_empty()).then(|| self.email.trim().to_string()),
            app_version: self.diagnostics.then_some(env!("CARGO_PKG_VERSION")),
            os: self.diagnostics.then_some(std::env::consts::OS),
            architecture: self.diagnostics.then_some(std::env::consts::ARCH),
            locale: if self.diagnostics { locale() } else { None },
            view: self.diagnostics.then_some(view),
            report_context: self.diagnostics.then_some("user_feedback"),
            attachment: self.attachment.clone(),
        }
    }
}

fn choose_picture() -> Option<Attachment> {
    let path = rfd::FileDialog::new()
        .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
        .pick_file()?;
    let bytes = std::fs::read(&path).ok()?;
    if bytes.len() > 10 * 1024 * 1024 {
        return None;
    }
    let image = image::load_from_memory(&bytes).ok()?.thumbnail(1600, 1600);
    attachment_from_image(image)
}

fn attachment_from_color_image(image: &egui::ColorImage) -> Option<Attachment> {
    // Color32 is not four RGBA bytes (as_raw needs bytemuck, which is off),
    // so a raw cast writes a PNG no reader can open.
    let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
    for pixel in &image.pixels {
        let [r, g, b, a] = pixel.to_array();
        bytes.extend_from_slice(&[r, g, b, a]);
    }
    let rgba = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)?;
    attachment_from_image(image::DynamicImage::ImageRgba8(rgba))
}

fn attachment_from_image(image: image::DynamicImage) -> Option<Attachment> {
    let image = if image.width() > 1600 || image.height() > 1600 {
        image.thumbnail(1600, 1600)
    } else {
        image
    };
    let mut encoded = std::io::Cursor::new(Vec::new());
    image.write_to(&mut encoded, image::ImageFormat::Png).ok()?;
    let data = encoded.into_inner();
    if data.len() > 3 * 1024 * 1024 {
        return None;
    }
    Some(Attachment {
        filename: "feedback-picture.png".into(),
        content_type: "image/png",
        data_base64: base64(&data),
    })
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
}

pub fn submit(payload: Payload) -> Result<String, String> {
    let body =
        serde_json::to_string(&payload).map_err(|_| "Could not prepare the report.".to_string())?;
    let mut response = ureq::post(ENDPOINT)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header(
            "User-Agent",
            concat!("katlendar/", env!("CARGO_PKG_VERSION")),
        )
        .send(body)
        .map_err(|_| {
            "The report could not be sent. Check your connection and try again.".to_string()
        })?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    let answer: Answer = serde_json::from_str(&text).unwrap_or(Answer {
        ok: false,
        report_id: None,
    });
    if status != 202 || !answer.ok {
        return Err("The report service is unavailable right now.".to_string());
    }
    answer
        .report_id
        .ok_or_else(|| "The report service returned no reference.".to_string())
}

impl crate::App {
    pub fn open_feedback(&mut self) {
        self.feedback = Some(State::default());
    }

    pub fn ui_feedback(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.feedback.take() else {
            return;
        };
        let mut close = false;
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::tr("Send feedback"))
            .with_app_id(crate::APP_ID)
            .with_inner_size([440.0, 520.0])
            .with_min_inner_size([400.0, 360.0])
            .with_resizable(true)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("feedback"),
            builder,
            |ui, _| {
                if ui
                    .ctx()
                    .input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    return;
                }
                let margin = crate::theme::space::GROUP as i8;
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(self.pal.bg)
                            .inner_margin(egui::Margin::same(margin)),
                    )
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = crate::theme::space::ITEM;
                        if state.attachment.is_none() {
                            let pasted = ui.ctx().input(|input| {
                                input.events.iter().find_map(|event| match event {
                                    egui::Event::PasteImage(image) => Some(image.clone()),
                                    _ => None,
                                })
                            });
                            if let Some(image) = pasted {
                                state.attachment = attachment_from_color_image(&image);
                            }
                        }
                        if let Some(result) = state.result.clone() {
                            match result {
                                Ok(id) => self.feedback_sent(ui, &id, &mut close),
                                Err(error) => {
                                    self.feedback_failed(ui, &mut state, &error, &mut close)
                                }
                            }
                        } else {
                            self.feedback_form(ui, ctx, &mut state, &mut close);
                        }
                    });
            },
        );
        if close {
            self.feedback = None;
        } else {
            self.feedback = Some(state);
        }
    }

    fn feedback_form(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        state: &mut State,
        close: &mut bool,
    ) {
        use crate::controls::{button, button_row, Btn};
        let muted = self.pal.muted;
        ui.label(
            egui::RichText::new(crate::tr("Send feedback"))
                .size(crate::theme::size::TITLE)
                .strong(),
        );
        ui.label(
            egui::RichText::new(crate::tr(
                "Tell us what happened or what you would like to improve.",
            ))
            .color(muted),
        );
        ui.add_space(crate::theme::space::ITEM);
        field_label(ui, crate::tr("Type"));
        egui::ComboBox::from_id_salt("feedback-type")
            .selected_text(crate::tr(state.category.label()))
            .show_ui(ui, |ui| {
                for category in [Category::Bug, Category::Suggestion, Category::Question] {
                    crate::controls::pick_value(
                        ui,
                        &mut state.category,
                        category,
                        crate::tr(category.label()),
                    );
                }
            });
        ui.add_space(crate::theme::space::TIGHT);
        field_label(ui, crate::tr("Description"));
        ui.add(
            egui::TextEdit::multiline(&mut state.message)
                .desired_rows(6)
                .hint_text(crate::tr("What happened? What did you expect?")),
        );
        ui.add_space(crate::theme::space::TIGHT);
        field_label(ui, crate::tr("Email (optional)"));
        ui.add(
            egui::TextEdit::singleline(&mut state.email)
                .hint_text(crate::tr("name@example.com"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(crate::theme::space::ITEM);
        ui.checkbox(
            &mut state.diagnostics,
            crate::tr("Include technical details"),
        );
        ui.label(egui::RichText::new(crate::tr("Version, operating system, language and the current view. Never calendar or task contents.")).size(crate::theme::size::SMALL).color(muted));
        ui.add_space(crate::theme::space::TIGHT);
        ui.horizontal(|ui| {
            if let Some(attachment) = &state.attachment {
                ui.label(crate::trf("Picture attached: {}", &[&attachment.filename]));
                if ui
                    .add(button(ui, Btn::Ghost, crate::tr("Remove picture")))
                    .clicked()
                {
                    state.attachment = None;
                }
            } else if ui
                .add(button(ui, Btn::Secondary, crate::tr("Attach a picture…")))
                .clicked()
            {
                state.attachment = choose_picture();
            }
        });
        ui.label(
            egui::RichText::new(crate::tr(
                "Or paste a screenshot with Ctrl+V. Pictures are resized and sent as PNG.",
            ))
            .size(crate::theme::size::SMALL)
            .color(muted),
        );
        ui.add_space(crate::theme::space::GROUP);
        let can_send = !state.sending && !state.message.trim().is_empty();
        let send = button_row(
            ui,
            |_| {},
            |ui| {
                let label = if state.sending {
                    crate::tr("Sending…")
                } else {
                    crate::tr("Send report")
                };
                let sent = ui
                    .add_enabled(can_send, button(ui, Btn::Primary, label))
                    .clicked();
                *close = ui
                    .add(button(ui, Btn::Secondary, crate::tr("Cancel")))
                    .clicked();
                sent
            },
        );
        if send {
            state.sending = true;
            let payload = state.payload(self.view.label());
            self.in_background(ctx, move |done| {
                done(crate::SyncDone::Feedback(submit(payload)))
            });
        }
    }

    fn feedback_sent(&self, ui: &mut egui::Ui, id: &str, close: &mut bool) {
        use crate::controls::{button, button_row, Btn};
        ui.label(
            egui::RichText::new(crate::tr("Report sent"))
                .size(crate::theme::size::TITLE)
                .strong(),
        );
        ui.label(crate::trf("Thank you. Your reference is {}.", &[&id]));
        ui.label(
            egui::RichText::new(crate::tr("We can reply if you provided an email address."))
                .size(crate::theme::size::SMALL)
                .color(self.pal.muted),
        );
        ui.add_space(crate::theme::space::GROUP);
        button_row(
            ui,
            |_| {},
            |ui| {
                *close = ui
                    .add(button(ui, Btn::Primary, crate::tr("Close")))
                    .clicked();
            },
        );
    }

    fn feedback_failed(&self, ui: &mut egui::Ui, state: &mut State, error: &str, close: &mut bool) {
        use crate::controls::{button, button_row, Btn};
        ui.label(
            egui::RichText::new(crate::tr("Could not send report"))
                .size(crate::theme::size::TITLE)
                .strong()
                .color(self.pal.danger),
        );
        ui.label(error);
        ui.label(
            egui::RichText::new(crate::tr(
                "Your text is still here. Copy it, or send it another way.",
            ))
            .size(crate::theme::size::SMALL)
            .color(self.pal.muted),
        );
        ui.add_space(crate::theme::space::ITEM);
        if ui
            .add(button(ui, Btn::Secondary, crate::tr("Copy report details")))
            .clicked()
        {
            ui.ctx().copy_text(report_text(state));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(button(ui, Btn::Ghost, crate::tr("Open email draft")))
                .clicked()
            {
                crate::platform::open_url(&email_url(state));
            }
            if ui
                .add(button(ui, Btn::Ghost, crate::tr("Open GitHub issue")))
                .clicked()
            {
                crate::platform::open_url(&github_url(state));
            }
        });
        ui.label(
            egui::RichText::new(crate::tr(
                "GitHub lets you attach a picture in the browser.",
            ))
            .size(crate::theme::size::SMALL)
            .color(self.pal.muted),
        );
        ui.add_space(crate::theme::space::GROUP);
        let again = button_row(
            ui,
            |_| {},
            |ui| {
                let again = ui
                    .add(button(ui, Btn::Primary, crate::tr("Try again")))
                    .clicked();
                *close = ui
                    .add(button(ui, Btn::Secondary, crate::tr("Close")))
                    .clicked();
                again
            },
        );
        if again {
            state.result = None;
            state.sending = false;
        }
    }
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(crate::theme::size::LABEL)
            .color(ui.visuals().weak_text_color()),
    );
}

fn report_text(state: &State) -> String {
    format!(
        "Category: {}\n\n{}\n\nApp version: {}\nOS: {}\nArchitecture: {}\nView: {}\n",
        state.category.label(),
        state.message.trim(),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        "current"
    )
}

fn email_url(state: &State) -> String {
    let subject = format!("Katlendar feedback: {}", state.category.label());
    let body = report_text(state);
    format!(
        "mailto:contact@katlendar.date?subject={}&body={}",
        encode(&subject),
        encode(&body)
    )
}

fn github_url(state: &State) -> String {
    let title = format!("Katlendar {}", state.category.label());
    format!(
        "{}?title={}&body={}",
        GITHUB_ISSUES,
        encode(&title),
        encode(&report_text(state))
    )
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "%20".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base64_decode(text: &str) -> Vec<u8> {
        fn val(c: u8) -> u8 {
            match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        }
        let raw: Vec<u8> = text.bytes().filter(|b| *b != b'=').collect();
        let mut out = Vec::with_capacity(raw.len() * 3 / 4);
        for chunk in raw.chunks(4) {
            let n = (u32::from(val(chunk[0])) << 18)
                | (u32::from(val(*chunk.get(1).unwrap_or(&0))) << 12)
                | (u32::from(val(*chunk.get(2).unwrap_or(&0))) << 6)
                | u32::from(val(*chunk.get(3).unwrap_or(&0)));
            out.push((n >> 16) as u8);
            if chunk.len() > 2 {
                out.push((n >> 8) as u8);
            }
            if chunk.len() > 3 {
                out.push(n as u8);
            }
        }
        out
    }

    #[test]
    fn payload_omits_an_empty_reply_address_and_keeps_safe_context() {
        let state = State {
            message: "It broke".into(),
            email: " ".into(),
            diagnostics: true,
            ..Default::default()
        };
        let json = serde_json::to_value(state.payload("Week".into())).unwrap();
        assert_eq!(json["category"], "bug");
        assert_eq!(json["message"], "It broke");
        assert!(json.get("email").is_none());
        assert_eq!(json["view"], "Week");
        assert!(json.get("data").is_none());
    }

    #[test]
    fn diagnostics_are_opt_in() {
        let state = State {
            diagnostics: false,
            message: "A suggestion".into(),
            ..Default::default()
        };
        let json = serde_json::to_value(state.payload("Week".into())).unwrap();
        assert_eq!(json["message"], "A suggestion");
        assert!(json.get("app_version").is_none());
        assert!(json.get("os").is_none());
        assert!(json.get("view").is_none());
    }

    #[test]
    fn a_pasted_screenshot_encodes_as_a_png_a_reader_can_open() {
        let image = egui::ColorImage::filled([2, 2], egui::Color32::from_rgb(12, 34, 56));
        let attachment = attachment_from_color_image(&image).expect("png");
        assert_eq!(attachment.content_type, "image/png");
        let bytes = base64_decode(&attachment.data_base64);
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let opened = image::load_from_memory(&bytes).expect("reader");
        assert_eq!((opened.width(), opened.height()), (2, 2));
        assert_eq!(opened.to_rgba8().get_pixel(0, 0).0, [12, 34, 56, 255]);
    }
}
