//! Generation Studio — T2V / FL2VA / Ref2VA video generation (real workflow submission).

use egui::{Align2, Color32, FontId, FontFamily, Pos2, Rect, Stroke, StrokeKind, Frame};
use crate::app::H3App;
use crate::theme::{color, typography};
use crate::widgets;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum StudioMode {
    /// Text-to-video (no image input).
    #[default]
    T2VA,
    /// First/last frame image-to-video.
    Fl2VA,
    /// Reference-image-guided video.
    Ref2VA,
}

impl StudioMode {
    pub fn label(&self) -> &'static str {
        match self {
            StudioMode::T2VA => "T2V",
            StudioMode::Fl2VA => "FL2VA",
            StudioMode::Ref2VA => "Ref2VA",
        }
    }
    pub fn prompt_label(&self) -> &'static str {
        match self {
            StudioMode::T2VA => "Prompt + text only",
            StudioMode::Fl2VA => "Prompt + first/last frame",
            StudioMode::Ref2VA => "Reference image + prompt",
        }
    }
    /// Preview-well subtitle shown under the generated frame.
    pub fn preview_subtitle(&self) -> &'static str {
        match self {
            StudioMode::T2VA => "Text prompt · H3 Video",
            StudioMode::Fl2VA => "First + last frame · H3 Video",
            StudioMode::Ref2VA => "Reference image · H3 Video",
        }
    }
    /// Mode accent color — drives every mode-distinct visual element so the
    /// three modes read as genuinely different screens, not one screen with a
    /// swapped label. T2V indigo / FL2VA amber / Ref2VA teal.
    pub fn accent(&self) -> Color32 {
        match self {
            StudioMode::T2VA => color::indigo(),
            StudioMode::Fl2VA => color::amber(),
            StudioMode::Ref2VA => color::teal(),
        }
    }
    /// Translucent accent fill for chips / active rows.
    pub fn accent_dim(&self) -> Color32 {
        match self {
            StudioMode::T2VA => color::indigo_dim(),
            StudioMode::Fl2VA => color::amber_dim(),
            StudioMode::Ref2VA => color::teal_dim(),
        }
    }
    /// Title of the left INPUTS panel — changes wording + is tinted with the
    /// mode accent.
    pub fn inputs_title(&self) -> &'static str {
        match self {
            StudioMode::T2VA => "INPUTS · TEXT-ONLY",
            StudioMode::Fl2VA => "INPUTS · FIRST / LAST FRAME",
            StudioMode::Ref2VA => "INPUTS · MULTIMODAL REFERENCES",
        }
    }
    /// Hint text inside the PROMPT text edit — guides what to describe for
    /// each mode.
    pub fn prompt_hint(&self) -> &'static str {
        match self {
            StudioMode::T2VA => "Describe the video you want to generate…",
            StudioMode::Fl2VA => "Describe the motion from the first frame to the last frame…",
            StudioMode::Ref2VA => "Describe the action of the subject in the reference image…",
        }
    }
}

/// Which FL2VA frame slot an image selection targets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fl2VaSlot {
    First,
    Last,
}

impl Fl2VaSlot {
    /// Texture-cache / pending key shared by the left-panel well and the center
    /// preview overlay for this slot.
    fn well_key(self) -> &'static str {
        match self {
            Fl2VaSlot::First => "studio_fl2va_first",
            Fl2VaSlot::Last => "studio_fl2va_last",
        }
    }
    /// Caption label shown above the well.
    fn label_key(self) -> &'static str {
        match self {
            Fl2VaSlot::First => "FIRST FRAME",
            Fl2VaSlot::Last => "LAST FRAME",
        }
    }
    /// Lowercase slot name for toast messages.
    fn name_key(self) -> &'static str {
        match self {
            Fl2VaSlot::First => "first frame",
            Fl2VaSlot::Last => "last frame",
        }
    }

    fn picker_target(self) -> AssetPickerTarget {
        match self {
            Fl2VaSlot::First => AssetPickerTarget::FirstFrame,
            Fl2VaSlot::Last => AssetPickerTarget::LastFrame,
        }
    }
}

/// Which kind of material the asset-library picker is assigning.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AssetPickerTarget {
    FirstFrame,
    LastFrame,
    RefImage,
    RefVideo,
    RefAudio,
}

impl AssetPickerTarget {
    fn asset_type(self) -> &'static str {
        match self {
            Self::FirstFrame | Self::LastFrame | Self::RefImage => "image",
            Self::RefVideo => "video",
            Self::RefAudio => "audio",
        }
    }

    fn is_ref(self) -> bool {
        matches!(self, Self::RefImage | Self::RefVideo | Self::RefAudio)
    }
}

/// Editable generation parameters for the Studio screen. Every field maps to a
/// real `MiniMaxH3Pipeline` input, so the controls are never decorative — what
/// you tweak is exactly what gets submitted to the server.
#[derive(Clone)]
pub struct StudioParams {
    pub width: u32,
    pub height: u32,
    pub duration_sec: f32,
    pub fps: u32,
    pub steps: u32,
    pub seed: u32,
    pub embed_frames: bool,
    pub split_gpu: bool,
    /// 加载 MiniMax-H3-INT8-CONVROT 的 4 步 turbo LoRA（叠加在 int8 transformer
    /// 之上），把采样步数从 ~20 降到 4。开启时建议步数 = 4。
    pub turbo_lora: bool,
}

impl Default for StudioParams {
    fn default() -> Self {
        // Validated defaults from the H3 memory-optimization report: INT8 model
        // + 3-GPU split, 1344×768, ~5s @ 24fps (→ 124 frames on the 17k+5 grid),
        // 20 steps. These never OOM on 3× V100 32GB.
        Self {
            width: 1344,
            height: 768,
            duration_sec: 5.0,
            fps: 24,
            steps: 20,
            seed: 42,
            embed_frames: true,
            split_gpu: true,
            turbo_lora: false,
        }
    }
}

impl StudioParams {
    /// Duration (seconds) → frame count, snapped to H3's 17k+5 grid at the
    /// chosen fps, then clamped to the node's accepted range [123, 362].
    /// Replicates the reference workflow's ComfyMathExpression:
    ///   max(5, round(a*fps)) + (5 - (max(5, round(a*fps)) % 17)) % 17
    pub fn num_frames(&self) -> u32 {
        snap_frames(self.duration_sec, self.fps)
    }
    /// Human label for the current resolution, used by the preset combo.
    pub fn resolution_label(&self) -> String {
        if let Some(p) = RESOLUTION_PRESETS.iter().find(|p| p.0 == self.width && p.1 == self.height) {
            return p.2.to_string();
        }
        format!("Custom · {}×{}", self.width, self.height)
    }
}

/// Snap a duration to H3's valid frame grid (17k+5), clamped to [123, 362].
pub fn snap_frames(sec: f32, fps: u32) -> u32 {
    let raw = (sec * fps as f32).round().max(5.0) as i64;
    let rem = raw.rem_euclid(17);
    let add = (5 - rem).rem_euclid(17);
    (raw + add).clamp(123, 362) as u32
}

/// VRAM estimate for the measured 3×V100 INT8 split path. This deliberately
/// mirrors h3_generate.py: resident blocks for short sequences, CPU paging
/// for long/video-reference workloads, and extra activation reserve for refs.
#[derive(Clone, Copy, Debug)]
struct VramAdvice {
    cap_frames: u32,
    estimated_peak_gb: f64,
    budget_gb: f64,
    paged: bool,
}

