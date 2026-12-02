//! Reference assets — import zone, filters, server asset grid with previews.
//!
//! Layout follows the `05-reference-assets.svg` design mockup: a 3-column
//! asset library grid showing 15 cards per page (5 rows × 3 cols), with a
//! centered pagination + quick-jump bar beneath the grid.


use egui::{Align2, Color32, FontId, FontFamily, Rect, Sense, Stroke, StrokeKind};
use crate::app::{H3App};
use crate::theme::{color};
use crate::widgets;

/// Small clickable pill used for filter rows. Returns true on click.
fn click_pill(ui: &mut egui::Ui, rect: Rect, id: egui::Id, label: &str, active: bool) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    let hover = resp.hovered() && !active;
    ui.painter().rect_filled(rect, 10.0f32, if active { color::indigo_dim() } else if hover { color::card() } else { Color32::TRANSPARENT });
    ui.painter().rect_stroke(rect, 10.0f32, Stroke::new(1.0, if active || hover { color::indigo() } else { color::border() }), StrokeKind::Middle);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::new(9.5, FontFamily::Proportional), if active { color::indigo() } else { color::text2() });
    resp.clicked()
}

/// Small square-ish pagination button. `active` = indigo filled (current page
/// or primary action); `disabled` greys it out and swallows clicks.
fn pager_button(ui: &mut egui::Ui, label: &str, w: f32, h: f32, active: bool, disabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let hov = resp.hovered() && !disabled && !active;
    let fill = if active { color::indigo() } else if hov { color::card() } else { color::well() };
    let stroke_c = if active || hov { color::indigo() } else { color::border() };
    ui.painter().rect_filled(rect, 5.0f32, fill);
    ui.painter().rect_stroke(rect, 5.0f32, Stroke::new(1.0, stroke_c), StrokeKind::Middle);
    let tcol = if active { color::on_accent() } else if disabled { color::text3() } else { color::text2() };
    let size = if label.chars().count() > 1 { 11.0 } else { 12.5 };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::new(size, FontFamily::Proportional), tcol);
    resp.clicked() && !disabled
}

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    let lang = app.lang();
    // 18px left gutter is applied centrally in crate::screens::draw.
    draw_content(app, ui, lang);
}

