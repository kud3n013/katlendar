//! The private, user-submitted feedback form and its network payload.

use eframe::egui;
use serde::{Deserialize, Serialize};

pub const ENDPOINT: &str = "https://katlendar.date/api/feedback";
/// The site sends it on to GitHub's new-issue form, with the `title` and `body`
/// that follow its `#` (its `?` in copies up to 0.1.0-beta.10).
pub const GITHUB_ISSUES: &str = "https://katlendar.date/issues/new";
/// The window's width, and that of the column its fields' names stand in.
const WIDTH: f32 = 440.0;
const LABEL_W: f32 = 96.0;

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
    #[serde(flatten)]
    pub technical: Option<Technical>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
}

/// What "Include technical details" adds to a report, however it is sent.
#[derive(Clone, Debug, Serialize)]
pub struct Technical {
    pub app_version: &'static str,
    pub os: &'static str,
    pub architecture: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    pub view: String,
    pub report_context: &'static str,
}

impl Technical {
    /// The details as text, named as in the mail the site makes of a report.
    fn text(&self) -> String {
        // naming every field makes a new one be placed here too
        let Technical {
            app_version,
            os,
            architecture,
            locale,
            view,
            report_context: _, // says only that it came through the form
        } = self;
        let mut out =
            format!("App version: {app_version}\nOS: {os}\nArchitecture: {architecture}\n");
        if let Some(locale) = locale {
            out += &format!("Locale: {locale}\n");
        }
        out + &format!("View: {view}\n")
    }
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
    /// asked to close with something typed, so it asks before that goes
    asking: bool,
    /// the window's height, as its content was last measured
    height: f32,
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
            asking: false,
            height: 440.0,
        }
    }
}

impl State {
    /// Whether closing would lose something typed or attached.
    fn unsent(&self) -> bool {
        !matches!(self.result, Some(Ok(_)))
            && (!self.message.trim().is_empty()
                || !self.email.trim().is_empty()
                || self.attachment.is_some())
    }

    /// Whether the window closes on what was `pressed`. With something
    /// unsent it asks first; while it asks, closing again only keeps the
    /// question up.
    fn closes(&mut self, pressed: &Pressed) -> bool {
        let unsent = self.unsent();
        if self.asking && unsent {
            self.asking = !pressed.keep && !pressed.send;
            return pressed.discard;
        }
        self.asking = pressed.cancel && unsent;
        pressed.cancel && !unsent
    }

    pub fn payload(&self, view: String) -> Payload {
        Payload {
            category: self.category,
            message: self.message.trim().to_string(),
            email: (!self.email.trim().is_empty()).then(|| self.email.trim().to_string()),
            technical: self.technical(view),
            attachment: self.attachment.clone(),
        }
    }

    /// The technical details, only while their box is ticked.
    fn technical(&self, view: String) -> Option<Technical> {
        self.diagnostics.then(|| Technical {
            app_version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            architecture: std::env::consts::ARCH,
            locale: locale(),
            view,
            report_context: "user_feedback",
        })
    }
}