fn vram_advice(
    width: u32,
    height: u32,
    requested_frames: u32,
    total_gib: f64,
    video_ref: bool,
    image_refs: usize,
) -> Option<VramAdvice> {
    if total_gib <= 0.0 || width == 0 || height == 0 {
        return None;
    }
    let pixels = width as f64 * height as f64;
    let activation_gb = 9.45e-8 * requested_frames as f64 * pixels
        + if video_ref { 4.0 } else { 0.0 };
    let paged = video_ref || activation_gb > 12.5;
    // Visual reference blocks stay packed with the generated tokens. The
    // measured heavy case (video + six images) needs substantially more
    // headroom than video alone; keep the reserve conservative per image.
    let image_gb = 0.5 * image_refs.min(9) as f64;
    let reference_gb = if video_ref { 4.0 + image_gb } else { image_gb };

    let (base, coeff, budget_gib) = if paged {
        (7.3, 1.08e-7, total_gib * 0.92)
    } else {
        let anchor_pixels = 1344.0 * 768.0;
        let peak_safe = 25.2;
        let coeff = (31.9 - peak_safe) / (anchor_pixels * (226.0 - 121.0));
        let base = peak_safe - coeff * anchor_pixels * 121.0;
        (base, coeff, (total_gib * 0.86).max(peak_safe))
    };
    let per_frame = coeff * pixels;
    let max_f = (budget_gib - base - reference_gb) / per_frame;
    let safe = max_f.floor() as i64;
    let k = ((safe - 5) / 17).max(0);
    let formula_cap = (17 * k + 5).max(124) as u32;
    // 124f with six images + a 15s video completed on this exact box. Do not
    // present the formula's extrapolated 125–153f range as equally proven.
    let cap_frames = if video_ref && image_refs >= 3 && pixels >= 1216.0 * 768.0 {
        formula_cap.min(124)
    } else {
        formula_cap
    };
    let estimated_peak_gb = base + per_frame * requested_frames as f64 + reference_gb;
    Some(VramAdvice { cap_frames, estimated_peak_gb, budget_gb: budget_gib, paged })
}

fn studio_vram_advice(app: &H3App, mode: StudioMode, frames: u32) -> Option<VramAdvice> {
    if !app.studio_params.split_gpu {
        return None;
    }
    let total_gib = app.gpus.first().map(|g| g.vram_total_mb / 1024.0).unwrap_or(0.0);
    let (images, videos) = if mode == StudioMode::Ref2VA {
        (app.studio_ref_images.len(), app.studio_ref_videos.len())
    } else {
        (0, 0)
    };
    vram_advice(
        app.studio_params.width,
        app.studio_params.height,
        frames,
        total_gib,
        videos > 0,
        images,
    )
}

fn duration_for_frame_cap(frames: u32, fps: u32) -> f32 {
    // One frame below the 17k+5 target snaps UP to it, avoiding a floating
    // point round that could land on the next valid grid point.
    frames.saturating_sub(1) as f32 / fps.max(1) as f32
}

fn apply_safe_frame_limit(app: &mut H3App, mode: StudioMode) -> Option<(u32, u32)> {
    let requested = app.studio_params.num_frames();
    let advice = studio_vram_advice(app, mode, requested)?;
    if requested <= advice.cap_frames {
        return None;
    }
    let cap = advice.cap_frames;
    app.studio_params.duration_sec = duration_for_frame_cap(cap, app.studio_params.fps);
    Some((requested, cap))
}

/// Non-cryptographic PRNG for the "randomize seed" button (no `rand` dep).
fn random_seed() -> u32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut x = nanos ^ (nanos >> 32);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x as u32
}

/// Resolution presets — all multiples of 32, matching the reference H3 size
/// table (short side ≤ 768 where possible).
const RESOLUTION_PRESETS: &[(u32, u32, &str)] = &[
    (1344, 768, "1344 × 768 · 16:9"),
    (1216, 768, "1216 × 768 · 16:9"),
    (1024, 576, "1024 × 576 · 16:9"),
    (864, 480, "864 × 480 · 16:9"),
    (768, 1344, "768 × 1344 · 9:16"),
    (768, 768, "768 × 768 · 1:1"),
];

/// Model/component info shown in the MODEL card — read-only display of exactly
/// which files the submitted workflow loads.
const MODEL_INFO: &[(&str, &str)] = &[
    ("Pipeline", "MiniMaxH3Pipeline"),
    ("Model", "MiniMax-H3 · INT8"),
    ("Diffusion", "minimax_h3_fl2va_pruned_int8_convrot"),
    ("Text encoder", "qwen3vl_32b_minimax_h3_int8_convrot"),
    ("Video VAE", "minimax_h3_video_vae_fp16"),
    ("Audio VAE", "minimax_h3_audio_vae_fp32"),
    ("Backend", "Python fallback · 3× V100 split"),
];