fn draw_content(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang) {
    use crate::i18n::{tr, tf};
    // Intro line
    ui.colored_label(color::text3(), tr(lang, "Drag & drop to import · assign reference roles explicitly"));
    ui.add_space(14.0);

    // Default grid height = 4 rows of cards (150px card + 12px row gap = 648px),
    // so at the current resolution the page fills exactly without a scrollbar.
    // The inner ScrollArea is kept so a shorter window still scrolls instead of
    // clipping; the shared page-level scroll (crate::screens::draw) covers the rest.
    let rows_h: f32 = 4.0 * (150.0 + 12.0);
    let grid_h = rows_h.min((ui.available_height() - 150.0).max(260.0));

    ui.horizontal(|ui| {
        // IMPORT ZONE
        ui.vertical(|ui| {
            let (zone, resp) = ui.allocate_exact_size(egui::vec2(340.0, 260.0), egui::Sense::click());
            ui.painter().rect_filled(zone, 12.0f32, color::panel());
            ui.painter().rect_stroke(zone, 12.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
            ui.painter().text(egui::pos2(zone.left() + 20.0, zone.top() + 24.0), Align2::LEFT_CENTER, tr(lang, "IMPORT ZONE"), FontId::new(10.5, FontFamily::Proportional), color::text2());
            let drop = Rect::from_min_size(egui::pos2(zone.left() + 20.0, zone.top() + 44.0), egui::vec2(300.0, 150.0));
            ui.painter().rect_filled(drop, 10.0f32, color::bg());
            // dashed border (simulated with segments)
            let dash = 8.0;
            let gap = 8.0;
            let stroke = Stroke::new(1.6, color::indigo().linear_multiply(0.8));
            for x in (drop.left() as i32..drop.right() as i32).step_by((dash + gap) as usize) {
                let x0 = x as f32;
                let x1 = (x0 + dash).min(drop.right());
                ui.painter().line_segment([egui::pos2(x0, drop.top()), egui::pos2(x1, drop.top())], stroke);
                ui.painter().line_segment([egui::pos2(x0, drop.bottom()), egui::pos2(x1, drop.bottom())], stroke);
            }
            for y in (drop.top() as i32..drop.bottom() as i32).step_by((dash + gap) as usize) {
                let y0 = y as f32;
                let y1 = (y0 + dash).min(drop.bottom());
                ui.painter().line_segment([egui::pos2(drop.left(), y0), egui::pos2(drop.left(), y1)], stroke);
                ui.painter().line_segment([egui::pos2(drop.right(), y0), egui::pos2(drop.right(), y1)], stroke);
            }
            ui.painter().text(drop.center(), Align2::CENTER_CENTER, tr(lang, "Drag & Drop Files"), FontId::new(13.0, FontFamily::Proportional), color::text());
            ui.painter().text(egui::pos2(drop.center().x, drop.bottom() - 24.0), Align2::CENTER_CENTER, tr(lang, "Supported: images, video, audio, pose, depth"), FontId::new(9.5, FontFamily::Proportional), color::text3());
            ui.painter().text(egui::pos2(zone.left() + 22.0, zone.bottom() - 18.0), Align2::LEFT_CENTER, tr(lang, "Files import as assets only · role assigned by user"), FontId::new(9.5, FontFamily::Proportional), color::text3());

            if resp.clicked() || resp.drag_started() {
                if let Some(path) = rfd::FileDialog::new().add_filter("images", &["png", "jpg", "jpeg", "webp"]).add_filter("all", &["*"]).pick_file() {
                    if let Ok(bytes) = std::fs::read(&path) {
                        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("upload.png").to_string();
                        let toast_name = filename.clone();
                        let client = app.client.clone();
                        let project_id = app.local.selected_project_id.clone();
                        std::thread::spawn(move || {
                            let _ = client.upload_asset(bytes, &filename, project_id.as_deref());
                        });
                        app.set_toast(tf(lang, "Imported {} (uploading → Assets server)", &[&toast_name]));
                    }
                }
            }

            // filters
            let (filters, _) = ui.allocate_exact_size(egui::vec2(340.0, 170.0), egui::Sense::hover());
            ui.painter().rect_filled(filters, 12.0f32, color::panel());
            ui.painter().rect_stroke(filters, 12.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
            ui.painter().text(egui::pos2(filters.left() + 20.0, filters.top() + 24.0), Align2::LEFT_CENTER, tr(lang, "FILTERS"), FontId::new(10.0, FontFamily::Proportional), color::text2());
            // Type filter — clickable pills
            let ty = filters.top() + 52.0;
            ui.painter().text(egui::pos2(filters.left() + 20.0, ty), Align2::LEFT_CENTER, tr(lang, "Type:"), FontId::new(10.5, FontFamily::Proportional), color::text2());
            let mut px = filters.left() + 62.0;
            for (i, opt) in ["All", "Images", "Video", "Audio"].iter().enumerate() {
                let w = widgets::est_text_width(tr(lang, opt), 9.5) + 18.0;
                let r = Rect::from_min_size(egui::pos2(px, ty - 11.0), egui::vec2(w, 22.0));
                let active = if i == 0 { app.ui.asset_type_filter.is_empty() } else { app.ui.asset_type_filter == *opt };
                if click_pill(ui, r, ui.id().with(("f-type", i)), tr(lang, opt), active) {
                    app.ui.asset_type_filter = if i == 0 { String::new() } else { opt.to_string() };
                    app.ui.asset_page = 1;
                }
                px += w + 6.0;
            }
            // Role filter — clickable pills
            let ry = filters.top() + 76.0;
            ui.painter().text(egui::pos2(filters.left() + 20.0, ry), Align2::LEFT_CENTER, tr(lang, "Role:"), FontId::new(10.5, FontFamily::Proportional), color::text2());
            let mut px = filters.left() + 62.0;
            for (i, opt) in ["All", "Character", "Identity", "Costume"].iter().enumerate() {
                let w = widgets::est_text_width(tr(lang, opt), 9.5) + 18.0;
                let r = Rect::from_min_size(egui::pos2(px, ry - 11.0), egui::vec2(w, 22.0));
                let active = if i == 0 { app.ui.asset_role_filter.is_empty() } else { app.ui.asset_role_filter == *opt };
                if click_pill(ui, r, ui.id().with(("f-role", i)), tr(lang, opt), active) {
                    app.ui.asset_role_filter = if i == 0 { String::new() } else { opt.to_string() };
                    app.ui.asset_page = 1;
                }
                px += w + 6.0;
            }
            // Project filter — narrows the grid to one project's assets (or
            // all projects). This is a non-persisting view filter, separate
            // from the active working project. New uploads/generations are
            // tagged with the *active* project (app.local.selected_project_id).
            let py = filters.top() + 100.0;
            ui.painter().text(egui::pos2(filters.left() + 20.0, py), Align2::LEFT_CENTER, tr(lang, "Project:"), FontId::new(10.5, FontFamily::Proportional), color::text2());
            let pr = Rect::from_min_size(egui::pos2(filters.left() + 86.0, py - 12.0), egui::vec2(234.0, 24.0));
            let _ = ui.allocate_ui_at_rect(pr, |ui| {
                let projects: Vec<(String, String)> = app
                    .local
                    .projects
                    .iter()
                    .map(|p| (p.id.clone(), p.name.clone()))
                    .collect();
                let mut sel = app.ui.asset_project_filter.clone();
                let sel_name = sel
                    .as_deref()
                    .and_then(|id| projects.iter().find(|(i, _)| i == id).map(|(_, n)| n.clone()))
                    .unwrap_or_else(|| tr(lang, "All projects").to_string());
                egui::ComboBox::from_id_salt("asset-project")
                    .selected_text(sel_name)
                    .width(234.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut sel, None, tr(lang, "All projects").to_string());
                        for (id, name) in &projects {
                            ui.selectable_value(&mut sel, Some(id.clone()), name.as_str());
                        }
                    });
                if sel != app.ui.asset_project_filter {
                    app.ui.asset_project_filter = sel;
                    app.ui.asset_page = 1;
                }
            });
        });

        // Asset library
        ui.add_space(14.0);
        ui.vertical(|ui| {
            struct Card {
                id: i64,
                key: String,
                name: String,
                role: String,
                accent: Color32,
                rel_path: String,
                audio: bool,
                asset_type: String,
                tags: Vec<String>,
                project_id: Option<String>,
            }

            // ---- Build the candidate list from real server data ----
            // `app.assets` is refreshed by the background poll
            // (`GET /assets?limit=500` → `{"assets": [...]}`). There is no
            // mock fallback: an empty list means the server has no assets (or
            // is not connected), which the empty-state UI below reflects.
            let assets_arr = app.assets.get("assets").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let mut candidates: Vec<Card> = Vec::new();
            for asset in assets_arr.iter() {
                let id = asset.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                let at = asset
                    .get("asset_type")
                    .and_then(|t| t.as_str())
                    .unwrap_or("image")
                    .to_string();
                let tags: Vec<String> = asset
                    .get("tags")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|t| t.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                candidates.push(Card {
                    id,
                    key: format!("asset-{}", id),
                    name: asset
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("asset")
                        .to_string(),
                    role: at.clone(),
                    accent: accent_of_type(&at),
                    rel_path: asset
                        .get("relative_path")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    audio: at == "audio",
                    asset_type: at,
                    tags,
                    project_id: asset
                        .get("project_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                });
            }

            let type_filter = app.ui.asset_type_filter.clone();
            let role_filter = app.ui.asset_role_filter.clone();
            let project_filter = app.ui.asset_project_filter.clone();
            let mut filtered: Vec<Card> = candidates
                .into_iter()
                .filter(|c| {
                    type_matches(&type_filter, &c.asset_type)
                        && role_matches(&role_filter, &c.tags)
                        && project_filter
                            .as_deref()
                            .map(|pid| c.project_id.as_deref() == Some(pid))
                            .unwrap_or(true)
                })
                .collect();
            let total = filtered.len();

            let page_size = app.ui.asset_page_size.max(1);
            let total_pages = ((total + page_size - 1) / page_size).max(1);
            if app.ui.asset_page == 0 {
                app.ui.asset_page = 1;
            }
            if app.ui.asset_page > total_pages {
                app.ui.asset_page = total_pages;
            }
            let page = app.ui.asset_page;
            let start = (page - 1) * page_size;
            let page_cards: Vec<Card> = filtered.drain(start..).take(page_size).collect();

            // header
            let (header, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), egui::Sense::hover());
            ui.painter().rect_filled(header, 8.0f32, color::card());
            ui.painter().text(egui::pos2(header.left() + 18.0, header.center().y), Align2::LEFT_CENTER, tr(lang, "ASSET LIBRARY"), FontId::new(10.5, FontFamily::Proportional), color::text());
            ui.painter().text(egui::pos2(header.right() - 18.0, header.center().y), Align2::RIGHT_CENTER, &tf(lang, "{} assets · sorted by project", &[&total.to_string()]), FontId::new(10.5, FontFamily::Proportional), color::text3());
            ui.add_space(12.0);

            // Kick off texture loads for this page's real assets.
            for card in &page_cards {
                if !card.rel_path.is_empty() && app.textures.peek(&card.key).is_none() {
                    app.request_asset_bytes(&card.key, &card.rel_path);
                }
            }

            // Empty state when the active filters match nothing.
            if page_cards.is_empty() {
                let (empty, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 120.0),
                    egui::Sense::hover(),
                );
                ui.painter().text(
                    empty.center(),
                    Align2::CENTER_CENTER,
                    tr(lang, "No assets match the current filters"),
                    FontId::new(12.0, FontFamily::Proportional),
                    color::text3(),
                );
            }

            // project_id → display name, for the per-card project tag.
            let project_names: std::collections::HashMap<String, String> = app
                .local
                .projects
                .iter()
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect();
            let mut picked_asset: Option<String> = None;
            // (asset id, texture key, display name) collected when a card's
            // delete × is clicked — handled after the grid to avoid borrow
            // conflicts inside the nested closures.
            let mut picked_delete: Option<(i64, String, String)> = None;
            // Allocate a fixed-height region for the grid (capped at 768px,
            // and at the available window height) so the grid scrolls
            // internally and the header + pagination stay visible. An explicit
            // allocation is required because a bare ScrollArea inside
            // `ui.horizontal` does not expand the row beyond the left column.
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), grid_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(grid_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let grid_w = (ui.available_width() - 2.0 * 12.0) / 3.0;
                            for row in page_cards.chunks(3) {
                                ui.horizontal(|ui| {
                                    for card in row {
                                        let accent = card.accent;
                                        let (rect, response) = ui.allocate_exact_size(egui::vec2(grid_w - 12.0, 150.0), egui::Sense::click());
                                        let hov = response.hovered();
                                        let is_sel = app.ui.selected_asset.as_deref() == Some(card.key.as_str());
                                        ui.painter().rect_filled(rect, 10.0f32, if hov { color::card() } else { color::panel() });
                                        ui.painter().rect_stroke(rect, 10.0f32, Stroke::new(if is_sel { 1.6 } else { 1.0 }, if is_sel { color::indigo() } else { color::border() }), StrokeKind::Middle);
                                        ui.painter().rect_filled(Rect::from_min_size(rect.min, egui::vec2(rect.width(), 4.0)), 3.0f32, accent);
                                        // Project tag (top-left) — shows which project this asset belongs to.
                                        if let Some(pname) = card.project_id.as_deref().and_then(|pid| project_names.get(pid)) {
                                            let tag = truncate(pname, 16);
                                            let tw = widgets::est_text_width(&tag, 9.0) + 12.0;
                                            let tag_rect = Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.top() + 10.0), egui::vec2(tw, 16.0));
                                            ui.painter().rect_filled(tag_rect, 4.0f32, color::indigo().linear_multiply(0.28));
                                            ui.painter().text(tag_rect.center(), Align2::CENTER_CENTER, &tag, FontId::new(9.0, FontFamily::Proportional), color::text());
                                        }
                                        let thumb = Rect::from_min_size(egui::pos2(rect.left() + 10.0, rect.top() + 14.0), egui::vec2(rect.width() - 20.0, 100.0));
                                        if let Some(tex) = app.textures.peek(&card.key) {
                                            ui.painter().rect_filled(thumb, 6.0f32, color::thumb());
                                            ui.painter().image(tex.id(), thumb, Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)), color::text());
                                        } else if card.audio {
                                            ui.painter().rect_filled(thumb, 6.0f32, color::well());
                                            for k in 0..24 {
                                                let bx = thumb.left() + 14.0 + (k as f32) * (thumb.width() - 28.0) / 24.0;
                                                let bh = 8.0 + ((k * 37) % 21) as f32;
                                                ui.painter().rect_filled(Rect::from_min_size(egui::pos2(bx, thumb.center().y - bh / 2.0), egui::vec2(3.5, bh)), 2.0f32, accent.linear_multiply(0.85));
                                            }
                                        } else {
                                            crate::placeholder::silhouette(ui, thumb, accent);
                                        }
                                        ui.painter().text(egui::pos2(rect.left() + 14.0, rect.bottom() - 30.0), Align2::LEFT_CENTER, &truncate(&card.name, 28), FontId::new(11.0, FontFamily::Proportional), color::text());
                                        ui.painter().text(egui::pos2(rect.left() + 14.0, rect.bottom() - 12.0), Align2::LEFT_CENTER, &card.role, FontId::new(9.5, FontFamily::Proportional), color::text2());
                                        // Delete button — top-right corner of the card.
                                        let del_rect = Rect::from_min_size(egui::pos2(rect.right() - 26.0, rect.top() + 8.0), egui::vec2(20.0, 20.0));
                                        let del_resp = ui.interact(del_rect, ui.id().with(("del", card.id)), Sense::click());
                                        let del_hov = del_resp.hovered();
                                        ui.painter().rect_filled(del_rect, 5.0f32, if del_hov { color::red_dim() } else { Color32::TRANSPARENT });
                                        ui.painter().text(del_rect.center(), Align2::CENTER_CENTER, "×", FontId::new(15.0, FontFamily::Proportional), if del_hov { color::red() } else { color::text3() });
                                        if del_resp.clicked() {
                                            picked_delete = Some((card.id, card.key.clone(), card.name.clone()));
                                        } else if response.clicked() {
                                            picked_asset = Some(card.key.clone());
                                            if !card.rel_path.is_empty() {
                                                let kind = crate::media::kind_from_name(&card.name);
                                                app.open_viewer(
                                                    crate::media::ViewerSource::Asset(card.rel_path.clone()),
                                                    card.name.clone(),
                                                    kind,
                                                );
                                            }
                                        }
                                        ui.add_space(12.0);
                                    }
                                });
                                ui.add_space(12.0);
                            }
                        });
                },
            );
            if let Some(k) = picked_asset {
                app.ui.selected_asset = Some(k.clone());
                app.set_toast(tf(lang, "Selected asset · {}", &[&k]));
            }
            if let Some((id, key, name)) = picked_delete {
                app.delete_asset(id, &key);
                app.set_toast(tf(lang, "Deleted asset · {}", &[&name]));
            }

            // Centered pagination + quick-jump bar (matches the design mockup).
            draw_pagination(app, ui, total);
        });
    });
}

