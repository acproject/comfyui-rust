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
            StudioMode::Ref2VA => "INPUTS · REFERENCE IMAGES",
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
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(color::text3(), tr(lang, "switch: ⌘↵"));
        });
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
                    (tr(lang, "Ref2VA · reference image"), StudioMode::Ref2VA, false),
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
                    let first = app.input_images.get(0).cloned();
                    let last = app.input_images.get(1).cloned().or_else(|| first.clone());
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
                    // Strip of up to 4 reference thumbnails across the top.
                    let n = 4usize;
                    let (tw, th, gap) = (48.0f32, 48.0f32, 6.0f32);
                    let total_w = n as f32 * tw + (n as f32 - 1.0) * gap;
                    let start_x = well.center().x - total_w / 2.0;
                    let top = well.top() + 12.0;
                    for i in 0..n {
                        let fname = app.input_images.get(i).cloned();
                        let r = Rect::from_min_size(Pos2::new(start_x + i as f32 * (tw + gap), top), egui::vec2(tw, th));
                        let key = format!("studio_ref2va_{}", i);
                        paint_thumb(ui, app, &key, fname.as_deref(), r, mode.accent());
                    }
                    let label_rect = Rect::from_min_size(Pos2::new(well.left() + 14.0, top + th + 6.0), egui::vec2(84.0, 18.0));
                    ui.painter().rect_filled(label_rect, 9.0, mode.accent_dim());
                    ui.painter().text(label_rect.center(), Align2::CENTER_CENTER, tr(lang, "REFERENCE"), FontId::new(8.5, FontFamily::Monospace), mode.accent());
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
                ui.add(
                    egui::TextEdit::multiline(&mut app.studio_prompt)
                        .desired_rows(9)
                        .margin(egui::Margin::same(0))
                        .font(egui::TextStyle::Body)
                        .text_color(color::text())
                        .background_color(color::well())
                        .hint_text(tr(lang, mode.prompt_hint())),
                );
                ui.add_space(2.0);
                ui.colored_label(color::text3(), egui::RichText::new(tf(lang, "Mode  {}", &[&tr(lang, mode.prompt_label())])).size(10.0));
                ui.add_space(10.0);

                // ── PARAMETERS — every control maps to a real pipeline input. ──
                draw_params_panel(ui, app, lang, mode.accent());
                ui.add_space(10.0);

                // ── MODEL — read-only display of which files get loaded. ──
                draw_model_card(ui, lang, mode.accent());
                ui.add_space(12.0);

                if widgets::primary_button(ui, tr(lang, "Generate Video"), ui.available_width() - 2.0, 40.0) {
                    let graph = build_video_graph(app, mode);
                    app.submit_workflow(graph, &tf(lang, "Video · {}", &[&mode.label()]), crate::app::OutputSlot::None);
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
fn draw_params_panel(ui: &mut egui::Ui, app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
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

    // FPS + sampling steps.
    ui.horizontal(|ui| {
        ui.colored_label(color::text2(), egui::RichText::new("FPS").size(10.0));
        ui.add(egui::Slider::new(&mut p.fps, 12..=30));
        ui.add_space(8.0);
        ui.colored_label(color::text2(), egui::RichText::new(tr(lang, "Steps")).size(10.0));
        ui.add(egui::Slider::new(&mut p.steps, 1..=50));
    });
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
    ui.horizontal(|ui| {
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
}

/// MODEL card — read-only list of exactly which components the submitted
/// workflow loads, so the user always knows what model is being called.
fn draw_model_card(ui: &mut egui::Ui, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    ui.colored_label(accent, egui::RichText::new(tr(lang, "MODEL")).size(10.5).strong());
    ui.add_space(6.0);
    for (k, v) in MODEL_INFO {
        ui.horizontal(|ui| {
            ui.colored_label(color::text3(), egui::RichText::new(tr(lang, *k)).size(9.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.colored_label(color::text(), egui::RichText::new(*v).monospace().size(8.5));
            });
        });
        ui.add_space(2.0);
    }
}

fn build_video_graph(app: &H3App, mode: StudioMode) -> serde_json::Value {
    let image = app.input_images.first().cloned().unwrap_or_else(|| "OK_033_00000.png".into());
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
            let p = crate::workflows::Fl2VaParams {
                first_frame: image.clone(),
                last_frame: image.clone(),
                prompt, split_gpu, fps, height, width, num_frames, seed, steps, embed_frames,
                turbo_lora,
                prefix: "h3_fl2va".into(),
            };
            crate::workflows::fl2va_workflow(&p)
        }
        StudioMode::Ref2VA => {
            let p = crate::workflows::Ref2VaParams {
                reference_image: image.clone(),
                prompt, split_gpu, fps, height, width, num_frames, seed, steps, embed_frames,
                turbo_lora,
                prefix: "h3_ref2va".into(),
            };
            crate::workflows::ref2va_workflow(&p)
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

/// FL2VA left panel — two side-by-side frame wells (first / last) with a
/// dashed arrow in between, reading as "interpolate A → B".
fn draw_fl2va_inputs(ui: &mut egui::Ui, app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    // Clone out of app first so the mutable borrow of app (for paint_thumb)
    // doesn't conflict with the input_images borrow.
    let first = app.input_images.get(0).cloned();
    let last = app.input_images.get(1).cloned().or_else(|| first.clone());
    let avail = ui.available_width();
    let gap = 10.0;
    let tw = (avail - gap) / 2.0;
    let th = 96.0;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(tw);
            ui.colored_label(accent, egui::RichText::new(tr(lang, "FIRST FRAME")).size(8.5).strong());
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(tw, th), egui::Sense::hover());
            paint_thumb(ui, app, "studio_fl2va_first", first.as_deref(), r, accent);
            ui.add_space(3.0);
            ui.colored_label(color::text3(), egui::RichText::new(first.as_deref().unwrap_or("—")).monospace().size(8.5));
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(tw);
            ui.colored_label(accent, egui::RichText::new(tr(lang, "LAST FRAME")).size(8.5).strong());
            ui.add_space(4.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(tw, th), egui::Sense::hover());
            paint_thumb(ui, app, "studio_fl2va_last", last.as_deref(), r, accent);
            ui.add_space(3.0);
            ui.colored_label(color::text3(), egui::RichText::new(last.as_deref().unwrap_or("—")).monospace().size(8.5));
        });
    });
    ui.add_space(8.0);
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Interpolates from first frame to last frame")).size(9.5));
}

