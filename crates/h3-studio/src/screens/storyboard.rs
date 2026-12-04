//! Storyboard editor — shot timeline strip, 4×2 shot card grid, shot inspector.
//!
//! Each shot card drives a *real* generation job: clicking Generate builds the
//! FL2VA / Ref2VA workflow from the shot's prompt + reference image, submits it
//! to the server, and the shot's status / progress / output are then driven by
//! the live `/queue` + `/history` snapshots and the WebSocket progress feed.

use egui::{Align2, Color32, FontId, FontFamily, Rect, Sense, Stroke, StrokeKind};
use crate::app::{H3App, Screen};
use crate::theme::color;
use crate::widgets;
use crate::workflows::{fl2va_workflow, ref2va_workflow, Fl2VaParams, Ref2VaParams};

/// Build the video workflow graph for a shot from its editable prompt + ref image.
pub(crate) fn build_shot_graph(app: &H3App, shot: &crate::state::Shot) -> serde_json::Value {
    let first_frame = shot
        .reference_image
        .clone()
        .or_else(|| app.input_images.first().cloned())
        .unwrap_or_else(|| "OK_033_00000.png".to_string());
    let last_frame = shot
        .last_frame
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| first_frame.clone());
    let prompt = if shot.prompt.trim().is_empty() {
        default_prompt(&shot.mode)
    } else {
        shot.prompt.clone()
    };
    let fps = 24;
    let num_frames = (shot.duration * fps).max(24);
    let prefix = format!("h3_{}_{:02}", shot.mode.to_lowercase(), shot.number);
    // INT8 model dir + 3-GPU split to fit 3× V100 32 GB; 1344×768, 20 steps.
    let (width, height) = (1344, 768);
    // Reuse the studio PARAMETERS turbo toggle across all screens.
    let turbo_lora = app.studio_params.turbo_lora;
    let steps = if turbo_lora { 4 } else { 20 };
    match shot.mode.as_str() {
        "Ref2VA" => ref2va_workflow(&Ref2VaParams {
            reference_images: vec![first_frame.clone()],
            reference_videos: Vec::new(),
            reference_audios: Vec::new(),
            prompt,
            split_gpu: true,
            fps,
            height,
            width,
            num_frames,
            seed: 42,
            steps,
            embed_frames: true,
            turbo_lora,
            prefix,
        }),
        _ => fl2va_workflow(&Fl2VaParams {
            first_frame: first_frame.clone(),
            last_frame,
            prompt,
            split_gpu: true,
            fps,
            height,
            width,
            num_frames,
            seed: 42,
            steps,
            embed_frames: true,
            turbo_lora,
            prefix,
        }),
    }
}

fn default_prompt(mode: &str) -> String {
    match mode {
        "Ref2VA" => "character turns 360 degrees, consistent features, cinematic lighting".into(),
        _ => "cinematic, smooth motion, shallow depth of field, natural lighting".into(),
    }
}

/// Real progress ratio for a shot (0..1), or an indeterminate pulse while Running.
fn shot_progress(app: &H3App, ui: &egui::Ui, shot: &crate::state::Shot) -> f32 {
    if let Some(pid) = shot.prompt_id.as_deref() {
        if let Some(p) = app.ws_progress.get(pid) {
            if p.max > 0.0 {
                return (p.value / p.max).clamp(0.0, 1.0) as f32;
            }
        }
    }
    if shot.status == crate::state::ShotStatus::Running {
        let t = ui.input(|i| i.time);
        return (0.25 + 0.25 * (t * 2.0).sin()) as f32;
    }
    0.0
}