pub fn draw(app: &mut H3App, ui: &mut egui::Ui) {
    use crate::i18n::{tr, tf};
    let lang = app.lang();
    let mode = app.studio_mode;

    // Clone params for read-only display across the closures; edits go
    // straight through `app.studio_params` in the parameter controls below.
    let params = app.studio_params.clone();

    // Responsive 3-column widths. Critically we ALSO reserve an explicit
    // `center_w` and cap the center column with set_width() below — otherwise
    // the preview well's `allocate_exact_size(ui.available_width())` greedily
    // consumes all remaining space and shoves the PROMPT/PARAMETERS/MODEL
    // column off the right edge.
    let gap = 14.0;
    let avail = ui.available_width();
    let left_w = (avail * 0.30).clamp(280.0, 330.0);
    let right_w = (avail * 0.36).clamp(330.0, 400.0);
    let center_w = (avail - left_w - right_w - 2.0 * gap).max(240.0);

    // Mode segmented control: T2V (text) → FL2VA (first/last frame) → Ref2VA (reference).
    ui.horizontal(|ui| {
        let bw = 230.0;
        if mode == StudioMode::T2VA {
            let _ = widgets::primary_button(ui, tr(lang, "T2V · text-to-video"), bw, 30.0);
        } else if widgets::outline_button(ui, tr(lang, "T2V · text-to-video"), bw, 30.0) {
            app.studio_mode = StudioMode::T2VA;
        }
        ui.add_space(4.0);
        if mode == StudioMode::Fl2VA {
            let _ = widgets::primary_button(ui, tr(lang, "FL2VA · first/last frame"), bw, 30.0);
        } else if widgets::outline_button(ui, tr(lang, "FL2VA · first/last frame"), bw, 30.0) {
            app.studio_mode = StudioMode::Fl2VA;
        }
        ui.add_space(4.0);
        if mode == StudioMode::Ref2VA {
            let _ = widgets::primary_button(ui, tr(lang, "Ref2VA · multimodal refs"), bw, 30.0);
        } else if widgets::outline_button(ui, tr(lang, "Ref2VA · multimodal refs"), bw, 30.0) {
            app.studio_mode = StudioMode::Ref2VA;
        }
    });
    ui.add_space(10.0);

    ui.horizontal(|ui| {
        // Zero auto x-spacing so the explicit `gap` is the only column
        // separator (same pattern as cinematic.rs / remove_bg.rs).
        ui.spacing_mut().item_spacing.x = 0.0;
        // ── INPUTS (left) — mode-specific. Each mode renders a genuinely
        // different panel so the three screens don't look identical. ──
        ui.vertical(|ui| {
            ui.set_width(left_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            Frame::none().fill(color::panel()).stroke(Stroke::new(1.0, color::border())).inner_margin(16.0).corner_radius(12.0).show(ui, |ui| {
                // Accent-colored panel title — tint + wording both change per mode.
                ui.colored_label(mode.accent(), egui::RichText::new(tr(lang, mode.inputs_title())).size(9.5).strong());
                ui.add_space(10.0);

                match mode {
                    StudioMode::T2VA => draw_t2v_inputs(ui, app, lang, mode.accent()),
                    StudioMode::Fl2VA => draw_fl2va_inputs(ui, app, lang, mode.accent()),
                    StudioMode::Ref2VA => draw_ref2va_inputs(ui, app, lang, mode.accent()),
                }

                ui.add_space(10.0);
                // ── CAPABILITY STATUS — the active mode's row is highlighted
                // with its accent so the live mode is obvious at a glance. ──
                ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "CAPABILITY STATUS")).size(9.0).strong());
                ui.add_space(6.0);
                let caps: Vec<(&str, StudioMode, bool)> = vec![
                    (tr(lang, "T2V · text-to-video"), StudioMode::T2VA, false),
                    (tr(lang, "FL2VA · first/last frame"), StudioMode::Fl2VA, false),
                    (tr(lang, "Ref2VA · image/video/audio"), StudioMode::Ref2VA, false),
                    (tr(lang, "Stereo audio"), StudioMode::T2VA, true),
                    (tr(lang, "INT8 model · 3-GPU split"), StudioMode::T2VA, true),
                ];
                for (label, row_mode, system) in caps {
                    let active = !system && row_mode == mode;
                    let row = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover()).0;
                    if active {
                        ui.painter().rect_filled(row, 6.0f32, mode.accent_dim());
                    }
                    let dot_col = if active { mode.accent() } else { color::teal() };
                    ui.painter().circle_filled(egui::pos2(row.left() + 8.0, row.center().y), 4.0, dot_col);
                    let label_color = if active { color::text() } else { color::text2() };
                    ui.painter().text(egui::pos2(row.left() + 20.0, row.center().y), Align2::LEFT_CENTER, label, FontId::new(9.5, FontFamily::Proportional), label_color);
                    let status = if active { tr(lang, "ACTIVE") } else { tr(lang, "SUPPORTED") };
                    ui.painter().text(egui::pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, status, FontId::new(8.5, FontFamily::Proportional), dot_col);
                    ui.add_space(3.0);
                }
                ui.add_space(2.0);
            });
        });

        // ── CENTER: preview well ──
        ui.add_space(gap);
        ui.vertical(|ui| {
            // Cap the column so `ui.available_width()` (used by the preview
            // well below) returns exactly `center_w` instead of greedily
            // consuming everything and pushing the right panel off-screen.
            ui.set_width(center_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            let preview_header = match mode {
                StudioMode::T2VA => tr(lang, "VIDEO PREVIEW · text-to-video"),
                StudioMode::Fl2VA => tr(lang, "VIDEO PREVIEW · first frame + last frame"),
                StudioMode::Ref2VA => tr(lang, "VIDEO PREVIEW · reference image"),
            };
            ui.colored_label(color::text2(), egui::RichText::new(preview_header).size(10.5));
            ui.add_space(8.0);
            let (well, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 380.0), egui::Sense::hover());
            crate::placeholder::bamboo_scene(ui, well, 21);
            ui.painter().rect_filled(well, 12.0f32, Color32::from_rgba_premultiplied(0x0B, 0x12, 0x19, 64));
            ui.painter().rect_stroke(well, 12.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);

            // Mode-specific overlay inside the well — so the preview reads as a
            // different screen per mode, not the same still with a swapped label.
            match mode {
                StudioMode::T2VA => {
                    // Centered mode pill at the top.
                    let pill = Rect::from_min_size(
                        Pos2::new(well.center().x - 36.0, well.top() + 14.0),
                        egui::vec2(72.0, 22.0),
                    );
                    ui.painter().rect_filled(pill, 11.0, mode.accent_dim());
                    ui.painter().rect_stroke(pill, 11.0, Stroke::new(1.0, mode.accent()), StrokeKind::Middle);
                    ui.painter().text(pill.center(), Align2::CENTER_CENTER, tr(lang, "T2V"), FontId::new(10.0, FontFamily::Monospace), mode.accent());
                }
                StudioMode::Fl2VA => {
                    // First-frame thumb → dashed arrow → last-frame thumb across the top.
                    let first = fl2va_slot_image(app, Fl2VaSlot::First);
                    let last = fl2va_slot_image(app, Fl2VaSlot::Last).or_else(|| first.clone());
                    let (tw, th) = (84.0f32, 52.0f32);
                    let top = well.top() + 14.0;
                    let first_rect = Rect::from_min_size(Pos2::new(well.left() + 14.0, top), egui::vec2(tw, th));
                    let last_rect = Rect::from_min_size(Pos2::new(well.right() - 14.0 - tw, top), egui::vec2(tw, th));
                    paint_thumb(ui, app, "studio_fl2va_first", first.as_deref(), first_rect, mode.accent());
                    paint_thumb(ui, app, "studio_fl2va_last", last.as_deref(), last_rect, mode.accent());
                    draw_arrow(
                        ui,
                        Pos2::new(first_rect.right() + 8.0, first_rect.center().y),
                        Pos2::new(last_rect.left() - 8.0, last_rect.center().y),
                        mode.accent(),
                    );
                    ui.painter().text(Pos2::new(first_rect.center().x, first_rect.bottom() + 11.0), Align2::CENTER_CENTER, tr(lang, "FIRST"), FontId::new(8.5, FontFamily::Monospace), mode.accent());
                    ui.painter().text(Pos2::new(last_rect.center().x, last_rect.bottom() + 11.0), Align2::CENTER_CENTER, tr(lang, "LAST"), FontId::new(8.5, FontFamily::Monospace), mode.accent());
                }
                StudioMode::Ref2VA => {
                    let implicit_first = app.studio_ref_images.is_empty()
                        && app.studio_ref_videos.is_empty()
                        && app.studio_ref_audios.is_empty();
                    let preview_image_count = if implicit_first {
                        1
                    } else {
                        app.studio_ref_images.len()
                    };
                    let top = well.top() + 12.0;
                    let th = 48.0;
                    if preview_image_count > 0 {
                        let n = preview_image_count.min(9);
                        let gap = 6.0f32;
                        let tw = ((well.width() - 28.0 - gap * (n - 1) as f32) / n as f32)
                            .clamp(20.0, 48.0);
                        let total_w = n as f32 * tw + (n as f32 - 1.0) * gap;
                        let start_x = well.center().x - total_w / 2.0;
                        for i in 0..n {
                            let fname = app.studio_ref_images.get(i).cloned()
                                .or_else(|| app.input_images.first().cloned());
                            let r = Rect::from_min_size(Pos2::new(start_x + i as f32 * (tw + gap), top), egui::vec2(tw, th));
                            let key = format!("studio_ref_preview_{i}_{}", fname.clone().unwrap_or_default());
                            paint_thumb(ui, app, &key, fname.as_deref(), r, mode.accent());
                        }
                    }
                    let shown_images = if implicit_first { 1 } else { app.studio_ref_images.len() };
                    let summary = format!(
                        "{} {} · {} {} · {} {}",
                        shown_images,
                        tr(lang, "images"),
                        app.studio_ref_videos.len(),
                        tr(lang, "videos"),
                        app.studio_ref_audios.len(),
                        tr(lang, "audios"),
                    );
                    let label_rect = Rect::from_min_size(Pos2::new(well.left() + 14.0, top + th + 6.0), egui::vec2(210.0, 18.0));
                    ui.painter().rect_filled(label_rect, 9.0, mode.accent_dim());
                    ui.painter().text(label_rect.center(), Align2::CENTER_CENTER, summary, FontId::new(8.0, FontFamily::Monospace), mode.accent());
                }
            }

            crate::placeholder::play_button(ui, well.center(), 34.0, mode.accent());
            let cap = format!(
                "{}×{} · {}fps · ~{}s · {}f",
                params.width, params.height, params.fps,
                params.duration_sec.round() as u32, params.num_frames()
            );
            ui.painter().text(egui::pos2(well.center().x, well.bottom() - 18.0), Align2::CENTER_CENTER, cap, FontId::new(9.5, FontFamily::Monospace), color::text3());
            ui.add_space(8.0);
            ui.colored_label(color::text3(), tr(lang, mode.preview_subtitle()));
        });

        // ── RIGHT: PROMPT + PARAMETERS + MODEL ──
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_w);
            ui.spacing_mut().item_spacing.x = 8.0;
            Frame::none().fill(color::panel()).stroke(Stroke::new(1.0, color::border())).inner_margin(16.0).corner_radius(12.0).show(ui, |ui| {
                // ── PROMPT — tall editor; video prompts are long (the
                // reference JSON prompt is multi-paragraph with a timeline). ──
                ui.colored_label(mode.accent(), egui::RichText::new(tr(lang, "PROMPT")).size(10.5).strong());
                ui.add_space(4.0);
                let _ = widgets::scroll_multiline(ui, "studio_prompt_scroll", &mut app.studio_prompt, 9, |te| {
                    te.desired_rows(9)
                        .margin(egui::Margin::same(0))
                        .font(egui::TextStyle::Body)
                        .text_color(color::text())
                        .background_color(color::well())
                        .hint_text(tr(lang, mode.prompt_hint()))
                });
                ui.add_space(2.0);
                ui.colored_label(color::text3(), egui::RichText::new(tf(lang, "Mode  {}", &[&tr(lang, mode.prompt_label())])).size(10.0));
                ui.add_space(10.0);

                // ── PARAMETERS — every control maps to a real pipeline input. ──
                draw_params_panel(ui, app, mode, lang, mode.accent());
                ui.add_space(10.0);

                // ── MODEL — read-only display of which files get loaded. ──
                draw_model_card(ui, lang, mode.accent());
                ui.add_space(12.0);

                if widgets::primary_button(ui, tr(lang, "Generate Video"), ui.available_width() - 2.0, 40.0) {
                    if mode == StudioMode::Ref2VA
                        && !app.studio_ref_audios.is_empty()
                        && app.studio_ref_images.is_empty()
                        && app.studio_ref_videos.is_empty()
                    {
                        app.toast_warning(tr(lang, "Reference audio must be accompanied by at least one image or video"));
                    } else {
                        if let Some((requested, cap)) = apply_safe_frame_limit(app, mode) {
                            app.toast_warning(tf(
                                lang,
                                "VRAM protection: {} frames reduced to {} frames for these references",
                                &[&requested, &cap],
                            ));
                        }
                        let graph = build_video_graph(app, mode);
                        app.submit_workflow(graph, &tf(lang, "Video · {}", &[&mode.label()]), crate::app::OutputSlot::None);
                    }
                }

                ui.add_space(8.0);
                ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Estimated ~3h · split across 3× V100 · INT8")).size(10.0));
                ui.colored_label(color::teal(), egui::RichText::new(tr(lang, "INT8 quantized · 3-GPU split · 3× V100 32GB")).size(10.0));
            });
        });
    });
}