/// What was pressed at the window's foot.
#[derive(Default)]
struct Pressed {
    send: bool,
    /// back to the form after it could not be sent
    again: bool,
    cancel: bool,
    /// while it asks: drop what was typed, or go on editing
    discard: bool,
    keep: bool,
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
        // an open report keeps what was typed
        if !self.feedback.as_ref().is_some_and(State::unsent) {
            self.feedback = Some(State::default());
        }
    }

    pub fn ui_feedback(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.feedback.take() else {
            return;
        };
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::tr("Send feedback"))
            .with_app_id(crate::APP_ID)
            .with_inner_size([WIDTH, state.height])
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let mut pressed = Pressed::default();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("feedback"),
            builder,
            |ui, class| {
                let margin = crate::theme::space::GROUP;
                if class == egui::ViewportClass::EmbeddedWindow {
                    // the window around it has a margin already
                    let own = ui.style().spacing.window_margin.left as f32;
                    egui::Frame::new()
                        .inner_margin(margin - own)
                        .show(ui, |ui| {
                            ui.set_width(WIDTH - 2.0 * margin);
                            self.feedback_body(ui, &mut state);
                            ui.add_space(margin);
                            pressed = foot(ui, &state);
                        });
                } else {
                    // the buttons sit at the foot of the window, which is
                    // as tall as what is in it
                    let frame = egui::Frame::new().fill(self.pal.bg).inner_margin(margin);
                    let foot = egui::Panel::bottom("feedback-foot")
                        .show_separator_line(false)
                        .frame(frame)
                        .show(ui, |ui| pressed = foot(ui, &state));
                    let mut content = 0.0;
                    egui::CentralPanel::default()
                        .frame(frame.inner_margin(egui::Margin {
                            bottom: 0,
                            ..egui::Margin::same(margin as i8)
                        }))
                        .show(ui, |ui| {
                            content = egui::ScrollArea::vertical()
                                .auto_shrink([false; 2])
                                .show(ui, |ui| self.feedback_body(ui, &mut state))
                                .content_size
                                .y;
                        });
                    let height = (margin + content + foot.response.rect.height()).ceil();
                    if height != state.height {
                        state.height = height;
                        ctx.request_repaint();
                    }
                }
                let (close, esc) = ui.ctx().input(|i| {
                    (
                        i.viewport().close_requested(),
                        i.key_pressed(egui::Key::Escape),
                    )
                });
                if close {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                let asking = state.asking && state.unsent();
                pressed.keep |= esc && asking;
                pressed.cancel |= close || (esc && !asking);
            },
        );
        if state.closes(&pressed) {
            return;
        }
        if pressed.again || pressed.send {
            state.result = None;
        }
        if pressed.send {
            state.sending = true;
            let payload = state.payload(self.view.label());
            self.in_background(ctx, move |done| {
                done(crate::SyncDone::Feedback(submit(payload)))
            });
        }
        self.feedback = Some(state);
    }

    /// What stands over the buttons: the form, or how sending went.
    fn feedback_body(&self, ui: &mut egui::Ui, state: &mut State) {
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
        match state.result.clone() {
            Some(Ok(id)) => self.feedback_sent(ui, &id),
            Some(Err(error)) => self.feedback_failed(ui, state, &error),
            None => self.feedback_form(ui, state),
        }
    }

    fn feedback_form(&self, ui: &mut egui::Ui, state: &mut State) {
        use crate::controls::{button, Btn};
        let muted = self.pal.muted;
        ui.label(
            egui::RichText::new(crate::tr(
                "Tell us what happened or what you would like to improve.",
            ))
            .color(muted),
        );
        field(ui, crate::tr("Type"), |ui| {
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
        });
        field(ui, crate::tr("Description"), |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut state.message)
                    .desired_rows(6)
                    .hint_text(crate::tr("What happened? What did you expect?"))
                    .desired_width(f32::INFINITY),
            );
        });
        field(ui, crate::tr("Email (optional)"), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.email)
                    .hint_text(crate::tr("name@example.com"))
                    .desired_width(f32::INFINITY),
            );
        });
        field(ui, crate::tr("Picture"), |ui| {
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
        });
        field(ui, "", |ui| {
            crate::controls::checkbox(
                ui,
                &mut state.diagnostics,
                crate::tr("Include technical details"),
            );
            ui.label(egui::RichText::new(crate::tr("Version, operating system, processor type, language and the current view. Never calendar or task contents.")).size(crate::theme::size::SMALL).color(muted));
        });
    }

    fn feedback_sent(&self, ui: &mut egui::Ui, id: &str) {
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
    }

    fn feedback_failed(&self, ui: &mut egui::Ui, state: &State, error: &str) {
        use crate::controls::{button, Btn};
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
            ui.ctx().copy_text(report_text(state, self.view.label()));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(button(ui, Btn::Ghost, crate::tr("Open email draft")))
                .clicked()
            {
                crate::platform::open_url(&email_url(state, self.view.label()));
            }
            if ui
                .add(button(ui, Btn::Ghost, crate::tr("Open GitHub issue")))
                .clicked()
            {
                crate::platform::open_url(&github_url(state, self.view.label()));
            }
        });
        ui.label(
            egui::RichText::new(crate::tr(
                "GitHub lets you attach a picture in the browser.",
            ))
            .size(crate::theme::size::SMALL)
            .color(self.pal.muted),
        );
    }
}