/// Three-column generation studio for the selected shot, mirroring
/// H3_Studio_Design/06-generation-fl2va.svg: left SHOT CONTEXT, center VIDEO
/// PREVIEW, right PROMPT. Column widths are all derived from the available
/// width so the panel never forces a horizontal scrollbar.
fn draw_generation_panel(app: &mut H3App, ui: &mut egui::Ui, shot_id: &str) {
    let shot = match app.local.shot(shot_id) {
        Some((_, _, s)) => s.clone(),
        None => return,
    };
    let is_fl2va = shot.mode != "Ref2VA";

    // Fill the remaining viewport height: the shot-card grid was removed (shots
    // are switched via the timeline above), so this panel inherits that space.
    // A floor keeps it usable on short windows.
    let panel_h = (ui.available_height() - 12.0).max(480.0);
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), panel_h), Sense::hover());
    let g = 16.0;
    let w = row.width();
    let left_w = (w * 0.21).clamp(260.0, 360.0);
    let right_w = (w * 0.22).clamp(280.0, 380.0);
    let center_w = (w - left_w - right_w - 2.0 * g).max(300.0);

    let left = Rect::from_min_size(row.min, egui::vec2(left_w, panel_h));
    let center = Rect::from_min_size(
        egui::pos2(row.left() + left_w + g, row.top()),
        egui::vec2(center_w, panel_h),
    );
    let right = Rect::from_min_size(
        egui::pos2(center.right() + g, row.top()),
        egui::vec2(right_w, panel_h),
    );

    for r in [left, center, right] {
        ui.painter().rect_filled(r, 12.0, color::panel());
        ui.painter().rect_stroke(r, 12.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
    }

    gen_context(app, ui, &shot, left);
    gen_preview(app, ui, &shot, center, is_fl2va);
    gen_prompt(app, ui, shot_id, &shot, right, is_fl2va);

    if shot.status == crate::state::ShotStatus::Running
        || shot.status == crate::state::ShotStatus::Queued
    {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Left column: shot metadata, character reference, reference assets list and
/// capability status (pure display from existing state — no new fields).
fn gen_context(app: &mut H3App, ui: &mut egui::Ui, shot: &crate::state::Shot, rect: Rect) {
    let lang = app.lang();
    let pad = 16.0;
    let x = rect.left() + pad;
    let mut y = rect.top() + pad + 4.0;

    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "SHOT CONTEXT"),
        FontId::new(10.0, FontFamily::Proportional),
        color::text2(),
    );
    y += 26.0;
    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        &format!("S01 · Shot {:02}", shot.number),
        FontId::new(15.0, FontFamily::Proportional),
        color::text(),
    );
    y += 22.0;
    let title = if shot.title.trim().is_empty() {
        crate::i18n::tr(lang, "(untitled)")
    } else {
        shot.title.as_str()
    };
    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );
    y += 18.0;
    let fps = app.local.project().map(|p| p.fps).unwrap_or(24);
    let res = app
        .local
        .project()
        .map(|p| p.resolution.clone())
        .unwrap_or_else(|| "1920×1080".to_string());
    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        &format!("{}s · {}fps · {}", shot.duration, fps, res),
        FontId::new(10.0, FontFamily::Monospace),
        color::text3(),
    );
    y += 28.0;

    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "Character reference"),
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );
    y += 22.0;
    let cx = x + 16.0;
    let cy = y + 12.0;
    ui.painter()
        .circle_filled(egui::pos2(cx, cy), 16.0, color::card());
    ui.painter().circle_stroke(
        egui::pos2(cx, cy),
        16.0,
        Stroke::new(1.0, color::indigo()),
    );
    let (cname, crole) = app
        .local
        .selected_character()
        .map(|c| (c.name.clone(), c.role.clone()))
        .unwrap_or_else(|| {
            (
                crate::i18n::tr(lang, "No character attached").to_string(),
                "—".to_string(),
            )
        });
    ui.painter().text(
        egui::pos2(cx + 26.0, y + 8.0),
        Align2::LEFT_CENTER,
        &cname,
        FontId::new(11.0, FontFamily::Proportional),
        color::text(),
    );
    ui.painter().text(
        egui::pos2(cx + 26.0, y + 24.0),
        Align2::LEFT_CENTER,
        &crole,
        FontId::new(10.0, FontFamily::Proportional),
        color::text3(),
    );
    y += 52.0;

    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "REFERENCE ASSETS"),
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );
    y += 20.0;
    let mut assets: Vec<(String, &'static str)> = Vec::new();
    if let Some(r) = shot.reference_image.as_deref() {
        if !r.trim().is_empty() {
            assets.push((r.to_string(), "Image"));
        }
    }
    if let Some(l) = shot.last_frame.as_deref() {
        if !l.trim().is_empty() {
            assets.push((l.to_string(), "Image"));
        }
    }
    if let Some(o) = shot.output.as_deref() {
        assets.push((o.to_string(), "Video"));
    }
    for (name, tag) in &assets {
        let h = 36.0;
        let item = Rect::from_min_size(egui::pos2(x, y), egui::vec2(rect.width() - 2.0 * pad, h));
        ui.painter().rect_filled(item, 8.0, color::card());
        ui.painter()
            .rect_stroke(item, 8.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
        let accent = if *tag == "Video" {
            Color32::from_rgb(0xE5, 0xAD, 0x59)
        } else {
            color::teal()
        };
        ui.painter().rect_filled(
            Rect::from_min_size(egui::pos2(item.left(), item.top()), egui::vec2(3.0, h)),
            1.5,
            accent,
        );
        ui.painter().text(
            egui::pos2(item.left() + 12.0, item.top() + 13.0),
            Align2::LEFT_CENTER,
            name,
            FontId::new(11.0, FontFamily::Proportional),
            color::text(),
        );
        ui.painter().text(
            egui::pos2(item.left() + 12.0, item.top() + 26.0),
            Align2::LEFT_CENTER,
            tag,
            FontId::new(10.0, FontFamily::Proportional),
            color::text3(),
        );
        y += h + 8.0;
    }
    if assets.is_empty() {
        ui.painter().text(
            egui::pos2(x, y),
            Align2::LEFT_CENTER,
            crate::i18n::tr(lang, "No references attached"),
            FontId::new(10.0, FontFamily::Proportional),
            color::text3(),
        );
        y += 20.0;
    }
    y += 10.0;

    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "CAPABILITY STATUS"),
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );
    y += 20.0;
    let caps: [(&str, bool); 2] = [
        ("FL2VA · first/last frame + prompt", true),
        ("Ref2VA · multimodal references", true),
    ];
    for (label, ok) in caps {
        let dot = egui::pos2(x + 4.0, y);
        let dc = if ok {
            color::teal()
        } else {
            Color32::from_rgb(0xE3, 0x6D, 0x6D)
        };
        ui.painter().circle_filled(dot, 4.0, dc);
        ui.painter().text(
            egui::pos2(x + 14.0, y),
            Align2::LEFT_CENTER,
            label,
            FontId::new(10.0, FontFamily::Proportional),
            color::text(),
        );
        ui.painter().text(
            egui::pos2(rect.right() - pad, y),
            Align2::RIGHT_CENTER,
            if ok { "SUPPORTED" } else { "UNSUPPORTED" },
            FontId::new(9.0, FontFamily::Proportional),
            dc,
        );
        y += 22.0;
    }
}

