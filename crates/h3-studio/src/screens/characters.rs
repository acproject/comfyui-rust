//! Characters — project → character → asset relationship, two-pane view.
//!
//! Left pane: the current project's character list. Selecting a character
//! shows its asset library in the right pane (the "素材库" scoped to that
//! character). Workflow entry buttons and the import zone live in the right
//! pane header.

use egui::{Align2, Color32, FontId, FontFamily, Pos2, Rect, Sense, Stroke, StrokeKind};
use crate::app::{H3App, Screen};
use crate::theme::color;
use crate::widgets;

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    ui.colored_label(
        color::text3(),
        tr(lang, "Project → characters → assets · pick a character to manage its reference materials"),
    );
    ui.add_space(12.0);

    let total_w = ui.available_width();
    let left_w = (total_w * 0.22).clamp(240.0, 300.0);
    let gap = 14.0;
    let right_w = (total_w - left_w - gap).max(320.0);

    // Zero automatic horizontal spacing so the two columns + explicit gap
    // never overflow the viewport (the storyboard card-grid bug).
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;

        ui.vertical(|ui| {
            ui.set_width(left_w);
            draw_character_list(app, ui, lang, left_w);
        });

        ui.add_space(gap);

        ui.vertical(|ui| {
            ui.set_width(right_w);
            draw_character_assets(app, ui, lang, right_w);
        });
    });
}

/// Left pane — list of the current project's characters.
fn draw_character_list(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang, w: f32) {
    use crate::i18n::{tr, tf};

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
    let mut clicked: Option<String> = None;
    for c in app.local.characters().iter() {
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
            egui::pos2(rect.right() - 12.0, rect.top() + 20.0),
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

        if resp.clicked() {
            clicked = Some(c.id.clone());
        }
        ui.add_space(8.0);
    }

    if let Some(id) = clicked {
        app.local.selected_character_id = Some(id);
        app.local.save();
    }
}

/// Right pane — asset library of the selected character.
fn draw_character_assets(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang, w: f32) {
    use crate::i18n::{tr, tf};

    let character = match app.local.selected_character().cloned() {
        Some(c) => c,
        None => {
            let (empty, _) = ui.allocate_exact_size(egui::vec2(w, 200.0), Sense::hover());
            ui.painter().text(
                empty.center(),
                Align2::CENTER_CENTER,
                tr(lang, "No character selected"),
                FontId::new(13.0, FontFamily::Proportional),
                color::text3(),
            );
            return;
        }
    };

    // Header
    let (hdr, _) = ui.allocate_exact_size(egui::vec2(w, 34.0), Sense::hover());
    ui.painter().rect_filled(hdr, 8.0, color::card());
    ui.painter().text(
        egui::pos2(hdr.left() + 16.0, hdr.center().y),
        Align2::LEFT_CENTER,
        tf(lang, "ASSET LIBRARY · {}", &[&character.name]),
        FontId::new(11.0, FontFamily::Proportional),
        color::text(),
    );
    ui.painter().text(
        egui::pos2(hdr.right() - 16.0, hdr.center().y),
        Align2::RIGHT_CENTER,
        tf(lang, "{} assets", &[&character.assets.len()]),
        FontId::new(10.0, FontFamily::Proportional),
        color::text3(),
    );
    ui.add_space(10.0);

    // Action row: import + workflow entry points (Tasks 4 & 6 extend this).
    draw_action_row(app, ui, lang, w, &character);
    ui.add_space(12.0);

    let assets = character.assets.clone();

    // Kick off texture loads (key embeds filename so the cache refreshes).
    for a in &assets {
        let key = format!("charasset|{}|{}", character.id, a.filename);
        if app.textures.peek(&key).is_none() {
            if a.origin == "output" {
                app.request_output_bytes(&key, &a.filename);
            } else {
                app.request_image_bytes(&key, &a.filename);
            }
        }
    }

    if assets.is_empty() {
        let (empty, _) = ui.allocate_exact_size(egui::vec2(w, 140.0), Sense::hover());
        ui.painter().rect_filled(empty, 10.0, color::panel());
        ui.painter().rect_stroke(empty, 10.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
        ui.painter().text(
            empty.center(),
            Align2::CENTER_CENTER,
            tr(lang, "No assets yet · import or generate with a workflow"),
            FontId::new(12.0, FontFamily::Proportional),
            color::text3(),
        );
        return;
    }

    let grid_w = (w - 2.0 * 12.0) / 3.0;
    let mut picked: Option<(String, String, String)> = None; // (name, filename, origin)
    for row in assets.chunks(3) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for a in row {
                let accent = accent_for_source(&a.source);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(grid_w - 12.0, 150.0), Sense::click());
                let hov = resp.hovered();
                ui.painter().rect_filled(rect, 10.0, if hov { color::card() } else { color::panel() });
                ui.painter().rect_stroke(rect, 10.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, egui::vec2(rect.width(), 4.0)),
                    3.0,
                    accent,
                );

                let thumb = Rect::from_min_size(
                    egui::pos2(rect.left() + 10.0, rect.top() + 14.0),
                    egui::vec2(rect.width() - 20.0, 84.0),
                );
                let key = format!("charasset|{}|{}", character.id, a.filename);
                if let Some(tex) = app.textures.peek(&key) {
                    ui.painter().rect_filled(thumb, 6.0, color::thumb());
                    ui.painter().image(
                        tex.id(),
                        thumb,
                        Rect::from_min_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
                        color::text(),
                    );
                } else {
                    crate::placeholder::silhouette(ui, thumb, accent);
                }

                ui.painter().text(
                    egui::pos2(rect.left() + 12.0, rect.bottom() - 38.0),
                    Align2::LEFT_CENTER,
                    &truncate(&a.name, 24),
                    FontId::new(10.5, FontFamily::Proportional),
                    color::text(),
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 12.0, rect.bottom() - 20.0),
                    Align2::LEFT_CENTER,
                    &a.role,
                    FontId::new(9.0, FontFamily::Proportional),
                    color::text2(),
                );
                ui.painter().text(
                    egui::pos2(rect.right() - 12.0, rect.bottom() - 20.0),
                    Align2::RIGHT_CENTER,
                    &a.origin,
                    FontId::new(8.5, FontFamily::Monospace),
                    color::text3(),
                );

                if resp.clicked() {
                    picked = Some((a.name.clone(), a.filename.clone(), a.origin.clone()));
                }
                ui.add_space(12.0);
            }
        });
        ui.add_space(12.0);
    }

    if let Some((name, filename, origin)) = picked {
        let kind = crate::media::kind_from_name(&filename);
        let src = if origin == "output" {
            crate::media::ViewerSource::Output(filename)
        } else {
            crate::media::ViewerSource::Input(filename)
        };
        app.open_viewer(src, name, kind);
    }
}