/// The buttons, which stay at the window's foot in every state.
fn foot(ui: &mut egui::Ui, state: &State) -> Pressed {
    use crate::controls::{button, button_row, Btn};
    let mut out = Pressed::default();
    let send = |ui: &mut egui::Ui| {
        let label = if state.sending {
            crate::tr("Sending…")
        } else {
            crate::tr("Send report")
        };
        let can_send = !state.sending && !state.message.trim().is_empty();
        ui.add_enabled(can_send, button(ui, Btn::Primary, label))
            .clicked()
    };
    // the editors' question, on its own line over its buttons
    if state.asking && state.unsent() {
        ui.label(egui::RichText::new(crate::tr("Discard unsaved changes?")).strong());
        button_row(
            ui,
            |ui| {
                out.discard = ui
                    .add(button(ui, Btn::Danger, crate::tr("Discard")))
                    .clicked()
            },
            |ui| {
                out.send = send(ui);
                out.keep = ui
                    .add(button(ui, Btn::Secondary, crate::tr("Keep editing")))
                    .on_hover_text(crate::tr("Esc"))
                    .clicked();
            },
        );
        return out;
    }
    button_row(
        ui,
        |_| {},
        |ui| {
            let (close, kind) = match state.result {
                Some(Ok(_)) => (crate::tr("Close"), Btn::Primary),
                Some(Err(_)) => {
                    out.again = ui
                        .add(button(ui, Btn::Primary, crate::tr("Try again")))
                        .clicked();
                    (crate::tr("Close"), Btn::Secondary)
                }
                None => {
                    out.send = send(ui);
                    (crate::tr("Cancel"), Btn::Secondary)
                }
            };
            out.cancel = ui
                .add(button(ui, kind, close))
                .on_hover_text(crate::tr("Esc"))
                .clicked();
        },
    );
    out
}

/// A field with its name at the left, in one column as in the editors.
fn field(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = crate::theme::space::ITEM;
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_W, crate::controls::HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(egui::vec2(LABEL_W, crate::controls::HEIGHT));
                ui.label(
                    egui::RichText::new(name)
                        .size(crate::theme::size::LABEL)
                        .color(ui.visuals().weak_text_color()),
                );
            },
        );
        ui.vertical(add);
    });
}

/// The report to copy or send another way. A GitHub issue is public, so the
/// reply address and the picture stay out of it.
fn report_text(state: &State, view: String) -> String {
    let mut text = format!(
        "Category: {}\n\n{}\n",
        state.category.label(),
        state.message.trim()
    );
    if let Some(technical) = state.technical(view) {
        text += "\n";
        text += &technical.text();
    }
    text
}

fn email_url(state: &State, view: String) -> String {
    let subject = format!("Katlendar feedback: {}", state.category.label());
    let body = report_text(state, view);
    format!(
        "mailto:contact@katlendar.date?subject={}&body={}",
        encode(&subject),
        encode(&body)
    )
}

