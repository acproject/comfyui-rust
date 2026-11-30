//! Multi-View Turnaround — 将人物切换为4视图.json

use egui::{Align2, Color32, FontId, FontFamily, Rect, Stroke, StrokeKind};
use crate::app::H3App;
use crate::theme::{color, typography};
use crate::widgets;
use super::{field_label, spec_table, node_row, input_embed, bottom_action, kv_row, panel_frame, two_col_widths, input_picker, back_chip, character_defaults, save_output_to_character};

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Pipeline · image workflow — step 2 of the combined flow (consumes transparent PNG)")).size(11.0));
    ui.add_space(8.0);
    back_chip(ui, app);
    ui.add_space(6.0);

    let (image, char_name, char_id) = character_defaults(app, true, "front_cutout.png");

    // 2-column layout: PIPELINE (input preview embedded bottom-right) + OUTPUT.
    // One explicit 14px gap; auto x-spacing is zeroed inside the horizontal so
    // the columns can't overflow the right edge.
    let (w_pipe, w_out) = two_col_widths(ui.available_width());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        // PIPELINE — input preview lives in the bottom-right slot of this panel.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_pipe - 80.0);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "PIPELINE"), color::amber());
                ui.add_space(10.0);

                node_row(ui, &[
                    ("LoadImage", tr(lang, "cutout"), widgets::Tone::Gray, false),
                    ("MultiViewPose", "Qwen-Image-Edit-2511", widgets::Tone::Amber, true),
                    ("ImageGrid", "2×2", widgets::Tone::Gray, false),
                    ("SaveImage", tr(lang, "per-view"), widgets::Tone::Gray, false),
                ]);

                ui.add_space(12.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "VIEWS")).size(9.5).strong());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for view in ["front", "side", "back", "top-down"] {
                        let view_label = tr(lang, view);
                        let w = widgets::est_text_width(view_label, 10.5) + 24.0;
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(w.max(64.0), 26.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 13.0f32, color::amber_dim());
                        ui.painter().rect_stroke(rect, 13.0f32, Stroke::new(1.0, color::amber().linear_multiply(0.5)), StrokeKind::Middle);
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, view_label, FontId::new(10.5, FontFamily::Proportional), color::amber());
                        ui.add_space(4.0);
                    }
                });

                ui.add_space(10.0);
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PARAMETERS")).size(9.5).strong());
                ui.add_space(4.0);
                let rows = vec![
                    (tr(lang, "subject lock"), tr(lang, "same face, hair, clothing").to_string()),
                    (tr(lang, "cfg"), "2.5".to_string()),
                    (tr(lang, "steps"), "40".to_string()),
                    (tr(lang, "grid"), "2 × 2".to_string()),
                    (tr(lang, "resolution"), "1226 × 832".to_string()),
                ];
                spec_table(ui, &rows);

                ui.add_space(4.0);
                ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Advanced ▸ lora / lora_strength (hidden)")).size(9.5));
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

                        ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "SAVE AS")).size(9.5).strong());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let merged = app.multiview_save_as == crate::workflows::SaveAs::Merged;
                            let seg_w = 118.0;
                            let (merged_rect, merged_resp) = ui.allocate_exact_size(egui::vec2(seg_w, 28.0), egui::Sense::click());
                            ui.painter().rect_filled(merged_rect, 14.0f32, if merged { color::amber() } else { color::card() });
                            ui.painter().rect_stroke(merged_rect, 14.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                            ui.painter().text(merged_rect.center(), Align2::CENTER_CENTER, tr(lang, "merged 2×2"), FontId::new(9.5, FontFamily::Proportional), if merged { color::on_accent() } else { color::text2() });
                            if merged_resp.clicked() { app.multiview_save_as = crate::workflows::SaveAs::Merged; }
                            ui.add_space(4.0);
                            let (perview_rect, perview_resp) = ui.allocate_exact_size(egui::vec2(seg_w, 28.0), egui::Sense::click());
                            ui.painter().rect_filled(perview_rect, 14.0f32, if !merged { color::amber() } else { color::card() });
                            ui.painter().rect_stroke(perview_rect, 14.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                            ui.painter().text(perview_rect.center(), Align2::CENTER_CENTER, tr(lang, "per-view"), FontId::new(9.5, FontFamily::Proportional), if !merged { color::on_accent() } else { color::text2() });
                            if perview_resp.clicked() { app.multiview_save_as = crate::workflows::SaveAs::PerView; }
                        });
                        ui.add_space(12.0);

                        if widgets::amber_button(ui, tr(lang, "Generate"), 220.0, 46.0) {
                            let p = crate::workflows::MultiViewParams {
                                image: image.clone(),
                                instructions: crate::workflows::DEFAULT_MULTI_INSTRUCTIONS.into(),
                                subject_guidance: crate::workflows::DEFAULT_MULTI_GUIDANCE.into(),
                                lora: crate::workflows::DEFAULT_LORA.into(),
                                lora_strength: 0.0,
                                negative_prompt: "anime, manga, cartoon, illustration, painting, sketch, watercolor, 3d render, cgi".into(),
                                model: "Qwen-Image-Edit-2511".into(),
                                cfg: 2.5,
                                steps: 40,
                                width: 1226,
                                height: 832,
                                seed: 42,
                                prefix: "h3_4view".into(),
                                save_as: app.multiview_save_as,
                            };
                            let graph = crate::workflows::multiview_workflow(&p);
                            app.submit_workflow(graph, tr(lang, "Multi-View"), crate::app::OutputSlot::Multiview);
                        }
                        ui.add_space(8.0);
                        ui.colored_label(color::text3(), tr(lang, "idle · est. 22s"));

                        ui.add_space(12.0);
                        input_picker(ui, app, &image, tr(lang, "Source"));
                    });

                    ui.add_space(8.0);

                    // Embedded INPUT preview (the former left column, now in the
                    // pipeline's bottom-right slot — the blue-box area).
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_width(w_prev);
                        input_embed(ui, app, "input-front-m", Some(&image), &char_name, &char_id,
                            tr(lang, "From Remove BG · transparent source (best result)"), color::amber(), true);
                    });
                });
            });
        });

        // OUTPUT
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w_out + 30.0);
            panel_frame().show(ui, |ui| {
                field_label(ui, tr(lang, "OUTPUT"), color::amber());
                ui.add_space(10.0);
                let mv_label = app.last_multiview.clone().unwrap_or_else(|| tr(lang, "awaiting output…").to_string());
                ui.colored_label(color::amber(), egui::RichText::new(&mv_label).monospace().size(13.0).strong());
                ui.add_space(8.0);

                // 2×2 view grid (left) + per-view list (right). Split the panel
                // width explicitly — if the grid took ui.available_width() it
                // would consume the whole row and push the per-view column off
                // the right edge (overflow → broken layout / scrollbars).
                let out_inner = ui.available_width();
                let w_grid = (out_inner * 0.58).max(200.0);
                let w_views = (out_inner - w_grid - 10.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.vertical(|ui| {
                        ui.set_width(w_grid);
                        ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "merged 2×2 (active)")).size(9.5));
                        ui.add_space(4.0);
                        let (grid, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 200.0), egui::Sense::hover());
                        // Real generated 4-view grid, once the server finishes rendering it.
                        // Key embeds the filename so a regenerate reloads the new frame.
                        let mv_file = app.last_multiview.clone();
                        let mv_key = format!("output-multiview|{}", mv_file.clone().unwrap_or_default());
                        if let Some(f) = &mv_file {
                            if !f.is_empty()
                                && app.textures.peek(&mv_key).is_none()
                                && !app.pending_inputs.contains(&mv_key)
                            {
                                app.request_output_bytes(&mv_key, f);
                            }
                        }
                        if let Some(tex) = app.textures.peek(&mv_key) {
                            ui.painter().image(tex.id(), grid, Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)), Color32::WHITE);
                        } else {
                            let views = ["front", "side", "back", "top"];
                            let cell_w = (grid.width() - 6.0) / 2.0;
                            let cell_h = (grid.height() - 6.0) / 2.0;
                            for (i, view) in views.iter().enumerate() {
                                let cx = grid.left() + (i % 2) as f32 * (cell_w + 6.0);
                                let cy = grid.top() + (i / 2) as f32 * (cell_h + 6.0);
                                let cell = Rect::from_min_size(egui::pos2(cx, cy), egui::vec2(cell_w, cell_h));
                                ui.painter().rect_filled(cell, 8.0f32, color::well());
                                ui.painter().rect_stroke(cell, 8.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                                ui.painter().circle_filled(egui::pos2(cell.center().x, cell.center().y - 8.0), 16.0, color::thumb());
                                ui.painter().circle_stroke(egui::pos2(cell.center().x, cell.center().y - 8.0), 16.0, Stroke::new(1.4, color::amber()));
                                let tag_rect = Rect::from_min_size(egui::pos2(cell.left() + 8.0, cell.top() + 8.0), egui::vec2(50.0, 17.0));
                                ui.painter().rect_filled(tag_rect, 8.0f32, color::amber_dim());
                                ui.painter().text(tag_rect.center(), Align2::CENTER_CENTER, tr(lang, view), FontId::new(9.5, FontFamily::Proportional), color::amber());
                            }
                        }
                    });

                    ui.add_space(10.0);

                    ui.vertical(|ui| {
                        ui.set_width(w_views);
                        ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "per-view individual")).size(9.5));
                        ui.add_space(4.0);
                        for file in ["v_front.png", "v_side.png", "v_back.png", "v_top.png"] {
                            let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
                            ui.painter().rect_filled(row, 6.0f32, color::well());
                            ui.painter().rect_stroke(row, 6.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                            ui.painter().circle_filled(egui::pos2(row.left() + 20.0, row.center().y), 7.0, color::thumb());
                            ui.painter().circle_stroke(egui::pos2(row.left() + 20.0, row.center().y), 7.0, Stroke::new(1.2, color::amber()));
                            ui.painter().text(egui::pos2(row.left() + 36.0, row.center().y), Align2::LEFT_CENTER, file, FontId::new(8.5, FontFamily::Monospace), color::text());
                            ui.painter().text(egui::pos2(row.right() - 8.0, row.center().y), Align2::RIGHT_CENTER, tr(lang, "↓ save"), FontId::new(8.0, FontFamily::Proportional), color::amber());
                            ui.add_space(4.0);
                        }
                    });
                });

                ui.add_space(10.0);
                let merged_dims = if app.last_multiview.is_some() { tr(lang, "actual").to_string() } else { "1226×832".to_string() };
                kv_row(ui, tr(lang, "merged"), &format!("{} · {}", mv_label, merged_dims), color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "per-view"), "v_front/side/back/top.png", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "model"), "Qwen-Image-Edit-2511", color::text());
                ui.add_space(2.0);
                kv_row(ui, tr(lang, "source"), tr(lang, "front_cutout.png (transparent)"), color::text());

                ui.add_space(12.0);
                // Save only the real captured output filename. The per-view
                // entries above are visual placeholders; the server actually
                // emits `h3_4view_NNNNN.png`, so writing v_*.png would create
                // broken, unviewable asset references.
                if bottom_action(ui, tr(lang, "↓  Save merged to assets"), color::amber()) {
                    let mv = app.last_multiview.clone();
                    match mv {
                        Some(f) => {
                            let role = match app.multiview_save_as {
                                crate::workflows::SaveAs::Merged => "4view",
                                _ => "per-view",
                            };
                            if save_output_to_character(app, &f, role, "multi_view") {
                                app.toast_success(tf(lang, "Saved 4-view → {}", &[&f, &char_name]).to_string());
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
