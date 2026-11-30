//! Single-shot run screen — review a shot's first/last frame + prompt, then
//! press Run to submit it. A Back button returns to the storyboard (so edits
//! can be made before running), and while the job is Queued/Running a Stop
//! button interrupts it.

use egui::{Align2, Color32, FontId, FontFamily, Rect, Sense, Stroke, StrokeKind};
use crate::app::{H3App, Screen};
use crate::state::{Shot, ShotStatus};
use crate::theme::color;
use crate::widgets;

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    let lang = app.lang();
    // Resolve the shot to run: the pending id set when navigating here, else the
    // storyboard's currently selected shot.
    let shot_id = app
        .run_pending_shot_id
        .clone()
        .or_else(|| app.local.selected_shot_id.clone());
    let Some(shot_id) = shot_id else {
        draw_empty(app, ui);
        return;
    };
    let shot = match app.local.shot(&shot_id) {
        Some((_, _, s)) => s.clone(),
        None => {
            draw_empty(app, ui);
            return;
        }
    };
    let return_screen = app.run_return_screen;
    let is_fl2va = shot.mode != "Ref2VA";

    let first = shot
        .reference_image
        .clone()
        .or_else(|| app.input_images.first().cloned())
        .unwrap_or_else(|| "OK_033_00000.png".to_string());
    let last = shot
        .last_frame
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| first.clone());

    // ── Back row ──────────────────────────────────────────────────────────
    let mut back = false;
    ui.horizontal(|ui| {
        if widgets::ghost_button(
            ui,
            crate::i18n::tr(lang, "← Back to storyboard"),
            210.0,
            32.0,
        ) {
            back = true;
        }
    });
    if back {
        app.run_pending_shot_id = None;
        app.nav_to(return_screen);
        return;
    }
    ui.add_space(12.0);

    // ── Title + status chip ───────────────────────────────────────────────
    let title = format!(
        "Shot {:02} · {} · {} ({}s)",
        shot.number, shot.title, shot.mode, shot.duration
    );
    ui.painter().text(
        egui::pos2(ui.cursor().left(), ui.cursor().top() + 2.0),
        Align2::LEFT_TOP,
        &title,
        FontId::new(16.0, FontFamily::Proportional),
        color::text(),
    );
    let tone = status_tone(shot.status);
    let chip = Rect::from_min_size(
        egui::pos2(ui.cursor().left() + 220.0, ui.cursor().top() - 2.0),
        egui::vec2(96.0, 24.0),
    );
    ui.painter().rect_filled(chip, 12.0, tone.dim());
    ui.painter().rect_stroke(
        chip,
        12.0,
        Stroke::new(1.0, tone.accent().linear_multiply(0.5)),
        StrokeKind::Middle,
    );
    ui.painter().text(
        chip.center(),
        Align2::CENTER_CENTER,
        status_label(lang, shot.status),
        FontId::new(10.0, FontFamily::Proportional),
        tone.accent(),
    );
    ui.add_space(30.0);

    // ── Body: frames (left) + params (right) ──────────────────────────────
    let avail = ui.available_width();
    let left_w = (avail * 0.56).min(540.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
            draw_frame(app, ui, crate::i18n::tr(lang, "First frame"), &first, 0);
            if is_fl2va {
                ui.add_space(12.0);
                draw_frame(app, ui, crate::i18n::tr(lang, "Last frame"), &last, 1);
            }
        });
        ui.add_space(18.0);
        ui.vertical(|ui| {
            draw_params(app, ui, &shot, &first, &last);
        });
    });
    ui.add_space(18.0);

    // ── Action bar: Run / Stop / output ───────────────────────────────────
    draw_actions(app, ui, &shot_id, &shot);

    // Keep refreshing while the job is active so progress / status update.
    if shot.status == ShotStatus::Running || shot.status == ShotStatus::Queued {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }
}

/// No shot resolved — show a hint and a Back button.
fn draw_empty(app: &mut H3App, ui: &mut egui::Ui) {
    let lang = app.lang();
    let mut back = false;
    ui.horizontal(|ui| {
        if widgets::ghost_button(
            ui,
            crate::i18n::tr(lang, "← Back to storyboard"),
            210.0,
            32.0,
        ) {
            back = true;
        }
    });
    if back {
        app.run_pending_shot_id = None;
        app.nav_to(app.run_return_screen);
        return;
    }
    ui.add_space(40.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 120.0), Sense::hover());
    ui.painter().rect_filled(rect, 12.0, color::panel());
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tr(lang, "Ready to run — click Run to start"),
        FontId::new(12.0, FontFamily::Proportional),
        color::text3(),
    );
}