fn github_url(state: &State, view: String) -> String {
    let title = format!("Katlendar {}", state.category.label());
    // a browser keeps what follows a # to itself, so the report reaches only
    // GitHub and not the site's logs, which an address's ? part would
    format!(
        "{}#title={}&body={}",
        GITHUB_ISSUES,
        encode(&title),
        encode(&report_text(state, view))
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
        assert!(json.get("architecture").is_none());
        assert!(json.get("locale").is_none());
        assert!(json.get("view").is_none());
        assert!(json.get("report_context").is_none());
    }

    /// A report with everything filled in, the box ticked or not.
    fn full(diagnostics: bool) -> State {
        State {
            category: Category::Suggestion,
            message: " Add a year view & more ".into(),
            email: "someone@example.com".into(),
            diagnostics,
            attachment: Some(Attachment {
                filename: "feedback-picture.png".into(),
                content_type: "image/png",
                data_base64: "UElDVFVSRQ==".into(),
            }),
            ..Default::default()
        }
    }

    /// The value of `name` after an address's `mark`, decoded.
    fn part(url: &str, mark: char, name: &str) -> String {
        let (_, part) = url.split_once(mark).unwrap();
        let value = part
            .split('&')
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
            .unwrap();
        let mut bytes = Vec::new();
        let mut rest = value.bytes();
        while let Some(b) = rest.next() {
            if b == b'%' {
                let hex = [rest.next().unwrap(), rest.next().unwrap()];
                let hex = std::str::from_utf8(&hex).unwrap();
                bytes.push(u8::from_str_radix(hex, 16).unwrap());
            } else {
                bytes.push(b);
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    /// The copied text, and the bodies of the email draft and GitHub issue.
    fn fallbacks(state: &State) -> [String; 3] {
        let email = email_url(state, "2 weeks".into());
        let github = github_url(state, "2 weeks".into());
        assert!(email.starts_with("mailto:contact@katlendar.date?subject="));
        assert!(github.starts_with("https://katlendar.date/issues/new#title="));
        assert!(!github.contains('?'), "nothing goes to the site");
        assert_eq!(
            part(&email, '?', "subject"),
            "Katlendar feedback: Suggest an improvement"
        );
        assert_eq!(
            part(&github, '#', "title"),
            "Katlendar Suggest an improvement"
        );
        [
            report_text(state, "2 weeks".into()),
            part(&email, '?', "body"),
            part(&github, '#', "body"),
        ]
    }

    #[test]
    fn unticked_fallbacks_hold_only_the_category_and_message() {
        for text in fallbacks(&full(false)) {
            assert_eq!(
                text,
                "Category: Suggest an improvement\n\nAdd a year view & more\n"
            );
        }
    }

    #[test]
    fn ticked_fallbacks_hold_the_details_a_sent_report_does() {
        let state = full(true);
        let sent = serde_json::to_value(state.payload("2 weeks".into())).unwrap();
        let mut expected =
            "Category: Suggest an improvement\n\nAdd a year view & more\n\n".to_string();
        for (name, key) in [
            ("App version", "app_version"),
            ("OS", "os"),
            ("Architecture", "architecture"),
            ("Locale", "locale"),
            ("View", "view"),
        ] {
            // the locale is not known everywhere
            if let Some(value) = sent.get(key) {
                expected += &format!("{name}: {}\n", value.as_str().unwrap());
            }
        }
        assert!(expected.ends_with("View: 2 weeks\n"));
        // whole texts, so no reply address or picture is in them either
        for text in fallbacks(&state) {
            assert_eq!(text, expected);
        }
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

    /// The window drawn headless inside the main one, with `message` typed.
    fn window(message: &str) -> egui_kittest::Harness<'static, crate::App> {
        let mut app = crate::App::new(Some("unused.png".into()));
        app.feedback = Some(State {
            message: message.into(),
            ..Default::default()
        });
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(900.0, 800.0))
            .with_context_setup(|ctx| crate::fonts::apply(ctx, ""))
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut crate::App| app.ui_feedback(ui.ctx()), app);
        h.run_steps(3);
        h
    }

    #[test]
    fn copying_a_failed_report_follows_the_box_and_names_the_view() {
        use egui_kittest::kittest::Queryable;
        for ticked in [true, false] {
            let mut h = window("It broke");
            h.state_mut().view = crate::model::View::TwoWeeks;
            let state = h.state_mut().feedback.as_mut().unwrap();
            state.diagnostics = ticked;
            state.result = Some(Err("No connection".into()));
            h.run_steps(3);
            h.get_by_label("Copy report details").click();
            let copied = (0..3).find_map(|_| {
                h.step();
                let commands = &h.output().platform_output.commands;
                commands.iter().find_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                })
            });
            let copied = copied.expect("copied");
            assert!(copied.starts_with("Category: Report a problem\n\nIt broke\n"));
            assert_eq!(copied.contains("\nView: 2 weeks\n"), ticked);
            assert_eq!(copied.contains("App version:"), ticked);
        }
    }

    #[test]
    fn closing_asks_only_while_something_is_unsent() {
        use egui_kittest::kittest::Queryable;
        const ASK: &str = "Discard unsaved changes?";
        let esc = |h: &mut egui_kittest::Harness<'static, crate::App>| {
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
        };
        let click = |h: &mut egui_kittest::Harness<'static, crate::App>, name: &str| {
            h.get_by_label(name).click();
            h.run_steps(3);
        };
        let mut h = window("");
        esc(&mut h);
        assert!(h.state().feedback.is_none(), "nothing typed, nothing asked");

        let mut h = window("It broke");
        esc(&mut h);
        let ask = h.get_by_label(ASK).rect();
        let row = ["Discard", "Keep editing", "Send report"].map(|b| h.get_by_label(b).rect());
        assert!(row.iter().all(|r| r.top() >= ask.bottom()));
        assert!(row[0].right() < row[1].left() && row[1].right() < row[2].left());
        // Escape keeps editing, and so does its button
        esc(&mut h);
        assert!(h.query_by_label(ASK).is_none());
        click(&mut h, "Cancel");
        click(&mut h, "Keep editing");
        assert!(h.query_by_label(ASK).is_none());
        assert_eq!(h.state().feedback.as_ref().unwrap().message, "It broke");
        click(&mut h, "Cancel");
        click(&mut h, "Discard");
        assert!(h.state().feedback.is_none());

        // a sent report has nothing left to lose
        let mut h = window("It broke");
        h.state_mut().feedback.as_mut().unwrap().result = Some(Ok("KF-1".into()));
        h.run_steps(3);
        esc(&mut h);
        assert!(h.state().feedback.is_none());
    }
}
