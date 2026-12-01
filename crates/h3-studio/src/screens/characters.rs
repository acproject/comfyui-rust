//! Characters — project → character (1 : n) management.
//!
//! A left-aligned list of the current project's characters. Selecting a
//! character sets it as the active character (consumed by the generation
//! workflows). New characters are created from the top-right "New Character"
//! button via a modal. Reference materials are managed in the asset library
//! (素材库 / Assets screen), so this screen does not load or display assets.

use egui::{Align2, Color32, FontId, FontFamily, Rect, Sense, Stroke, StrokeKind};
use crate::app::H3App;
use crate::theme::color;
use crate::widgets;

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    let lang = app.lang();
    ui.colored_label(
        color::text3(),
        tr(lang, "Project → characters · pick a character to manage"),
    );
    ui.add_space(12.0);

    let list_w = (ui.available_width() * 0.30).clamp(280.0, 380.0);
    draw_character_list(app, ui, lang, list_w);
}

/// List of the current project's characters (project → character, 1 : n).
fn draw_character_list(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang, w: f32) {
    use crate::i18n::{tf, tr};

    let (hdr, _) = ui.allocate_exact_size(egui::vec2(w, 28.0), Sense::hover());
    ui.painter().text(
        egui::pos2(hdr.left() + 4.0, hdr.center().y),
        Align2::LEFT_CENTER,
        tr(lang, "CHARACTERS"),
        FontId::new(10.5, FontFamily::Proportional),
        color::text2(),
    );
    let n = app.local.characters().len();
    ui.painter().text(
        egui::pos2(hdr.right() - 4.0, hdr.center().y),
        Align2::RIGHT_CENTER,
        tf(lang, "{}", &[&n]),
        FontId::new(10.0, FontFamily::Monospace),
        color::text3(),
    );
    ui.add_space(8.0);

    let sel_id = app.local.selected_character_id.clone();
    let mut select: Option<String> = None;
    let mut request_delete: Option<String> = None;
    let mut cancel_delete = false;
    let mut confirm_delete: Option<(String, String)> = None; // (id, name)
    for c in app.local.characters().iter() {
        let is_pending = app.confirm_delete_character.as_deref() == Some(c.id.as_str());
        let accent = accent_of(&c.accent);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 76.0), Sense::click());
        let selected = sel_id.as_deref() == Some(c.id.as_str());
        let hov = resp.hovered();
        ui.painter().rect_filled(
            rect,
            10.0,
            if selected {
                color::card()
            } else if hov {
                color::card().linear_multiply(1.1)
            } else {
                color::panel()
            },
        );
        ui.painter().rect_stroke(
            rect,
            10.0,
            Stroke::new(if selected { 1.6 } else { 1.0 }, if selected { accent } else { color::border() }),
            StrokeKind::Middle,
        );
        ui.painter().rect_filled(Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())), 0.0, accent);

        ui.painter().text(
            egui::pos2(rect.left() + 16.0, rect.top() + 20.0),
            Align2::LEFT_CENTER,
            &c.name,
            FontId::new(13.5, FontFamily::Proportional),
            color::text(),
        );
        ui.painter().text(
            egui::pos2(rect.left() + 16.0, rect.top() + 38.0),
            Align2::LEFT_CENTER,
            &c.role,
            FontId::new(10.0, FontFamily::Proportional),
            color::text2(),
        );
        ui.painter().text(
            egui::pos2(rect.right() - 12.0, rect.top() + 42.0),
            Align2::RIGHT_CENTER,
            tf(lang, "{} assets", &[&c.assets.len()]),
            FontId::new(9.5, FontFamily::Proportional),
            color::text3(),
        );

        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + 16.0, rect.bottom() - 16.0),
            egui::vec2(rect.width() - 32.0, 5.0),
        );
        widgets::progress_bar(ui, bar, c.consistency / 100.0, accent, 5.0);

        // Trash icon (top-right): faint at rest, red on hover / while confirming.
        let del_btn = Rect::from_min_size(egui::pos2(rect.right() - 30.0, rect.top() + 8.0), egui::vec2(20.0, 20.0));
        let del_resp = ui.interact(del_btn, ui.id().with(("char-del", c.id.clone())), Sense::click());
        let del_hot = del_resp.hovered() || is_pending;
        if del_hot {
            ui.painter().circle_filled(del_btn.center(), 10.0, color::red().linear_multiply(0.22));
        }
        let xcol = if del_hot { color::red() } else { color::text3() };
        crate::app::icons::draw_trash(ui.painter(), del_btn.center().x, del_btn.center().y, xcol);
        let del_clicked = del_resp.clicked();

        // Two-step confirmation bar across the bottom of the card.
        let (mut cancel_clicked, mut ok_clicked) = (false, false);
        if is_pending {
            let confirm_rect = Rect::from_min_size(egui::pos2(rect.left(), rect.bottom() - 32.0), egui::vec2(rect.width(), 32.0));
            ui.painter().rect_filled(confirm_rect, 0.0, color::card());
            ui.painter().line_segment(
                [egui::pos2(confirm_rect.left(), confirm_rect.top()), egui::pos2(confirm_rect.right(), confirm_rect.top())],
                Stroke::new(1.0, color::border()),
            );
            ui.painter().text(
                egui::pos2(confirm_rect.left() + 12.0, confirm_rect.center().y),
                Align2::LEFT_CENTER,
                &tf(lang, "Delete character \"{}\"?", &[&c.name]),
                FontId::new(11.0, FontFamily::Proportional),
                color::text(),
            );
            let cancel_rect = Rect::from_min_size(egui::pos2(confirm_rect.right() - 152.0, confirm_rect.top() + 4.0), egui::vec2(66.0, 24.0));
            let cancel_resp = ui.interact(cancel_rect, ui.id().with(("char-del-cancel", c.id.clone())), Sense::click());
            small_btn(ui, cancel_rect, cancel_resp.hovered(), tr(lang, "Cancel"), color::text(), color::border());
            cancel_clicked = cancel_resp.clicked();
            let ok_rect = Rect::from_min_size(egui::pos2(confirm_rect.right() - 82.0, confirm_rect.top() + 4.0), egui::vec2(66.0, 24.0));
            let ok_resp = ui.interact(ok_rect, ui.id().with(("char-del-ok", c.id.clone())), Sense::click());
            small_btn(ui, ok_rect, ok_resp.hovered(), tr(lang, "Delete"), color::on_accent(), color::red());
            ok_clicked = ok_resp.clicked();
        }

        if del_clicked {
            request_delete = Some(c.id.clone());
        } else if cancel_clicked {
            cancel_delete = true;
        } else if ok_clicked {
            confirm_delete = Some((c.id.clone(), c.name.clone()));
        } else if resp.clicked() {
            select = Some(c.id.clone());
        }
        ui.add_space(8.0);
    }

    if let Some(id) = select {
        app.local.selected_character_id = Some(id);
        app.local.save();
    }
    if let Some(id) = request_delete {
        app.confirm_delete_character = Some(id);
    }
    if cancel_delete {
        app.confirm_delete_character = None;
    }
    if let Some((id, name)) = confirm_delete {
        if app.local.remove_character(&id) {
            app.confirm_delete_character = None;
            app.toast_success(tf(lang, "Deleted character · {}", &[&name]));
        }
    }
}

/// Small filled button painted inside an already-allocated rect (used in the
/// delete confirmation bar). Mirrors `home.rs`.
fn small_btn(ui: &mut egui::Ui, rect: Rect, hover: bool, label: &str, fg: Color32, bg: Color32) {
    let fill = if hover { bg.linear_multiply(1.18) } else { bg };
    ui.painter().rect_filled(rect, 6.0f32, fill);
    ui.painter().rect_stroke(rect, 6.0f32, Stroke::new(1.0, bg.linear_multiply(0.85)), StrokeKind::Middle);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::new(10.5, FontFamily::Proportional), fg);
}

fn accent_of(accent: &str) -> Color32 {
    match accent {
        "teal" => color::teal(),
        "indigo" => color::indigo(),
        "amber" => color::amber(),
        "purple" => color::purple(),
        _ => color::text2(),
    }
}