/// PARAMETERS section — resolution preset, duration→frames, fps, steps, seed
/// (+randomize), and the embed/split toggles. Everything writes through to
/// `app.studio_params`, which `build_video_graph` reads on submit.
fn draw_params_panel(ui: &mut egui::Ui, app: &mut H3App, mode: StudioMode, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    ui.colored_label(accent, egui::RichText::new(tr(lang, "PARAMETERS")).size(10.5).strong());
    ui.add_space(6.0);

    let p = &mut app.studio_params;

    // Resolution preset (width/height multiples of 32).
    ui.horizontal(|ui| {
        ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "Resolution")).size(10.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("studio_res")
                .selected_text(p.resolution_label())
                .width(168.0)
                .show_ui(ui, |ui| {
                    for (w, h, label) in RESOLUTION_PRESETS {
                        if ui.selectable_label(*w == p.width && *h == p.height, *label).clicked() {
                            p.width = *w;
                            p.height = *h;
                        }
                    }
                });
        });
    });
    ui.add_space(5.0);

    // Duration (seconds) → live readout of snapped frames @ fps.
    ui.horizontal(|ui| {
        ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "Duration")).size(10.0));
        ui.add(egui::Slider::new(&mut p.duration_sec, 1.0..=15.0).step_by(0.5).show_value(false));
        ui.colored_label(
            color::text3(),
            egui::RichText::new(format!("~{}s · {}f @ {}fps", p.duration_sec, p.num_frames(), p.fps)).monospace().size(9.5),
        );
    });
    ui.add_space(5.0);

    // Tela-style preflight: estimate the real activation envelope, including
    // reference media, and offer a one-click safe frame count. The submit path
    // applies the same cap so a stale/ignored warning cannot start an OOM job.
    let requested_frames = p.num_frames();
    let vram_total_gib = app.gpus.first().map(|g| g.vram_total_mb / 1024.0).unwrap_or(0.0);
    let (ref_images, ref_videos) = if mode == StudioMode::Ref2VA {
        (app.studio_ref_images.len(), app.studio_ref_videos.len())
    } else {
        (0, 0)
    };
    let advice = if p.split_gpu {
        vram_advice(p.width, p.height, requested_frames, vram_total_gib,
                    ref_videos > 0, ref_images)
    } else {
        None
    };
    let mut apply_cap = None;
    if let Some(advice) = advice {
        let over = requested_frames > advice.cap_frames
            || advice.estimated_peak_gb > advice.budget_gb;
        let peak = format!("{:.1}", advice.estimated_peak_gb);
        let budget = format!("{:.1}", advice.budget_gb);
        let policy = if advice.paged {
            tr(lang, "CPU paging")
        } else {
            tr(lang, "resident split")
        };
        let summary = crate::i18n::tf(
            lang,
            "Estimated VRAM {} GB · safe budget {} GB · {}",
            &[&peak, &budget, &policy],
        );
        ui.colored_label(
            if over { color::amber() } else { color::text3() },
            egui::RichText::new(summary).size(9.0),
        );
        if requested_frames > advice.cap_frames {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    color::amber(),
                    egui::RichText::new(crate::i18n::tf(
                        lang,
                        "{} frames exceeds the safe ~{}f limit for these references.",
                        &[&requested_frames, &advice.cap_frames],
                    ))
                    .size(9.0),
                );
                if ui.small_button(tr(lang, "Apply safe length")).clicked() {
                    apply_cap = Some(advice.cap_frames);
                }
            });
        }
        if requested_frames <= 124 && advice.estimated_peak_gb > advice.budget_gb {
            ui.colored_label(
                color::amber(),
                egui::RichText::new(tr(lang, "Minimum length may still exceed VRAM; lower the resolution before generating."))
                    .size(9.0),
            );
        }
        ui.add_space(4.0);
    }

    // FPS + sampling steps: two independent rows avoid their minimum slider
    // widths adding up and forcing the whole right column wider.
    for (label, value, range) in [
        ("FPS", &mut p.fps, 12..=30),
        (tr(lang, "Steps"), &mut p.steps, 1..=50),
    ] {
        ui.horizontal(|ui| {
            ui.colored_label(color::text2(), egui::RichText::new(label).size(10.0));
            ui.add(egui::Slider::new(value, range));
        });
        ui.add_space(3.0);
    }
    ui.add_space(5.0);

    // Seed + randomize.
    ui.horizontal(|ui| {
        ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "Seed")).size(10.0));
        ui.add(egui::DragValue::new(&mut p.seed).speed(1.0).range(0..=u32::MAX));
        ui.add_space(4.0);
        if ui.small_button(tr(lang, "🎲 random")).clicked() {
            p.seed = random_seed();
        }
    });
    ui.add_space(6.0);

    // Toggles that map straight to pipeline booleans.
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut p.embed_frames, tr(lang, "Embed frames"));
        ui.checkbox(&mut p.split_gpu, tr(lang, "Split GPU (3×V100)"));
        if ui
            .checkbox(&mut p.turbo_lora, tr(lang, "Turbo LoRA"))
            .changed()
            && p.turbo_lora
        {
            // The 4-step turbo adapter is trained for ~4 sampling steps.
            p.steps = 4;
        }
    });
    if p.turbo_lora && p.steps != 4 {
        ui.colored_label(
            color::teal(),
            egui::RichText::new(tr(lang, "Turbo LoRA hint")).size(9.0),
        );
    }
    if let Some(cap) = apply_cap {
        p.duration_sec = duration_for_frame_cap(cap, p.fps);
        app.set_toast(crate::i18n::tf(
            lang,
            "Duration set to {} frames to reduce VRAM peak",
            &[&cap],
        ));
    }
}

/// MODEL card — read-only list of exactly which components the submitted
/// workflow loads, so the user always knows what model is being called.
fn draw_model_card(ui: &mut egui::Ui, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    ui.colored_label(accent, egui::RichText::new(tr(lang, "MODEL")).size(10.5).strong());
    ui.add_space(6.0);
    for (k, v) in MODEL_INFO {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_sized(
                [72.0, 16.0],
                egui::Label::new(
                    egui::RichText::new(tr(lang, *k)).size(9.0).color(color::text3()),
                ),
            );
            let value_w = (ui.available_width() - 2.0).max(40.0);
            ui.add_sized(
                [value_w, 16.0],
                egui::Label::new(
                    egui::RichText::new(*v).monospace().size(8.0).color(color::text2()),
                )
                .truncate(),
            )
            .on_hover_text(*v);
        });
        ui.add_space(2.0);
    }
}