/// Right-pane action row: import + the three workflow entry points.
/// (Wired fully in Tasks 4 & 6; here it renders the buttons and navigates.)
fn draw_action_row(
    app: &mut H3App,
    ui: &mut egui::Ui,
    lang: crate::i18n::Lang,
    w: f32,
    character: &crate::state::CharacterRecord,
) {
    use crate::i18n::tr;

    let row_h = 36.0;
    let (row, _) = ui.allocate_exact_size(egui::vec2(w, row_h), Sense::hover());

    // Import button (left)
    let import_w = 120.0;
    let import_rect = Rect::from_min_size(row.min, egui::vec2(import_w, row_h));
    if draw_pill_button(ui, import_rect, tr(lang, "+ Import asset"), color::indigo(), true) {
        import_asset_for_character(app, lang, &character.id);
    }

    // Workflow buttons (right-aligned): 去背景 / 4 视图 / 电影感
    let specs: [(&str, Screen, Color32); 4] = [
        ("Text to Image", Screen::TextToImage, color::purple()),
        ("Remove Background", Screen::RemoveBg, color::teal()),
        ("Multi-View", Screen::MultiView, color::amber()),
        ("Cinematic", Screen::Cinematic, color::indigo()),
    ];
    let bw = 132.0;
    let gap = 10.0;
    let total = specs.len() as f32 * bw + (specs.len() as f32 - 1.0) * gap;
    let mut x = row.right() - total - 30.0;
    for (label, screen, accent) in specs {
        let r = Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(bw, row_h));
        if draw_pill_button(ui, r, tr(lang, label), accent, true) {
            app.workflow_return = Screen::Characters;
            app.local.selected_character_id = Some(character.id.clone());
            app.local.save();
            app.nav_to(screen);
        }
        x += bw + gap;
    }
}

/// Draw a rounded clickable pill; returns true on click. `enabled=false` greys it.
fn draw_pill_button(ui: &mut egui::Ui, rect: Rect, label: &str, accent: Color32, enabled: bool) -> bool {
    let resp = ui.interact(rect, ui.id().with(("pill", label)), Sense::click());
    let hov = resp.hovered() && enabled;
    ui.painter().rect_filled(
        rect,
        8.0,
        if !enabled {
            color::panel()
        } else if hov {
            accent.linear_multiply(0.18)
        } else {
            Color32::TRANSPARENT
        },
    );
    ui.painter().rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, if !enabled { color::border() } else { accent }),
        StrokeKind::Middle,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(10.5, FontFamily::Proportional),
        if !enabled { color::text3() } else { accent },
    );
    enabled && resp.clicked()
}

/// Pick an image file, upload to the server input folder, and record it as an
/// asset of the given character (Task 4).
fn import_asset_for_character(app: &mut H3App, lang: crate::i18n::Lang, character_id: &str) {
    use crate::i18n::tf;
    let Some(path) = rfd::FileDialog::new()
        .add_filter("images", &["png", "jpg", "jpeg", "webp"])
        .add_filter("all", &["*"])
        .pick_file()
    else {
        return;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        app.toast_warning(tf(lang, "Could not read file", &[]).to_string());
        return;
    };
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upload.png")
        .to_string();

    // Upload to the server input folder (async, non-blocking).
    let client = app.client.clone();
    let fname = filename.clone();
    std::thread::spawn(move || {
        let _ = client.upload_input_image(bytes, &fname);
    });

    // Record the asset on the character and persist.
    if let Some(ch) = app.local.character_mut(character_id) {
        let id = format!("up-{}", filename);
        if !ch.assets.iter().any(|a| a.filename == filename) {
            ch.assets.push(crate::state::CharacterAsset {
                id,
                filename: filename.clone(),
                name: filename.clone(),
                role: "front".into(),
                origin: "input".into(),
                source: "upload".into(),
                created_at: "now".into(),
            });
        }
    }
    app.local.save();
    app.last_poll = std::time::Instant::now() - std::time::Duration::from_secs(999);
    let cid = character_id.to_string();
    app.set_toast(tf(lang, "Imported {} → {} assets", &[&filename, &cid]));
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

fn accent_for_source(source: &str) -> Color32 {
    match source {
        "remove_bg" => color::teal(),
        "multi_view" => color::amber(),
        "cinematic" => color::indigo(),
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
