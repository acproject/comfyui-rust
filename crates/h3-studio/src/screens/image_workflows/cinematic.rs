//! Cinematic from Reference — 参卡图生成电影画质图.json

use egui::{Align2, Color32, FontId, FontFamily, Rect, Stroke, StrokeKind};
use crate::app::H3App;
use crate::theme::{color, typography};
use crate::widgets;
use super::{field_label, spec_table, node_row, input_panel, output_preview, bottom_action, kv_row, panel_frame, input_picker, back_chip, character_defaults, save_output_to_character};

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Pipeline · image workflow — runs in parallel with the combined flow")).size(11.0));
    ui.add_space(8.0);
    back_chip(ui, app);
    ui.add_space(6.0);

    let (image, char_name, char_id) = character_defaults(app, false, "front.png");

    let total_w = ui.available_width();
    let w_in = total_w * 0.27;
    let w_pipe = total_w * 0.40;
    let w_out = total_w - w_in - w_pipe - 28.0;
    ui.horizontal(|ui| {
        // INPUT
        ui.vertical(|ui| {
            ui.set_width(w_in);
            panel_frame().show(ui, |ui| {
                input_panel(ui, app, "input-front-c", Some(&image), &char_name, &char_id, tr(lang, "Reference card · clothing & styling locked"), tr(lang, "INPUT"), color::indigo(), false);
            });
        });

        // PIPELINE
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.set_width(w_pipe);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "PIPELINE"), color::indigo());
                ui.add_space(10.0);

                node_row(ui, &[
                    ("LoadImage", tr(lang, "ref card"), widgets::Tone::Gray, false),
                    ("QwenImagePipeline", "Qwen-Image-2.1", widgets::Tone::Indigo, true),
                    ("SaveImage", "1344×768", widgets::Tone::Gray, false),
                ]);

                ui.add_space(14.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PROMPT")).size(9.5).strong());
                ui.add_space(4.0);
                let _ = ui.add(
                    egui::TextEdit::multiline(&mut app.cine_prompt)
                        .desired_rows(4)
                        .frame(false)
                        .margin(egui::Margin::same(6))
                        .font(egui::TextStyle::Body)
                        .text_color(color::text())
                        .background_color(Color32::TRANSPARENT)
                        .hint_text(tr(lang, "Enter cinematic prompt…")),
                );

                ui.add_space(10.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PARAMETERS")).size(9.5).strong());
                ui.add_space(6.0);
                let rows = vec![
                    (tr(lang, "model"), "Qwen-Image-2.1".to_string()),
                    (tr(lang, "cfg"), "6.5".to_string()),
                    (tr(lang, "steps"), "40".to_string()),
                    (tr(lang, "resolution"), "1344 × 768".to_string()),
                    (tr(lang, "seed"), "42".to_string()),
                ];
                spec_table(ui, &rows);

                ui.add_space(4.0);
                ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Advanced ▸ negative prompt / subject-lock strength (hidden)")).size(9.5));
                ui.add_space(10.0);

                if widgets::primary_button(ui, tr(lang, "Generate"), 220.0, 46.0) {
                    let prompt = if app.cine_prompt.trim().is_empty() { crate::workflows::DEFAULT_CINE_PROMPT.to_string() } else { app.cine_prompt.clone() };
                    let p = crate::workflows::CinematicParams {
                        image: image.clone(),
                        prompt,
                        negative_prompt: crate::workflows::DEFAULT_CINE_NEGATIVE.to_string(),
                        model: "Qwen-Image-2.1".into(),
                        cfg: 6.5,
                        steps: 40,
                        width: 1344,
                        height: 768,
                        seed: 42,
                        prefix: "h3_cinematic".into(),
                    };
                    let graph = crate::workflows::cinematic_workflow(&p);
                    app.submit_workflow(graph, tr(lang, "Cinematic"));
                }
                ui.add_space(8.0);
                ui.colored_label(color::text3(), tr(lang, "queued · est. 14s"));

                ui.add_space(12.0);
                input_picker(ui, app, &image, tr(lang, "Source"));
            });
        });

        // OUTPUT
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.set_width(w_out);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "OUTPUT"), color::indigo());
                ui.add_space(10.0);
                ui.colored_label(color::indigo(), egui::RichText::new("cinematic_bamboo.png").monospace().size(13.0).strong());
                ui.add_space(8.0);

                // preview well (bamboo scene + amber glow)
                let cine_preview = app.last_cinematic.clone().unwrap_or_default();
                output_preview(ui, app, "output-cinematic", if cine_preview.is_empty() { None } else { Some(&cine_preview) }, true);

                ui.add_space(10.0);
                kv_row(ui, tr(lang, "size"), "1344 × 768", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "file"), "PNG · 3.4 MB", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "model"), "Qwen-Image-2.1", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "parallel"), tr(lang, "independent of chain"), color::text());

                ui.add_space(12.0);
                if bottom_action(ui, tr(lang, "↓  Save to project assets"), color::indigo()) {
                    let cine_file = app.last_cinematic.clone().unwrap_or_else(|| "cinematic_bamboo.png".to_string());
                    if save_output_to_character(app, &cine_file, "cinematic", "cinematic") {
                        app.toast_success(tf(lang, "Saved {} → {}", &[&cine_file, &char_name]).to_string());
                    } else {
                        app.toast_warning(tr(lang, "Select a character first").to_string());
                    }
                }
            });
        });
    });
}