fn build_video_graph(app: &H3App, mode: StudioMode) -> serde_json::Value {
    let prompt = if app.studio_prompt.trim().is_empty() {
        "Swordswoman walks through bamboo, rain falling, cloak moving, volumetric light, cinematic, wuxia, 35mm.".to_string()
    } else {
        app.studio_prompt.clone()
    };

    // Read the user's Studio parameters — every control in the PARAMETERS
    // panel maps to one of these, so what you see is exactly what gets
    // submitted. `num_frames` is snapped to H3's 17k+5 grid automatically.
    let s = &app.studio_params;
    let split_gpu = s.split_gpu;
    let (width, height, num_frames, steps) = (s.width, s.height, s.num_frames(), s.steps);
    let (fps, seed, embed_frames) = (s.fps, s.seed, s.embed_frames);
    let turbo_lora = s.turbo_lora;
    match mode {
        StudioMode::T2VA => {
            let p = crate::workflows::T2VaParams {
                prompt, split_gpu, fps, height, width, num_frames, seed, steps, embed_frames,
                turbo_lora,
                prefix: "h3_t2va".into(),
            };
            crate::workflows::t2va_workflow(&p)
        }
        StudioMode::Fl2VA => {
            // Use the frames the user picked in the INPUTS panel; fall back to
            // the first server-listed input images, then to the bundled default.
            let default_img = "OK_033_00000.png";
            let first = fl2va_slot_image(app, Fl2VaSlot::First).unwrap_or_else(|| default_img.into());
            let last = fl2va_slot_image(app, Fl2VaSlot::Last)
                .or_else(|| fl2va_slot_image(app, Fl2VaSlot::First))
                .unwrap_or_else(|| default_img.into());
            let p = crate::workflows::Fl2VaParams {
                first_frame: first,
                last_frame: last,
                prompt, split_gpu, fps, height, width, num_frames, seed, steps, embed_frames,
                turbo_lora,
                prefix: "h3_fl2va".into(),
            };
            crate::workflows::fl2va_workflow(&p)
        }
        StudioMode::Ref2VA => {
            // Before the user explicitly adds references, preserve the old
            // behavior: use the first input-folder image when one exists.
            let mut reference_images = app.studio_ref_images.clone();
            if reference_images.is_empty() && app.studio_ref_videos.is_empty()
                && app.studio_ref_audios.is_empty()
            {
                if let Some(first) = app.input_images.first() {
                    reference_images.push(first.clone());
                }
            }
            // An explicit video/audio selection suppresses the legacy implicit
            // first image, so audio-only can be rejected instead of becoming i2v.
            let p = crate::workflows::Ref2VaParams {
                reference_images,
                reference_videos: app.studio_ref_videos.clone(),
                reference_audios: app.studio_ref_audios.clone(),
                prompt, split_gpu, fps, height, width, num_frames, seed, steps, embed_frames,
                turbo_lora,
                prefix: "h3_ref2va".into(),
            };
            crate::workflows::ref2va_workflow(&p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{duration_for_frame_cap, vram_advice, StudioParams};

    #[test]
    fn heavy_ref2va_caps_before_the_observed_oom_region() {
        let a = vram_advice(1344, 768, 243, 31.73, true, 6).unwrap();
        assert!(a.paged);
        assert_eq!(a.cap_frames, 124);
        let safe = vram_advice(1344, 768, 124, 31.73, true, 6).unwrap();
        assert!(safe.estimated_peak_gb <= safe.budget_gb);
    }

    #[test]
    fn ordinary_short_video_is_not_over_capped() {
        let a = vram_advice(1344, 768, 124, 31.73, false, 0).unwrap();
        assert_eq!(a.cap_frames, 141);
        assert!(a.estimated_peak_gb <= a.budget_gb);
    }

    #[test]
    fn lower_resolution_relaxes_the_cap() {
        let hd = vram_advice(1344, 768, 243, 31.73, true, 6).unwrap();
        let sd = vram_advice(1024, 576, 243, 31.73, true, 6).unwrap();
        assert!(sd.cap_frames > hd.cap_frames);
        assert_eq!(sd.cap_frames, 226);
    }

    #[test]
    fn safe_duration_round_trips_to_the_same_grid() {
        for cap in [124, 141, 192] {
            let params = StudioParams {
                duration_sec: duration_for_frame_cap(cap, 24),
                ..StudioParams::default()
            };
            assert_eq!(params.num_frames(), cap);
        }
    }
}

// ── Mode-distinct UI helpers ──────────────────────────────────────────────
// The whole point of these: the left INPUTS panel and the center preview
// overlay paint different geometry per mode, so switching modes feels like
// moving between genuinely different screens instead of one screen with a
// relabeled button.

/// Paint a thumbnail well at a fixed rect: dark fill + border, then the loaded
/// texture (requesting its bytes on first sight) or a silhouette placeholder.
/// Mirrors the image-workflow `input_well` but takes a caller-allocated rect so
/// thumbs can be dropped anywhere (panel grids or inside the preview well).
fn paint_thumb(
    ui: &mut egui::Ui,
    app: &mut H3App,
    key: &str,
    filename: Option<&str>,
    rect: Rect,
    accent: Color32,
) {
    ui.painter().rect_filled(rect, 8.0, color::well());
    ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
    let has = filename.map(|s| !s.is_empty()).unwrap_or(false);
    if has {
        let f = filename.unwrap();
        if app.textures.peek(key).is_none() && !app.pending_inputs.contains(key) {
            app.request_image_bytes(key, f);
        }
    }
    if has {
        if let Some(tex) = app.textures.peek(key) {
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
                Color32::WHITE,
            );
            return;
        }
    }
    crate::placeholder::silhouette(ui, rect, accent);
}

/// Dashed arrow from `from` to `to` (dashed shaft + filled arrowhead).
fn draw_arrow(ui: &mut egui::Ui, from: Pos2, to: Pos2, color: Color32) {
    let painter = ui.painter();
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (dash, gap, head) = (6.0f32, 4.0f32, 10.0f32);
    let mut t = 0.0;
    while t + dash < len - head {
        let a = Pos2::new(from.x + ux * t, from.y + uy * t);
        let b = Pos2::new(from.x + ux * (t + dash), from.y + uy * (t + dash));
        painter.line_segment([a, b], Stroke::new(1.6, color));
        t += dash + gap;
    }
    let tip = Pos2::new(from.x + ux * (len - 1.0), from.y + uy * (len - 1.0));
    let base = Pos2::new(tip.x - ux * 8.0, tip.y - uy * 8.0);
    let (px, py) = (-uy * 4.0, ux * 4.0);
    let pts = [
        Pos2::new(base.x + px, base.y + py),
        tip,
        Pos2::new(base.x - px, base.y - py),
    ];
    painter.add(egui::epaint::Shape::Path(egui::epaint::PathShape::convex_polygon(
        pts.to_vec(),
        color,
        Stroke::new(1.0, color),
    )));
}

/// T2V left panel — text-only info card + the prompt levers the model is
/// sensitive to. No image wells anywhere: reinforces "pure text".
fn draw_t2v_inputs(ui: &mut egui::Ui, _app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    let card = ui.allocate_exact_size(egui::vec2(ui.available_width(), 56.0), egui::Sense::hover()).0;
    ui.painter().rect_filled(card, 10.0, color::card());
    ui.painter().rect_stroke(card, 10.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
    ui.painter().rect_filled(Rect::from_min_size(card.min, egui::vec2(3.0, card.height())), 0.0, accent);
    ui.painter().text(
        Pos2::new(card.left() + 14.0, card.center().y - 8.0),
        Align2::LEFT_CENTER,
        tr(lang, "Text-only · no image needed"),
        FontId::new(12.0, FontFamily::Proportional),
        color::text(),
    );
    ui.painter().text(
        Pos2::new(card.left() + 14.0, card.center().y + 9.0),
        Align2::LEFT_CENTER,
        tr(lang, "Pure text · upload no images"),
        FontId::new(9.5, FontFamily::Proportional),
        color::text3(),
    );
    ui.add_space(12.0);

    ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "PROMPT DRIVES")).size(9.0).strong());
    ui.add_space(6.0);
    let levers: &[&str] = &[
        tr(lang, "Camera motion"),
        tr(lang, "Lighting"),
        tr(lang, "Subject motion"),
        tr(lang, "Ambient audio"),
    ];
    for lv in levers {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.5, accent);
            ui.add_space(6.0);
            ui.colored_label(color::text2(), egui::RichText::new(*lv).size(10.0));
        });
        ui.add_space(4.0);
    }
}