/// Draw one frame thumbnail panel (click → media viewer).
fn draw_frame(app: &mut H3App, ui: &mut egui::Ui, label: &str, filename: &str, seed: u32) {
    let w = ui.available_width().max(200.0);
    let h = 230.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
    ui.painter().rect_filled(rect, 12.0, color::panel());
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);

    let well = Rect::from_min_size(
        egui::pos2(rect.left() + 12.0, rect.top() + 34.0),
        egui::vec2(rect.width() - 24.0, rect.height() - 46.0),
    );
    let key = format!("shotrun-frame-{}", filename);
    app.request_image_bytes(&key, filename);
    if let Some(tex) = app.textures.peek(&key) {
        ui.painter().image(
            tex.id(),
            well,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        crate::placeholder::bamboo_scene(ui, well, 7 + seed);
    }
    ui.painter().rect_stroke(well, 8.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);

    ui.painter().text(
        egui::pos2(rect.left() + 14.0, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );
    ui.painter().text(
        egui::pos2(rect.right() - 14.0, rect.top() + 17.0),
        Align2::RIGHT_CENTER,
        filename,
        FontId::new(9.0, FontFamily::Monospace),
        color::text3(),
    );

    let resp = ui.interact(rect, ui.id().with(("shotrun-frame", seed)), Sense::click());
    if resp.hovered() {
        ui.painter().rect_stroke(
            rect,
            12.0,
            Stroke::new(1.6, color::indigo()),
            StrokeKind::Middle,
        );
    }
    if resp.clicked() {
        app.open_viewer(
            crate::media::ViewerSource::Input(filename.to_string()),
            filename.to_string(),
            crate::media::MediaKind::Image,
        );
    }
}

/// Right-hand panel: prompt + parameter summary (read-only).
fn draw_params(app: &mut H3App, ui: &mut egui::Ui, shot: &Shot, first: &str, last: &str) {
    let lang = app.lang();
    let w = ui.available_width().max(260.0);
    let h = 280.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
    ui.painter().rect_filled(rect, 12.0, color::panel());
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);

    ui.painter().text(
        egui::pos2(rect.left() + 16.0, rect.top() + 16.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "Prompt"),
        FontId::new(10.5, FontFamily::Proportional),
        color::text2(),
    );
    let prompt_text = if shot.prompt.trim().is_empty() {
        "(empty — the default prompt for this mode will be used)".to_string()
    } else {
        shot.prompt.clone()
    };
    let prompt_rect = Rect::from_min_size(
        egui::pos2(rect.left() + 16.0, rect.top() + 34.0),
        egui::vec2(rect.width() - 32.0, 64.0),
    );
    let mut pui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(prompt_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    pui.label(
        egui::RichText::new(&prompt_text)
            .size(11.0)
            .color(color::text()),
    );

    ui.painter().text(
        egui::pos2(rect.left() + 16.0, rect.top() + 112.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "Parameters"),
        FontId::new(10.5, FontFamily::Proportional),
        color::text2(),
    );
    let fps = 24u32;
    let num_frames = (shot.duration * fps).max(24);
    let rows: [(&str, String); 5] = [
        ("Mode", shot.mode.clone()),
        ("Duration", format!("{}s", shot.duration)),
        ("Resolution", "832 × 480".to_string()),
        ("FPS / Frames", format!("{} / {}", fps, num_frames)),
        ("Seed", "42".to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = rect.top() + 132.0 + i as f32 * 22.0;
        ui.painter().text(
            egui::pos2(rect.left() + 16.0, y),
            Align2::LEFT_CENTER,
            k,
            FontId::new(10.0, FontFamily::Proportional),
            color::text3(),
        );
        ui.painter().text(
            egui::pos2(rect.left() + 130.0, y),
            Align2::LEFT_CENTER,
            v,
            FontId::new(10.5, FontFamily::Proportional),
            color::text(),
        );
    }
    // First / last frame filenames at the bottom.
    let fy = rect.top() + 250.0;
    ui.painter().text(
        egui::pos2(rect.left() + 16.0, fy),
        Align2::LEFT_CENTER,
        &format!("first ↳ {}", short(first)),
        FontId::new(9.0, FontFamily::Monospace),
        color::text3(),
    );
    ui.painter().text(
        egui::pos2(rect.left() + 16.0, fy + 18.0),
        Align2::LEFT_CENTER,
        &format!("last  ↳ {}", short(last)),
        FontId::new(9.0, FontFamily::Monospace),
        color::text3(),
    );
    let _ = app;
}

/// Bottom action bar: Run (pending/failed/done), Stop + progress (queued/running).
fn draw_actions(app: &mut H3App, ui: &mut egui::Ui, shot_id: &str, shot: &Shot) {
    let lang = app.lang();
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 72.0), Sense::hover());
    ui.painter().rect_filled(rect, 12.0, color::panel());
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);

    match shot.status {
        ShotStatus::Queued | ShotStatus::Running => {
            // Progress bar + ratio text + Stop button.
            let ratio = progress_ratio(app, shot);
            let tone = status_tone(shot.status);
            let bar_rect = Rect::from_min_size(
                egui::pos2(rect.left() + 16.0, rect.top() + 24.0),
                egui::vec2((rect.width() - 220.0).max(120.0), 12.0),
            );
            widgets::progress_bar(ui, bar_rect, ratio, tone.accent(), 6.0);
            let pct = (ratio * 100.0).round() as u32;
            let stage = if shot.status == ShotStatus::Running {
                if let Some(pid) = shot.prompt_id.as_deref() {
                    if let Some(p) = app.ws_progress.get(pid) {
                        if p.max > 0.0 {
                            format!("{}% · running", pct)
                        } else {
                            "running…".to_string()
                        }
                    } else {
                        "running…".to_string()
                    }
                } else {
                    "starting…".to_string()
                }
            } else {
                "queued…".to_string()
            };
            ui.painter().text(
                egui::pos2(rect.left() + 16.0, rect.top() + 48.0),
                Align2::LEFT_CENTER,
                &stage,
                FontId::new(10.0, FontFamily::Proportional),
                color::text3(),
            );
            // Stop button.
            let stop_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 110.0, rect.top() + 22.0),
                egui::vec2(94.0, 30.0),
            );
            if stop_button(ui, ui.id().with(("shotrun-stop", shot_id)), stop_rect, crate::i18n::tr(lang, "Stop"))
            {
                app.stop_shot(shot_id);
            }
        }
        ShotStatus::Done => {
            ui.painter().text(
                egui::pos2(rect.left() + 16.0, rect.top() + 24.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr(lang, "Generation complete"),
                FontId::new(12.0, FontFamily::Proportional),
                color::teal(),
            );
            if let Some(out) = shot.output.as_deref() {
                let out_rect = Rect::from_min_size(
                    egui::pos2(rect.left() + 16.0, rect.top() + 44.0),
                    egui::vec2(rect.width() - 240.0, 18.0),
                );
                let resp = ui.interact(
                    out_rect,
                    ui.id().with(("shotrun-out", shot_id)),
                    Sense::click(),
                );
                let col = if resp.hovered() { color::indigo() } else { color::text3() };
                ui.painter().text(
                    out_rect.min,
                    Align2::LEFT_CENTER,
                    &format!("↳ {}", out),
                    FontId::new(9.5, FontFamily::Monospace),
                    col,
                );
                if resp.clicked() {
                    app.open_viewer(
                        crate::media::ViewerSource::Output(out.to_string()),
                        out.to_string(),
                        crate::media::kind_from_name(out),
                    );
                }
            }
            let run_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 230.0, rect.top() + 21.0),
                egui::vec2(110.0, 30.0),
            );
            if widgets::primary_button_at(ui, run_rect, crate::i18n::tr(lang, "Run again")) {
                app.run_shot(shot_id);
            }
        }
        _ => {
            // Pending / Failed — show the Run button.
            ui.painter().text(
                egui::pos2(rect.left() + 16.0, rect.top() + 24.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr(lang, "Ready to run — click Run to start"),
                FontId::new(11.5, FontFamily::Proportional),
                color::text2(),
            );
            let run_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 126.0, rect.top() + 21.0),
                egui::vec2(110.0, 30.0),
            );
            if widgets::primary_button_at(ui, run_rect, crate::i18n::tr(lang, "Run")) {
                app.run_shot(shot_id);
            }
        }
    }
}