/// Center column: large 16:9 preview with a play-button overlay and a small
/// last-frame thumbnail pinned to the corner (FL2VA). Clicks open the viewer.
fn gen_preview(
    app: &mut H3App,
    ui: &mut egui::Ui,
    shot: &crate::state::Shot,
    rect: Rect,
    is_fl2va: bool,
) {
    let lang = app.lang();
    let pad = 16.0;
    let x = rect.left() + pad;
    let y0 = rect.top() + pad + 4.0;
    ui.painter().text(
        egui::pos2(x, y0),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "VIDEO PREVIEW · first frame + last frame"),
        FontId::new(11.0, FontFamily::Proportional),
        color::text2(),
    );

    let well_x = x;
    let well_y = y0 + 16.0;
    let well_w = rect.width() - 2.0 * pad;
    let cap_top = well_y - rect.top();
    let well_h = (well_w * 9.0 / 16.0).min(rect.height() - cap_top - pad - 22.0);
    let well = Rect::from_min_size(egui::pos2(well_x, well_y), egui::vec2(well_w, well_h.max(160.0)));

    let first = shot
        .reference_image
        .clone()
        .or_else(|| app.input_images.first().cloned())
        .unwrap_or_else(|| "OK_033_00000.png".to_string());
    let show_output = shot.output.is_some();
    let (src, key): (String, String) = if let Some(o) = shot.output.as_deref() {
        (o.to_string(), format!("gen-out-{}", o))
    } else {
        (
            first.clone(),
            format!("gen-first-{}|{}", shot.id, first),
        )
    };
    app.request_image_bytes(&key, &src);
    ui.painter()
        .rect_filled(well, 10.0, Color32::from_rgb(0x15, 0x19, 0x1E));
    if let Some(tex) = app.textures.peek(&key) {
        ui.painter().image(
            tex.id(),
            well,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        crate::placeholder::bamboo_scene(ui, well, 21);
    }
    let resp = ui.interact(
        well,
        ui.id().with(("gen-preview", shot.id.clone())),
        Sense::click(),
    );
    let stroke = if resp.hovered() {
        Stroke::new(1.6, color::indigo())
    } else {
        Stroke::new(1.0, color::border())
    };
    ui.painter()
        .rect_stroke(well, 10.0, stroke, StrokeKind::Middle);

    let c = well.center();
    let r = 34.0;
    ui.painter().circle_filled(
        c,
        r,
        Color32::from_rgba_premultiplied(11, 18, 25, 217),
    );
    ui.painter()
        .circle_stroke(c, r, Stroke::new(2.0, color::indigo()));
    let tri = vec![
        egui::pos2(c.x - 8.0, c.y - 11.0),
        egui::pos2(c.x - 8.0, c.y + 11.0),
        egui::pos2(c.x + 12.0, c.y),
    ];
    ui.painter()
        .add(egui::Shape::convex_polygon(tri, color::indigo(), Stroke::NONE));

    if resp.clicked() {
        let kind = if show_output {
            crate::media::kind_from_name(&src)
        } else {
            crate::media::MediaKind::Image
        };
        let source = if show_output {
            crate::media::ViewerSource::Output(src.clone())
        } else {
            crate::media::ViewerSource::Input(src.clone())
        };
        app.open_viewer(source, src, kind);
    }

    let fps = app.local.project().map(|p| p.fps).unwrap_or(24);
    let cap = format!("1920×1080 · {}fps · {}s", fps, shot.duration);
    ui.painter().text(
        egui::pos2(well.center().x, well.bottom() + 14.0),
        Align2::CENTER_CENTER,
        &cap,
        FontId::new(10.0, FontFamily::Proportional),
        color::text3(),
    );

    if is_fl2va && well.width() > 220.0 {
        let last = shot
            .last_frame
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| first.clone());
        let t = 84.0;
        draw_inspector_thumb(
            app,
            ui,
            &shot.id,
            "last-gen",
            well.right() - t - 10.0,
            well.bottom() - t - 10.0,
            t,
            &last,
            crate::i18n::tr(lang, "Last frame"),
            31,
        );
    }
}