/// Truncate `s` to at most `max` visible characters, appending an ellipsis.
fn truncate_str(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// A small square close button whose "×" is drawn with egui shapes. The bundled
/// font lacks the ✕ glyph, so a text label renders as tofu ("?"); drawing it
/// directly avoids that entirely and matches the app's line-art icon style.
fn close_button(ui: &mut egui::Ui, size: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let hov = resp.hovered();
    ui.painter().rect_filled(rect, 6.0, if hov { color::card() } else { color::well() });
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(
            if hov { 1.4 } else { 1.0 },
            if hov { color::amber() } else { color::border() },
        ),
        StrokeKind::Middle,
    );
    let cx = rect.center().x;
    let cy = rect.center().y;
    let h = 5.0;
    let s = Stroke::new(1.6, color::text());
    ui.painter()
        .line_segment([egui::pos2(cx - h, cy - h), egui::pos2(cx + h, cy + h)], s);
    ui.painter()
        .line_segment([egui::pos2(cx - h, cy + h), egui::pos2(cx + h, cy - h)], s);
    resp.clicked()
}

/// A small pagination arrow button. Dimmed and click-through when `enabled` is
/// false (used for the asset-picker's prev / next page controls).
fn pager_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 24.0), egui::Sense::click());
    let hov = enabled && resp.hovered();
    ui.painter().rect_filled(rect, 6.0, if hov { color::card() } else { color::well() });
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(
            if hov { 1.4 } else { 1.0 },
            if hov { color::amber() } else { color::border() },
        ),
        StrokeKind::Middle,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.0, FontFamily::Proportional),
        if enabled { color::text() } else { color::text3() },
    );
    enabled && resp.clicked()
}

/// Resolve the image currently assigned to an FL2VA slot: the user's explicit
/// pick wins; otherwise fall back to the server-listed input-folder images so
/// the panel keeps working before the user picks anything.
fn fl2va_slot_image(app: &H3App, slot: Fl2VaSlot) -> Option<String> {
    let sel = match slot {
        Fl2VaSlot::First => app.studio_fl2va_first.clone(),
        Fl2VaSlot::Last => app.studio_fl2va_last.clone(),
    };
    if sel.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
        return sel;
    }
    let idx = match slot {
        Fl2VaSlot::First => 0,
        Fl2VaSlot::Last => 1,
    };
    app.input_images.get(idx).cloned()
}

/// Assign an image name to a slot and drop the well's cached texture so the new
/// image reloads on the next paint.
fn set_fl2va_slot(app: &mut H3App, slot: Fl2VaSlot, filename: String) {
    let key = slot.well_key();
    match slot {
        Fl2VaSlot::First => app.studio_fl2va_first = Some(filename),
        Fl2VaSlot::Last => app.studio_fl2va_last = Some(filename),
    }
    app.pending_inputs.remove(key);
    app.textures.remove(key);
}

/// Clear a slot back to its server-listed fallback.
fn clear_fl2va_slot(app: &mut H3App, slot: Fl2VaSlot) {
    let key = slot.well_key();
    match slot {
        Fl2VaSlot::First => app.studio_fl2va_first = None,
        Fl2VaSlot::Last => app.studio_fl2va_last = None,
    }
    app.pending_inputs.remove(key);
    app.textures.remove(key);
}

/// Append a Ref2VA reference, enforcing the same counts as the execution node.
fn add_ref_name(app: &mut H3App, target: AssetPickerTarget, name: String) -> Result<(), &'static str> {
    let len = match target {
        AssetPickerTarget::RefImage => app.studio_ref_images.len(),
        AssetPickerTarget::RefVideo => app.studio_ref_videos.len(),
        AssetPickerTarget::RefAudio => app.studio_ref_audios.len(),
        _ => return Ok(()),
    };
    let max = if target == AssetPickerTarget::RefImage { 9 } else { 3 };
    let message = match target {
        AssetPickerTarget::RefImage => "At most 9 reference images",
        AssetPickerTarget::RefVideo => "At most 3 reference videos",
        _ => "At most 3 reference audios",
    };
    if len >= max {
        return Err(message);
    }
    let total = app.studio_ref_images.len() + app.studio_ref_videos.len() + app.studio_ref_audios.len();
    if total >= 12 {
        return Err("At most 12 reference files in total");
    }
    match target {
        AssetPickerTarget::RefImage => app.studio_ref_images.push(name),
        AssetPickerTarget::RefVideo => app.studio_ref_videos.push(name),
        AssetPickerTarget::RefAudio => app.studio_ref_audios.push(name),
        _ => unreachable!(),
    }
    Ok(())
}

/// Open a native file picker and upload the chosen media into the server input
/// folder. `/upload/input_image` stores arbitrary bytes under their filename;
/// the execution node resolves that name for images, videos and audio alike.
fn pick_local_file(app: &mut H3App, target: AssetPickerTarget, lang: crate::i18n::Lang) {
    use crate::i18n::tf;
    let filters: &[&str] = match target.asset_type() {
        "video" => &["mp4", "webm", "mov", "avi", "mkv"],
        "audio" => &["wav", "mp3", "flac", "ogg", "m4a", "aac"],
        _ => &["png", "jpg", "jpeg", "webp", "bmp"],
    };
    if let Some(path) = rfd::FileDialog::new()
        .add_filter(target.asset_type(), filters)
        .pick_file()
    {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("upload.bin")
            .to_string();
        if let Ok(bytes) = std::fs::read(&path) {
            if target.is_ref() {
                if let Err(msg) = add_ref_name(app, target, filename.clone()) {
                    app.toast_warning(crate::i18n::tr(lang, msg));
                    return;
                }
            } else if let AssetPickerTarget::FirstFrame = target {
                set_fl2va_slot(app, Fl2VaSlot::First, filename.clone());
            } else if let AssetPickerTarget::LastFrame = target {
                set_fl2va_slot(app, Fl2VaSlot::Last, filename.clone());
            }
            let client = app.client.clone();
            let fname = filename.clone();
            std::thread::spawn(move || {
                let _ = client.upload_input_image(bytes, &fname);
            });
            // Force an immediate input-folder refresh so the new file is listed.
            app.last_poll = std::time::Instant::now() - std::time::Duration::from_secs(999);
            app.set_toast(tf(lang, "Uploading {} · input folder", &[&filename]));
        }
    }
}

/// Apply a resource-library asset. Input-folder assets are referenced directly
/// (strip `input/`); generated outputs are copied into the input folder first.
fn apply_picked_asset(app: &mut H3App, target: AssetPickerTarget, rel_path: &str, lang: crate::i18n::Lang) {
    use crate::i18n::{tf, tr};
    let name = if let Some(stripped) = rel_path.strip_prefix("input/") {
        stripped.to_string()
    } else {
        let name = rel_path.rsplit('/').next().unwrap_or("asset.bin");
        let client = app.client.clone();
        let rel = rel_path.to_string();
        let upload_name = name.to_string();
        std::thread::spawn(move || {
            if let Ok(bytes) = client.view_asset(&rel) {
                if !bytes.is_empty() {
                    let _ = client.upload_input_image(bytes, &upload_name);
                }
            }
        });
        name.to_string()
    };

    if target.is_ref() {
        if let Err(msg) = add_ref_name(app, target, name.clone()) {
            app.toast_warning(tr(lang, msg));
            return;
        }
    } else {
        let slot = if target == AssetPickerTarget::FirstFrame {
            Fl2VaSlot::First
        } else {
            Fl2VaSlot::Last
        };
        set_fl2va_slot(app, slot, name.clone());
        let slot_label = tr(lang, slot.name_key()).to_string();
        app.set_toast(tf(lang, "Set {} · {}", &[&slot_label, &name]));
    }
    app.last_poll = std::time::Instant::now() - std::time::Duration::from_secs(999);
}

/// Open the asset-library picker targeting `target`, resetting to page one.
fn open_asset_picker(app: &mut H3App, target: AssetPickerTarget) {
    app.studio_asset_picker = Some(target);
    app.studio_asset_picker_page = 0;
}

