//! Remove Background — 去背景.json (LoadImage → RemoveBackground → SaveImage).

use egui::{Color32, Stroke, StrokeKind};
use crate::app::H3App;
use crate::theme::{color, typography};
use crate::widgets;
use super::{field_label, spec_table, node_row, input_embed, output_preview, bottom_action, kv_row, panel_frame, two_col_widths, input_picker, back_chip, character_defaults, save_output_to_character};

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Pipeline · image workflow — run standalone or as step 1 of the combined flow")).size(11.0));
    ui.add_space(8.0);
    back_chip(ui, app);
    ui.add_space(6.0);

    let (image, char_name, char_id) = character_defaults(app, false, "front.png");

    // 2-column layout: PIPELINE (input preview embedded bottom-right) + OUTPUT.
    let (w_pipe, w_out) = two_col_widths(ui.available_width());
    ui.horizontal(|ui| {
        // Drive the inter-column gap from explicit add_space (no auto x-spacing),
        // otherwise the global 8px x-spacing would push the OUTPUT column over
        // the right edge.
        ui.spacing_mut().item_spacing.x = 0.0;

        // PIPELINE — input preview lives in the bottom-right slot of this panel.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_pipe - 80.0);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "PIPELINE"), color::teal());
                ui.add_space(10.0);

                // node row (LoadImage → RemoveBackground → SaveImage)
                node_row(ui, &[
                    ("LoadImage", tr(lang, "load source"), widgets::Tone::Gray, false),
                    ("RemoveBackground", "bria-rmbg", widgets::Tone::Teal, true),
                    ("SaveImage", "PNG · RGBA", widgets::Tone::Gray, false),
                ]);

                ui.add_space(14.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PARAMETERS")).size(9.5).strong());
                ui.add_space(6.0);
                let rows = vec![
                    (tr(lang, "model"), "bria-rmbg".to_string()),
                    (tr(lang, "output format"), "PNG · RGBA".to_string()),
                    (tr(lang, "resolution"), "1024 × 1024".to_string()),
                    (tr(lang, "alpha matting"), "auto".to_string()),
                ];
                spec_table(ui, &rows);

                ui.add_space(4.0);
                ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Advanced ▸ threshold / feather / foreground erosion (hidden)")).size(9.5));
                ui.add_space(12.0);

                // Bottom split: left = generate controls, right = embedded INPUT preview.
                let inner = ui.available_width();
                let w_prev = (inner * 0.40).max(200.0);
                let w_ctrl = inner - w_prev - 8.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(w_ctrl);

                        if widgets::teal_button(ui, tr(lang, "Generate"), 220.0, 46.0) {
                            let graph = crate::workflows::remove_background_workflow(&image, "h3_bg", "bria-rmbg");
                            app.submit_workflow(graph, tr(lang, "Remove BG"), crate::app::OutputSlot::Cutout);
                        }
                        ui.add_space(8.0);
                        ui.colored_label(color::text3(), tr(lang, "last run 2m ago · 0.8s"));

                        ui.add_space(12.0);
                        input_picker(ui, app, &image, tr(lang, "Source"));
                    });

                    ui.add_space(8.0);

                    // Embedded INPUT preview (the former left column, now in the
                    // pipeline's bottom-right slot — the blue-box area).
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(w_prev);
                        input_embed(ui, app, "input-front", Some(&image), &char_name, &char_id,
                            tr(lang, "Source character · front reference shot"), color::teal(), false);
                    });
                });
            });
        });

        // OUTPUT
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_out+50.0);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "OUTPUT"), color::teal());
                ui.add_space(10.0);
                let last_cutout = app.last_cutout.clone();
                let has_cutout = last_cutout.is_some();
                let cutout_file = last_cutout.clone().unwrap_or_else(|| tr(lang, "awaiting output…").to_string());
                ui.colored_label(color::teal(), egui::RichText::new(&cutout_file).monospace().size(13.0).strong());
                ui.add_space(8.0);

                // Texture key embeds the real filename so a regenerate reloads
                // instead of showing a stale cached frame.
                let preview_key = format!("output-cutout|{}", last_cutout.clone().unwrap_or_default());
                output_preview(ui, app, &preview_key, last_cutout.as_deref(), false);

                ui.add_space(10.0);
                let file_size = if has_cutout { tr(lang, "actual").to_string() } else { "PNG · 1.2 MB".to_string() };
                kv_row(ui, tr(lang, "size"), "1024 × 1024 · RGBA", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "file"), &format!("{} · {}", cutout_file, file_size), color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "pipeline"), "RemoveBackground", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "feeds"), tr(lang, "→ Multi-View (step 2)"), color::teal());

                ui.add_space(12.0);
                if bottom_action(ui, tr(lang, "↓  Save to project assets"), color::teal()) {
                    let cutout = app.last_cutout.clone();
                    match cutout {
                        Some(cutout_file) => {
                            if save_output_to_character(app, &cutout_file, "cutout", "remove_bg") {
                                app.toast_success(tf(lang, "Saved {} → {}", &[&cutout_file, &char_name]).to_string());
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