/// Right column: editable prompt, first/last-frame selectors (the FL2VA core
/// interaction from problem 4), preview thumbnails and the Generate button.
fn gen_prompt(
    app: &mut H3App,
    ui: &mut egui::Ui,
    shot_id: &str,
    shot: &crate::state::Shot,
    rect: Rect,
    is_fl2va: bool,
) {
    let lang = app.lang();
    let pad = 16.0;
    let x = rect.left() + pad;
    let inner_w = rect.width() - 2.0 * pad;
    let mut y = rect.top() + pad + 4.0;

    ui.painter().text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "PROMPT"),
        FontId::new(12.0, FontFamily::Proportional),
        color::text(),
    );
    y += 22.0;

    let input_images = app.input_images.clone();
    // Snapshot fps before the mutable borrow of app.local below.
    let fps = app.local.project().map(|p| p.fps).unwrap_or(24);
    let mut changed = false;
    {
        let Some(shot_mut) = app.local.shot_mut(shot_id) else {
            return;
        };
        let prompt_h = 110.0;
        let pr = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, prompt_h));
        let resp = ui.put(
            pr,
            egui::TextEdit::multiline(&mut shot_mut.prompt)
                .desired_rows(4)
                .background_color(color::well())
                .font(FontId::new(11.0, FontFamily::Proportional))
                .hint_text(crate::i18n::tr(lang, "Describe the shot…")),
        );
        if resp.changed() {
            changed = true;
        }
        y += prompt_h + 14.0;

        ui.painter().text(
            egui::pos2(x, y),
            Align2::LEFT_CENTER,
            &format!(
                "{}  {}s   ·   FPS  {}",
                crate::i18n::tr(lang, "Duration"),
                shot_mut.duration,
                fps
            ),
            FontId::new(10.5, FontFamily::Proportional),
            color::text2(),
        );
        y += 18.0;

        ui.painter().text(
            egui::pos2(x, y),
            Align2::LEFT_CENTER,
            crate::i18n::tr(lang, "Reference image (first frame)"),
            FontId::new(10.0, FontFamily::Proportional),
            color::text2(),
        );
        y += 16.0;
        let combo_h = 24.0;
        let cr = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, combo_h));
        let before = shot_mut.reference_image.clone();
        let mut sel = before.clone();
        let sel_text = sel
            .clone()
            .unwrap_or_else(|| "(default — first input)".to_string());
        let mut cui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(cr)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        egui::ComboBox::from_id_salt(ui.id().with(("ref-combo", shot_id)))
            .selected_text(sel_text)
            .show_ui(&mut cui, |ui| {
                ui.selectable_value(&mut sel, None, "(default — first input)");
                for img in &input_images {
                    ui.selectable_value(&mut sel, Some(img.clone()), img.as_str());
                }
            });
        if sel != before {
            shot_mut.reference_image = sel;
            changed = true;
        }
        y += combo_h + 12.0;

        if is_fl2va {
            ui.painter().text(
                egui::pos2(x, y),
                Align2::LEFT_CENTER,
                crate::i18n::tr(lang, "Reference image (last frame)"),
                FontId::new(10.0, FontFamily::Proportional),
                color::text2(),
            );
            y += 16.0;
            let lr = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, combo_h));
            let before_last = shot_mut.last_frame.clone();
            let mut sel_last = before_last.clone();
            let sel_last_text = sel_last.clone().unwrap_or_else(|| {
                crate::i18n::tr(lang, "(default — same as first frame)").to_string()
            });
            let mut lui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(lr)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            egui::ComboBox::from_id_salt(ui.id().with(("last-combo", shot_id)))
                .selected_text(sel_last_text)
                .show_ui(&mut lui, |ui| {
                    ui.selectable_value(
                        &mut sel_last,
                        None,
                        crate::i18n::tr(lang, "(default — same as first frame)"),
                    );
                    for img in &input_images {
                        ui.selectable_value(&mut sel_last, Some(img.clone()), img.as_str());
                    }
                });
            if sel_last != before_last {
                shot_mut.last_frame = sel_last;
                changed = true;
            }
            y += combo_h + 12.0;
        }
    }
    if changed {
        app.local.save();
    }

    if let Some(s) = app.local.shot(shot_id).map(|(_, _, s)| s.clone()) {
        let first = s
            .reference_image
            .clone()
            .or_else(|| app.input_images.first().cloned())
            .unwrap_or_else(|| "OK_033_00000.png".to_string());
        let last = s
            .last_frame
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| first.clone());
        let t = 60.0;
        let gap = 10.0;
        draw_inspector_thumb(
            app,
            ui,
            shot_id,
            "first",
            x,
            y,
            t,
            &first,
            crate::i18n::tr(lang, "First"),
            11,
        );
        if is_fl2va {
            draw_inspector_thumb(
                app,
                ui,
                shot_id,
                "last",
                x + t + gap,
                y,
                t,
                &last,
                crate::i18n::tr(lang, "Last"),
                13,
            );
        }
        y += t + 12.0;
    }

    let gen_h = 34.0;
    let gen_rect = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, gen_h));
    let disabled = shot.status == crate::state::ShotStatus::Running
        || shot.status == crate::state::ShotStatus::Queued;
    ui.painter().rect_filled(
        gen_rect,
        8.0,
        if disabled { color::text3() } else { color::indigo() },
    );
    let gresp = ui.interact(
        gen_rect,
        ui.id().with(("gen-video", shot_id)),
        Sense::click(),
    );
    ui.painter().text(
        gen_rect.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tr(lang, "Generate Video"),
        FontId::new(11.0, FontFamily::Proportional),
        Color32::WHITE,
    );
    if gresp.clicked() && !disabled {
        app.run_pending_shot_id = Some(shot_id.to_string());
        app.run_return_screen = Screen::Storyboard;
        app.nav_to(Screen::ShotRun);
    }
    y += gen_h + 10.0;

    match shot.status {
        crate::state::ShotStatus::Running | crate::state::ShotStatus::Queued => {
            let ratio = shot_progress(app, ui, shot);
            let bar = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, 8.0));
            widgets::progress_bar(ui, bar, ratio, color::indigo(), 4.0);
            y += 14.0;
            ui.painter().text(
                egui::pos2(x, y),
                Align2::LEFT_CENTER,
                if shot.status == crate::state::ShotStatus::Running {
                    crate::i18n::tr(lang, "running…")
                } else {
                    crate::i18n::tr(lang, "queued…")
                },
                FontId::new(10.0, FontFamily::Proportional),
                color::text2(),
            );
        }
        crate::state::ShotStatus::Done => {
            if let Some(out) = shot.output.as_deref() {
                let tr_rect = Rect::from_min_size(egui::pos2(x, y), egui::vec2(inner_w, 16.0));
                let tresp = ui.interact(
                    tr_rect,
                    ui.id().with(("gen-out", shot_id)),
                    Sense::click(),
                );
                let col = if tresp.hovered() {
                    color::indigo()
                } else {
                    color::text3()
                };
                ui.painter().text(
                    tr_rect.min,
                    Align2::LEFT_CENTER,
                    &format!("↳ {}", out),
                    FontId::new(9.5, FontFamily::Monospace),
                    col,
                );
                if tresp.clicked() {
                    app.open_viewer(
                        crate::media::ViewerSource::Output(out.to_string()),
                        out.to_string(),
                        crate::media::kind_from_name(out),
                    );
                }
                y += 18.0;
            }
            ui.painter().text(
                egui::pos2(x, y),
                Align2::LEFT_CENTER,
                crate::i18n::tr(lang, "Generation complete"),
                FontId::new(10.0, FontFamily::Proportional),
                color::teal(),
            );
        }
        _ => {
            let last_missing = shot
                .last_frame
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
            if is_fl2va && last_missing {
                ui.painter().text(
                    egui::pos2(x, y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr(lang, "⚠ last frame not set — will reuse first frame"),
                    FontId::new(9.5, FontFamily::Proportional),
                    Color32::from_rgb(0xE5, 0xAD, 0x59),
                );
            } else {
                ui.painter().text(
                    egui::pos2(x, y),
                    Align2::LEFT_CENTER,
                    crate::i18n::tr(lang, "Ready — press Generate Video"),
                    FontId::new(10.0, FontFamily::Proportional),
                    color::text2(),
                );
            }
        }
    }
}