/// FL2VA left panel — two side-by-side frame wells (first / last). Each well is
/// clickable to pick from the asset library, and exposes two buttons: upload a
/// local file, or choose an image from the resource library.
fn draw_fl2va_inputs(ui: &mut egui::Ui, app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    let first = fl2va_slot_image(app, Fl2VaSlot::First);
    let last = fl2va_slot_image(app, Fl2VaSlot::Last).or_else(|| first.clone());
    let avail = ui.available_width();
    let gap = 10.0;
    let tw = (avail - gap) / 2.0;
    let th = 96.0;
    ui.horizontal(|ui| {
        draw_frame_slot(ui, app, lang, Fl2VaSlot::First, first.as_deref(), tw, th, accent);
        ui.add_space(gap);
        draw_frame_slot(ui, app, lang, Fl2VaSlot::Last, last.as_deref(), tw, th, accent);
    });
    ui.add_space(8.0);
    ui.colored_label(
        color::text3(),
        egui::RichText::new(tr(lang, "Interpolates from first frame to last frame")).size(9.5),
    );
}

/// One FL2VA frame column: label, clickable thumbnail well, filename caption,
/// and the two selection buttons (local upload / asset library) plus a clear
/// affordance when a frame is set.
fn draw_frame_slot(
    ui: &mut egui::Ui,
    app: &mut H3App,
    lang: crate::i18n::Lang,
    slot: Fl2VaSlot,
    filename: Option<&str>,
    tw: f32,
    th: f32,
    accent: Color32,
) {
    use crate::i18n::tr;
    let key = slot.well_key();
    let is_set = filename.map(|s| !s.is_empty()).unwrap_or(false);
    ui.vertical(|ui| {
        ui.set_width(tw);
        ui.colored_label(
            accent,
            egui::RichText::new(tr(lang, slot.label_key())).size(8.5).strong(),
        );
        ui.add_space(4.0);
        // Clickable well — opens the asset-library picker for this slot.
        let (r, resp) = ui.allocate_exact_size(egui::vec2(tw, th), egui::Sense::click());
        paint_thumb(ui, app, key, filename, r, accent);
        // Empty-state / hover hint drawn on top of the well.
        if !is_set || resp.hovered() {
            let pill = egui::Rect::from_center_size(
                egui::pos2(r.center().x, r.bottom() - 14.0),
                egui::vec2(tw.min(96.0), 18.0),
            );
            ui.painter().rect_filled(
                pill,
                9.0,
                Color32::from_rgba_premultiplied(0x0B, 0x12, 0x19, 200),
            );
            ui.painter().rect_stroke(pill, 9.0, Stroke::new(1.0, accent), StrokeKind::Middle);
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                tr(lang, "Click to pick"),
                FontId::new(8.5, FontFamily::Proportional),
                accent,
            );
        }
        if resp.clicked() {
            open_asset_picker(app, slot.picker_target());
        }
        ui.add_space(3.0);
        // Filename caption (truncated to the column width).
        ui.colored_label(
            color::text3(),
            egui::RichText::new(truncate_str(filename.unwrap_or("—"), 22))
                .monospace()
                .size(8.5),
        );
        ui.add_space(4.0);
        // Two selection buttons share the column width.
        let bw = (tw - 4.0) / 2.0;
        ui.horizontal(|ui| {
            if widgets::outline_button(ui, tr(lang, "Upload"), bw, 22.0) {
                pick_local_file(app, slot.picker_target(), lang);
            }
            ui.add_space(4.0);
            if widgets::outline_button(ui, tr(lang, "Library"), bw, 22.0) {
                open_asset_picker(app, slot.picker_target());
            }
        });
        if is_set {
            ui.add_space(2.0);
            if ui
                .add(
                    egui::Button::new(egui::RichText::new(tr(lang, "Clear")).size(8.5))
                        .frame(false),
                )
                .clicked()
            {
                clear_fl2va_slot(app, slot);
            }
        }
    });
}

/// Asset-library picker modal — lists assets of the requested media type and
/// assigns a click to the active frame slot or Ref2VA reference group.
pub fn draw_asset_picker(app: &mut H3App, ctx: &egui::Context) {
    use crate::i18n::tr;
    let Some(target) = app.studio_asset_picker else {
        return;
    };
    let lang = app.lang();

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.studio_asset_picker = None;
        return;
    }

    // Collect image assets up front (clone out of app.assets so we can borrow
    // app mutably inside the window closure for thumbnail requests).
    struct AssetCard {
        key: String,
        name: String,
        rel_path: String,
    }
    let mut cards: Vec<AssetCard> = Vec::new();
    if let Some(arr) = app.assets.get("assets").and_then(|v| v.as_array()) {
        for a in arr {
            let at = a.get("asset_type").and_then(|t| t.as_str()).unwrap_or("image");
            if at != target.asset_type() {
                continue;
            }
            let rel = a
                .get("relative_path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if rel.is_empty() {
                continue;
            }
            let id = a.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            cards.push(AssetCard {
                key: format!("asset-{}", id),
                name: a
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("asset")
                    .to_string(),
                rel_path: rel,
            });
        }
    }

    let screen = ctx.screen_rect();
    let win_w = 640.0f32.min(screen.width() - 40.0);
    let win_h = 460.0f32.min(screen.height() - 40.0);
    let win_pos = egui::pos2(
        ((screen.width() - win_w) / 2.0).max(0.0),
        ((screen.height() - win_h) / 2.0).max(0.0),
    );

    let title = match target {
        AssetPickerTarget::FirstFrame => tr(lang, "Select first frame"),
        AssetPickerTarget::LastFrame => tr(lang, "Select last frame"),
        AssetPickerTarget::RefImage => tr(lang, "Select reference image"),
        AssetPickerTarget::RefVideo => tr(lang, "Select reference video"),
        AssetPickerTarget::RefAudio => tr(lang, "Select reference audio"),
    };
    let mut picked: Option<String> = None;
    let mut close = false;

    egui::Window::new("__fl2va_asset_picker__")
        .id(egui::Id::new("fl2va-asset-picker"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_pos(win_pos)
        .fixed_size(egui::vec2(win_w, win_h))
        .frame(Frame::none().fill(color::bg()).inner_margin(16.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(
                    color::text(),
                    egui::RichText::new(title).size(15.0).strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_button(ui, 26.0) {
                        close = true;
                    }
                });
            });
            ui.add_space(4.0);
            let subtitle = match target {
                AssetPickerTarget::RefVideo => tr(lang, "Choose a video from the resource library"),
                AssetPickerTarget::RefAudio => tr(lang, "Choose audio from the resource library"),
                _ => tr(lang, "Choose an image from the resource library"),
            };
            ui.colored_label(color::text3(), subtitle);
            ui.add_space(10.0);

            if cards.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(48.0);
                    let empty = match target {
                        AssetPickerTarget::RefVideo => tr(lang, "No videos in the library yet"),
                        AssetPickerTarget::RefAudio => tr(lang, "No audio in the library yet"),
                        _ => tr(lang, "No images in the library yet"),
                    };
                    ui.colored_label(color::text2(), empty);
                    ui.add_space(6.0);
                    let hint = match target {
                        AssetPickerTarget::RefVideo => tr(lang, "Upload videos on the Assets screen first"),
                        AssetPickerTarget::RefAudio => tr(lang, "Upload audio on the Assets screen first"),
                        _ => tr(lang, "Upload images on the Assets screen first"),
                    };
                    ui.colored_label(color::text3(), hint);
                });
            } else {
                // ── Pagination: only the current page is rendered and only its
                // thumbnails are requested, so a large library can't freeze the UI.
                const PAGE_SIZE: usize = 24;
                let total = cards.len();
                let total_pages = (total + PAGE_SIZE - 1) / PAGE_SIZE;
                if app.studio_asset_picker_page >= total_pages {
                    app.studio_asset_picker_page = 0;
                }
                let page = app.studio_asset_picker_page;
                let start = page * PAGE_SIZE;
                let end = (start + PAGE_SIZE).min(total);
                let page_cards = &cards[start..end];
                // Request thumbnails only for cards on the current page.
                if target.asset_type() == "image" {
                    for c in page_cards {
                        if app.textures.peek(&c.key).is_none() && !app.pending_inputs.contains(&c.key) {
                            app.request_asset_bytes(&c.key, &c.rel_path);
                        }
                    }
                }
                let grid_h = win_h - 150.0;
                egui::ScrollArea::vertical()
                    .id_salt("studio_asset_picker_scroll")
                    .max_height(grid_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let cols = 4usize;
                        let card_w =
                            (ui.available_width() - (cols - 1) as f32 * 10.0) / cols as f32;
                        let card_h = 130.0;
                        for row in page_cards.chunks(cols) {
                            ui.horizontal(|ui| {
                                for (i, c) in row.iter().enumerate() {
                                    if i > 0 {
                                        ui.add_space(10.0);
                                    }
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(card_w, card_h),
                                        egui::Sense::click(),
                                    );
                                    let hov = resp.hovered();
                                    ui.painter().rect_filled(
                                        rect,
                                        8.0,
                                        if hov { color::card() } else { color::well() },
                                    );
                                    ui.painter().rect_stroke(
                                        rect,
                                        8.0,
                                        Stroke::new(
                                            if hov { 1.4 } else { 1.0 },
                                            if hov { color::amber() } else { color::border() },
                                        ),
                                        StrokeKind::Middle,
                                    );
                                    let thumb = Rect::from_min_size(
                                        Pos2::new(rect.left() + 6.0, rect.top() + 6.0),
                                        egui::vec2(rect.width() - 12.0, rect.height() - 30.0),
                                    );
                                    if let Some(tex) = app.textures.peek(&c.key) {
                                        ui.painter().rect_filled(thumb, 6.0, color::thumb());
                                        ui.painter().image(
                                            tex.id(),
                                            thumb,
                                            Rect::from_min_size(Pos2::ZERO, egui::vec2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    } else if target.asset_type() == "image" {
                                        crate::placeholder::silhouette(ui, thumb, color::amber());
                                    } else {
                                        let kind = if target == AssetPickerTarget::RefVideo { "VIDEO" } else { "AUDIO" };
                                        ui.painter().text(
                                            thumb.center(),
                                            Align2::CENTER_CENTER,
                                            kind,
                                            FontId::new(11.0, FontFamily::Monospace),
                                            color::amber(),
                                        );
                                    }
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 8.0, rect.bottom() - 10.0),
                                        Align2::LEFT_CENTER,
                                        truncate_str(&c.name, 20),
                                        FontId::new(9.0, FontFamily::Proportional),
                                        color::text(),
                                    );
                                    if resp.clicked() {
                                        picked = Some(c.rel_path.clone());
                                    }
                                }
                            });
                            ui.add_space(10.0);
                        }
                    });

                // Footer: item count + prev / next page controls.
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.colored_label(
                        color::text3(),
                        egui::RichText::new(format!("{} {}", total, tr(lang, "images"))).size(9.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pager_button(ui, ">", page + 1 < total_pages) {
                            app.studio_asset_picker_page += 1;
                        }
                        ui.add_space(8.0);
                        ui.colored_label(
                            color::text2(),
                            egui::RichText::new(format!("{} / {}", page + 1, total_pages))
                                .size(10.0)
                                .strong(),
                        );
                        ui.add_space(8.0);
                        if pager_button(ui, "<", page > 0) {
                            app.studio_asset_picker_page -= 1;
                        }
                    });
                });
            }
        });

    if close {
        app.studio_asset_picker = None;
    }
    if let Some(rel) = picked {
        apply_picked_asset(app, target, &rel, lang);
        app.studio_asset_picker = None;
    }
}