/// Centered pagination control: prev / page buttons / next + a quick-jump
/// input ("跳至 [_] 页 跳转"). Mutates `app.ui.asset_page` / `asset_jump`.
fn draw_pagination(app: &mut H3App, ui: &mut egui::Ui, total: usize) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    let page_size = app.ui.asset_page_size.max(1);
    let total_pages = ((total + page_size - 1) / page_size).max(1);
    if app.ui.asset_page == 0 {
        app.ui.asset_page = 1;
    }
    if app.ui.asset_page > total_pages {
        app.ui.asset_page = total_pages;
    }
    let page = app.ui.asset_page;

    ui.add_space(3.0);
    let avail = ui.available_width();
    ui.vertical_centered(|ui| {
        ui.set_width(avail);
        ui.colored_label(
            color::text3(),
            tf(lang, "Showing {} items · page {} / {}", &[&total.to_string(), &page.to_string(), &total_pages.to_string()]),
        );
        ui.add_space(3.0);

        let frame = egui::Frame::none()
            .fill(color::card())
            .stroke(Stroke::new(1.0, color::border()))
            .rounding(8.0)
            .inner_margin(egui::Margin::symmetric(10, 8));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if pager_button(ui, "‹", 30.0, 26.0, false, page <= 1) && page > 1 {
                    app.ui.asset_page = page - 1;
                }
                for p in 1..=total_pages {
                    if pager_button(ui, &p.to_string(), 30.0, 26.0, p == page, false) {
                        app.ui.asset_page = p;
                    }
                }
                if pager_button(ui, "›", 30.0, 26.0, false, page >= total_pages) && page < total_pages {
                    app.ui.asset_page = page + 1;
                }

                ui.add_space(8.0);
                ui.add(egui::Separator::default().vertical());
                ui.add_space(8.0);

                ui.label(egui::RichText::new(tr(lang, "Jump to")).color(color::text2()).size(11.0));
                let jump_resp = ui.add(
                    egui::TextEdit::singleline(&mut app.ui.asset_jump)
                        .desired_width(46.0)
                        .text_color(color::text())
                        .background_color(color::well())
                        .font(egui::TextStyle::Body),
                );
                let mut do_jump = false;
                if jump_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_jump = true;
                }
                ui.label(egui::RichText::new(tr(lang, "page")).color(color::text2()).size(11.0));
                if pager_button(ui, tr(lang, "Go"), 58.0, 26.0, true, false) {
                    do_jump = true;
                }
                if do_jump {
                    if let Ok(p) = app.ui.asset_jump.trim().parse::<usize>() {
                        if p >= 1 && p <= total_pages {
                            app.ui.asset_page = p;
                        }
                    }
                    app.ui.asset_jump.clear();
                }
            });
        });
    });
}

/// Does the asset's type satisfy the active type filter pill?
/// Filter values are the English pill keys ("" = All, "Images"/"Video"/"Audio").
fn type_matches(filter: &str, asset_type: &str) -> bool {
    match filter {
        "" => true,
        "Images" => asset_type == "image",
        "Video" => asset_type == "video",
        "Audio" => asset_type == "audio",
        _ => true,
    }
}

/// Does the asset carry the active role filter in its `tags`? (Role is
/// user-assigned via tags; empty filter = All.)
fn role_matches(filter: &str, tags: &[String]) -> bool {
    if filter.is_empty() {
        return true;
    }
    tags.iter().any(|t| t.eq_ignore_ascii_case(filter))
}

fn accent_of_type(asset_type: &str) -> Color32 {
    match asset_type.to_lowercase().as_str() {
        "video" | "mp4" => color::teal(),
        "audio" => color::amber(),
        "pose" => color::indigo(),
        "costume" => color::purple(),
        _ => color::indigo(),
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let cut: String = s.chars().take(max - 1).collect();
        format!("{}…", cut)
    } else {
        s.to_string()
    }
}