/// Ref2VA left panel — 2×2 grid of reference-image wells; empty slots show a
/// silhouette so the "up to 4 references" contract is visible.
fn draw_ref2va_inputs(ui: &mut egui::Ui, app: &mut H3App, lang: crate::i18n::Lang, accent: Color32) {
    use crate::i18n::tr;
    let avail = ui.available_width();
    let gap = 8.0;
    let tw = (avail - gap) / 2.0;
    let th = 88.0;
    let fnames: Vec<Option<String>> = (0..4).map(|i| app.input_images.get(i).cloned()).collect();
    for row in 0..2 {
        ui.horizontal(|ui| {
            for col in 0..2 {
                let idx = row * 2 + col;
                if col > 0 {
                    ui.add_space(gap);
                }
                ui.vertical(|ui| {
                    ui.set_width(tw);
                    ui.colored_label(accent, egui::RichText::new(format!("#{}", idx + 1)).size(8.5).strong());
                    ui.add_space(4.0);
                    let (r, _) = ui.allocate_exact_size(egui::vec2(tw, th), egui::Sense::hover());
                    let key = format!("studio_ref2va_{}", idx);
                    paint_thumb(ui, app, &key, fnames[idx].as_deref(), r, accent);
                });
            }
        });
        ui.add_space(6.0);
    }
    ui.add_space(4.0);
    ui.colored_label(color::text3(), egui::RichText::new(tr(lang, "Reference guides the subject's look and motion")).size(9.5));
}