fn ref_section_header(
    ui: &mut egui::Ui,
    lang: crate::i18n::Lang,
    title: &str,
    count: usize,
    max: usize,
    target: AssetPickerTarget,
    app: &mut H3App,
    accent: Color32,
) {
    use crate::i18n::tr;
    ui.horizontal(|ui| {
        ui.colored_label(
            accent,
            egui::RichText::new(format!("{title}  {count}/{max}")).size(9.0).strong(),
        );
        let gap = (ui.available_width() - 110.0).max(4.0);
        ui.add_space(gap);
        if widgets::outline_button(ui, tr(lang, "Upload"), 50.0, 19.0) {
            pick_local_file(app, target, lang);
        }
        if widgets::outline_button(ui, tr(lang, "Library"), 52.0, 19.0) {
            open_asset_picker(app, target);
        }
    });
}

/// Ref2VA left panel — up to 9 images, 3 videos and 3 audios (12 files total).
fn draw_ref2va_inputs(ui: &mut egui::Ui, app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    let images = app.studio_ref_images.clone();
    let videos = app.studio_ref_videos.clone();
    let audios = app.studio_ref_audios.clone();

    // No nested vertical scroll area here: the whole Studio page scrolls.
    // A second scroll viewport clipped the video/audio groups in the narrow
    // left column. push_id keeps the reference widgets' IDs distinct.
    ui.push_id("studio_ref_media", |ui| {
            ref_section_header(ui, lang, tr(lang, "IMAGES"), images.len(), 9, AssetPickerTarget::RefImage, app, accent);
            ui.add_space(5.0);
            if images.is_empty() {
                ui.colored_label(
                    color::text3(),
                    egui::RichText::new(tr(lang, "Up to 9 images; empty uses the first input image"))
                        .size(9.0),
                );
            } else {
                let cols = 3usize;
                let gap = 6.0;
                let tw = (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
                let mut remove = None;
                for i in (0..images.len()).step_by(cols) {
                    if i > 0 {
                        ui.add_space(5.0);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for j in i..(i + cols).min(images.len()) {
                            let Some(item_name) = images.get(j) else { continue };
                            ui.vertical(|ui| {
                                ui.set_width(tw);
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(tw, 54.0),
                                    egui::Sense::hover(),
                                );
                                let key = format!("studio_ref_img_{j}_{item_name}");
                                paint_thumb(ui, app, &key, Some(item_name), r, accent);
                                let row_w = ui.available_width();
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    ui.add_sized(
                                        [row_w - 20.0, 16.0],
                                        egui::Label::new(
                                            egui::RichText::new(truncate_str(item_name, 12))
                                                .size(8.0)
                                                .color(color::text3()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(item_name);
                                    if close_button(ui, 16.0) {
                                        remove = Some(j);
                                    }
                                });
                            });
                        }
                    });
                }
                if let Some(i) = remove {
                    let name = app.studio_ref_images.remove(i);
                    let key = format!("studio_ref_img_{i}_{name}");
                    app.pending_inputs.remove(&key);
                    app.textures.remove(&key);
                }
            }

            ui.add_space(10.0);
            ref_section_header(ui, lang, tr(lang, "VIDEOS"), videos.len(), 3, AssetPickerTarget::RefVideo, app, accent);
            ui.add_space(3.0);
            ui.colored_label(
                color::text3(),
                egui::RichText::new(tr(lang, "2–15s each · total ≤15s")).size(8.5),
            );
            let mut remove_video = None;
            for (i, name) in videos.iter().enumerate() {
                let row_w = ui.available_width();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_sized(
                        [row_w - 26.0, 18.0],
                        egui::Label::new(
                            egui::RichText::new(format!("{}. {}", i + 1, name)).size(9.0),
                        )
                        .truncate(),
                    );
                    if close_button(ui, 18.0) {
                        remove_video = Some(i);
                    }
                });
            }
            if let Some(i) = remove_video {
                app.studio_ref_videos.remove(i);
            }

            ui.add_space(10.0);
            ref_section_header(ui, lang, tr(lang, "AUDIOS"), audios.len(), 3, AssetPickerTarget::RefAudio, app, accent);
            ui.add_space(3.0);
            ui.colored_label(
                color::text3(),
                egui::RichText::new(tr(lang, "2–15s each · total ≤15s · needs an image or video")).size(8.5),
            );
            let mut remove_audio = None;
            for (i, name) in audios.iter().enumerate() {
                let row_w = ui.available_width();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_sized(
                        [row_w - 26.0, 18.0],
                        egui::Label::new(
                            egui::RichText::new(format!("{}. {}", i + 1, name)).size(9.0),
                        )
                        .truncate(),
                    );
                    if close_button(ui, 18.0) {
                        remove_audio = Some(i);
                    }
                });
            }
            if let Some(i) = remove_audio {
                app.studio_ref_audios.remove(i);
            }
        });
        ui.add_space(5.0);
        ui.colored_label(
            color::text3(),
            egui::RichText::new(tr(lang, "Up to 12 files total · reference guides look, motion and sound")).size(9.0),
        );
}
