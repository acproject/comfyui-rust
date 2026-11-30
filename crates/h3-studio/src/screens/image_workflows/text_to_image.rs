//! Text-to-Image — pure text → image with Qwen-Image 2.1 (no reference input).
//!
//! Same 2-column layout as the other image workflows: PIPELINE (prompt + params
//! + generate) on the left, OUTPUT preview on the right. There is no source
//! image, so the pipeline column carries its content full-width instead of
//! embedding an input preview.

use egui::Color32;
use crate::app::H3App;
use crate::theme::color;
use crate::widgets;
use super::{field_label, spec_table, node_row, output_preview, bottom_action, kv_row, panel_frame, two_col_widths, back_chip, character_defaults, save_output_to_character};

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Text-to-Image · pure text generation with Qwen-Image 2.1 — no reference image")).size(11.0));
    ui.add_space(8.0);
    back_chip(ui, app);
    ui.add_space(6.0);

    // char_name / char_id only feed the save-to-assets toast; T2I has no input.
    let (_, char_name, _) = character_defaults(app, false, "");

    // 2-column layout: PIPELINE + OUTPUT.
    let (w_pipe, w_out) = two_col_widths(ui.available_width());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // PIPELINE — prompt + params + generate (full-width, no input image).
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_pipe);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "PIPELINE"), color::purple());
                ui.add_space(10.0);

                node_row(ui, &[
                    ("QwenImagePipeline", "Qwen-Image-2.1", widgets::Tone::Purple, true),
                    ("SaveImage", "PNG", widgets::Tone::Gray, false),
                ]);

                ui.add_space(14.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PROMPT")).size(9.5).strong());
                ui.add_space(4.0);
                let _ = ui.add(
                    egui::TextEdit::multiline(&mut app.t2i_prompt)
                        .desired_rows(5)
                        .frame(false)
                        .margin(egui::Margin::same(6))
                        .font(egui::TextStyle::Body)
                        .text_color(color::text())
                        .background_color(Color32::TRANSPARENT)
                        .hint_text(tr(lang, "Enter text-to-image prompt…")),
                );

                ui.add_space(10.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PARAMETERS")).size(9.5).strong());
                ui.add_space(6.0);
                let rows = vec![
                    (tr(lang, "model"), "Qwen-Image-2.1".to_string()),
                    (tr(lang, "cfg"), "6.5".to_string()),
                    (tr(lang, "steps"), "40".to_string()),
                    (tr(lang, "resolution"), "1024 × 1024".to_string()),
                    (tr(lang, "seed"), "42".to_string()),
                ];
                spec_table(ui, &rows);

                ui.add_space(4.0);
                ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Advanced ▸ negative prompt (hidden)")).size(9.5));
                ui.add_space(12.0);

                if widgets::purple_button(ui, tr(lang, "Generate"), 220.0, 46.0) {
                    let prompt = if app.t2i_prompt.trim().is_empty() {
                        crate::workflows::DEFAULT_T2I_PROMPT.to_string()
                    } else {
                        app.t2i_prompt.clone()
                    };
                    let p = crate::workflows::T2IParams {
                        prompt,
                        negative_prompt: crate::workflows::DEFAULT_T2I_NEGATIVE.to_string(),
                        model: "Qwen-Image-2.1".into(),
                        cfg: 6.5,
                        steps: 40,
                        width: 1024,
                        height: 1024,
                        seed: 42,
                        prefix: "h3_t2i".into(),
                    };
                    let graph = crate::workflows::text_to_image_workflow(&p);
                    app.submit_workflow(graph, tr(lang, "Text to Image"), crate::app::OutputSlot::T2I);
                }
                ui.add_space(8.0);
                ui.colored_label(color::text3(), tr(lang, "idle · est. 12s"));
            });
        });

        // OUTPUT
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_out);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "OUTPUT"), color::purple());
                ui.add_space(10.0);
                let last_t2i = app.last_t2i.clone();
                let has_t2i = last_t2i.is_some();
                let t2i_file = last_t2i.clone().unwrap_or_else(|| tr(lang, "awaiting output…").to_string());
                ui.colored_label(color::purple(), egui::RichText::new(&t2i_file).monospace().size(13.0).strong());
                ui.add_space(8.0);

                // Texture key embeds the real filename so a regenerate reloads
                // instead of showing a stale cached frame.
                let preview_key = format!("output-t2i|{}", last_t2i.clone().unwrap_or_default());
                output_preview(ui, app, &preview_key, last_t2i.as_deref(), false);

                ui.add_space(10.0);
                kv_row(ui, tr(lang, "size"), "1024 × 1024", color::text());
                ui.add_space(2.0);
                let file_size = if has_t2i { tr(lang, "actual").to_string() } else { "PNG · 1.6 MB".to_string() };
                kv_row(ui, tr(lang, "file"), &format!("{} · {}", t2i_file, file_size), color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "model"), "Qwen-Image-2.1", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "pipeline"), "text-to-image", color::text());

                ui.add_space(12.0);
                if bottom_action(ui, tr(lang, "↓  Save to project assets"), color::purple()) {
                    let t2i = app.last_t2i.clone();
                    match t2i {
                        Some(t2i_file) => {
                            if save_output_to_character(app, &t2i_file, "t2i", "text_to_image") {
                                app.toast_success(tf(lang, "Saved {} → {}", &[&t2i_file, &char_name]).to_string());
                            } else {
                                app.toast_warning(tr(lang, "Select a character first").to_string());
                            }
                        }
                        None => app.toast_warning(tr(lang, "Generate first").to_string()),
                    }
                }
            });
        });
    });
}