/// Draw a square first/last-frame preview thumbnail in the inspector. Loads
/// the image from the server (with a placeholder until it arrives) and opens
/// the media viewer on click.
fn draw_inspector_thumb(
    app: &mut H3App,
    ui: &mut egui::Ui,
    shot_id: &str,
    which: &'static str,
    x: f32,
    y: f32,
    size: f32,
    filename: &str,
    label: &str,
    seed: u32,
) {
    let rect = Rect::from_min_size(egui::pos2(x, y), egui::vec2(size, size));
    let resp = ui.interact(
        rect,
        ui.id().with(("insp-thumb", shot_id, which)),
        Sense::click(),
    );
    ui.painter().rect_filled(rect, 8.0, color::card());

    let well = Rect::from_min_size(
        egui::pos2(rect.left() + 3.0, rect.top() + 3.0),
        egui::vec2(size - 6.0, size - 6.0),
    );
    // Embed the filename in the key so that switching first/last frame to a
    // different image produces a fresh key → the texture cache re-fetches
    // instead of serving the stale image previously cached under this slot.
    let key = format!("insp-{}-{}|{}", shot_id, which, filename);
    app.request_image_bytes(&key, filename);
    if let Some(tex) = app.textures.peek(&key) {
        ui.painter().image(
            tex.id(),
            well,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        crate::placeholder::bamboo_scene(ui, well, seed);
    }

    // Caption strip inside the bottom of the thumbnail.
    let cap_h = 16.0;
    let cap_rect = Rect::from_min_size(
        egui::pos2(well.left(), well.bottom() - cap_h),
        egui::vec2(well.width(), cap_h),
    );
    ui.painter()
        .rect_filled(cap_rect, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 150));
    ui.painter().text(
        cap_rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(9.0, FontFamily::Proportional),
        Color32::WHITE,
    );

    let border = if resp.hovered() {
        color::indigo()
    } else {
        color::border()
    };
    ui.painter()
        .rect_stroke(rect, 8.0, Stroke::new(1.0, border), StrokeKind::Middle);

    if resp.clicked() {
        app.open_viewer(
            crate::media::ViewerSource::Input(filename.to_string()),
            filename.to_string(),
            crate::media::MediaKind::Image,
        );
    }
}

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    let lang = app.lang();
    let project = app.local.project().cloned();
    let scene = project.as_ref().and_then(|p| p.scenes.first().cloned());
    let (Some(_project), Some(scene)) = (project, scene) else {
        return;
    };
    let selected_shot_id = app.local.selected_shot_id.clone();

    // Timeline strip
    let (tl, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 92.0), egui::Sense::hover());
    ui.painter().rect_filled(tl, 10.0f32, color::panel());
    ui.painter()
        .rect_stroke(tl, 10.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
    ui.painter().text(
        egui::pos2(tl.left() + 20.0, tl.top() + 24.0),
        Align2::LEFT_CENTER,
        crate::i18n::tr(lang, "SHOT TIMELINE · SCENE 01"),
        FontId::new(10.0, FontFamily::Proportional),
        color::text2(),
    );
    let total_width = tl.right() - tl.left() - 40.0;
    let chip_w = (total_width / 12.0) - 10.0;
    let mut timeline_pick = None;
    for (i, shot) in scene.shots.iter().take(12).enumerate() {
        let x = tl.left() + 20.0 + i as f32 * (chip_w + 10.0);
        let chip_rect = Rect::from_min_size(egui::pos2(x, tl.top() + 38.0), egui::vec2(chip_w, 40.0));
        let is_selected = Some(shot.id.as_str()) == selected_shot_id.as_deref();
        let chip_resp = ui.interact(chip_rect, ui.id().with(("tl-chip", i)), Sense::click());
        let hover = chip_resp.hovered() && !is_selected;
        ui.painter().rect_filled(
            chip_rect,
            8.0f32,
            if is_selected || hover { color::card() } else { color::panel() },
        );
        let chip_stroke = if is_selected {
            Stroke::new(1.6, color::indigo())
        } else {
            Stroke::new(
                if hover { 1.3 } else { 1.0 },
                if hover { color::indigo() } else { color::border() },
            )
        };
        ui.painter()
            .rect_stroke(chip_rect, 8.0f32, chip_stroke, StrokeKind::Middle);
        let num = format!("{:02}", shot.number);
        let num_col = if is_selected { color::indigo() } else { color::text() };
        ui.painter().text(
            egui::pos2(chip_rect.center().x, chip_rect.top() + 12.0),
            Align2::CENTER_CENTER,
            &num,
            FontId::new(12.0, FontFamily::Monospace),
            num_col,
        );
        let tone = status_tone(shot.status);
        ui.painter().text(
            egui::pos2(chip_rect.center().x, chip_rect.bottom() - 11.0),
            Align2::CENTER_CENTER,
            &format!("{}s", shot.duration),
            FontId::new(9.5, FontFamily::Monospace),
            tone.accent(),
        );
        if chip_resp.clicked() {
            timeline_pick = Some(shot.id.clone());
        }
    }
    if let Some(id) = timeline_pick {
        app.local.selected_shot_id = Some(id.clone());
        app.local.save();
        app.set_toast(crate::i18n::tf(lang, "Selected shot {}", &[&id]));
    }

    ui.add_space(12.0);

    // Three-column generation studio for the selected shot (SHOT CONTEXT /
    // VIDEO PREVIEW / PROMPT) — mirrors H3_Studio_Design/06-generation-fl2va.svg.
    // Shots are switched via the timeline strip above; the shot-card grid was
    // removed so its vertical space goes to this panel (which fills the viewport).
    if let Some(id) = selected_shot_id.as_ref() {
        draw_generation_panel(app, ui, id);
    }
    ui.add_space(12.0);
}

fn status_tone(status: crate::state::ShotStatus) -> widgets::Tone {
    match status {
        crate::state::ShotStatus::Done => widgets::Tone::Teal,
        crate::state::ShotStatus::Running => widgets::Tone::Indigo,
        crate::state::ShotStatus::Failed => widgets::Tone::Red,
        _ => widgets::Tone::Gray,
    }
}