fn progress_ratio(app: &H3App, shot: &Shot) -> f32 {
    if let Some(pid) = shot.prompt_id.as_deref() {
        if let Some(p) = app.ws_progress.get(pid) {
            if p.max > 0.0 {
                return (p.value / p.max).clamp(0.0, 1.0) as f32;
            }
        }
    }
    // Indeterminate pulse while queued / just-started.
    0.0
}

fn short(name: &str) -> String {
    name.chars().rev().take(28).collect::<String>().chars().rev().collect()
}

fn status_tone(status: ShotStatus) -> widgets::Tone {
    match status {
        ShotStatus::Done => widgets::Tone::Teal,
        ShotStatus::Running => widgets::Tone::Indigo,
        ShotStatus::Failed => widgets::Tone::Red,
        _ => widgets::Tone::Gray,
    }
}

fn status_label(lang: crate::i18n::Lang, status: ShotStatus) -> &'static str {
    match status {
        ShotStatus::Done => crate::i18n::tr(lang, "Done"),
        ShotStatus::Running => crate::i18n::tr(lang, "Running"),
        ShotStatus::Queued => crate::i18n::tr(lang, "Queued"),
        ShotStatus::Pending => crate::i18n::tr(lang, "Pending"),
        ShotStatus::Failed => crate::i18n::tr(lang, "Failed"),
    }
}

/// A red filled button drawn at an explicit rect (no widgets helper exists for
/// a destructive button). Returns true on click.
fn stop_button(ui: &mut egui::Ui, id: egui::Id, rect: Rect, label: &str) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    let fill = if resp.hovered() {
        Color32::from_rgb(0xC0, 0x39, 0x2B)
    } else {
        Color32::from_rgb(0xA9, 0x32, 0x26)
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(11.0, FontFamily::Proportional),
        Color32::WHITE,
    );
    resp.clicked()
}
