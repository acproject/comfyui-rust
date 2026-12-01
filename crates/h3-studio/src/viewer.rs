//! Modal reference-material viewer.
//!
//! Supports three media kinds, rendered in a topmost overlay drawn from
//! `H3App::update` (after the central panel, like the toast):
//!   - images → egui texture (existing `TextureCache`),
//!   - audio  → `media::AudioPlayer` (symphonia decode + cpal output),
//!   - video  → `media::VideoPlayer` (ffmpeg CLI → raw RGBA pipe).
//!
//! Bytes are fetched on a background thread (network) and player construction
//! (decode/ffprobe) is also off-thread, so the render loop never blocks.

use crate::app::H3App;
use crate::i18n::{tr, tf};
use crate::media::{
    has_ffmpeg, kind_from_name, AudioPlayer, MediaKind, PlayerInit, VideoPlayer, ViewerSource,
};
use crate::theme::color;
use egui::{Align2, Color32, FontId, FontFamily, Rect, Sense, Stroke, StrokeKind};
use std::sync::mpsc;

pub(crate) struct Viewer {
    pub open: bool,
    source: Option<ViewerSource>,
    name: String,
    kind: MediaKind,
    loading: bool,
    error: Option<String>,
    bytes: Option<Vec<u8>>,
    bytes_rx: Option<mpsc::Receiver<Result<Vec<u8>, String>>>,
    player_rx: Option<mpsc::Receiver<Result<PlayerInit, String>>>,
    audio: Option<AudioPlayer>,
    video: Option<VideoPlayer>,
    video_tex: Option<egui::TextureHandle>,
    last_frame_idx: u64, // u64::MAX sentinel so the very first frame (idx 0) uploads
    waveform: Option<Vec<f32>>,
    img_dims: Option<(u32, u32)>,
    img_key: String,
    autoplay_started: bool,
    /// Last user-dragged window position; `None` → center on open.
    window_pos: Option<egui::Pos2>,
}

impl Default for Viewer {
    fn default() -> Self {
        Viewer::closed()
    }
}

impl Viewer {
    fn closed() -> Self {
        Viewer {
            open: false,
            source: None,
            name: String::new(),
            kind: MediaKind::Unknown,
            loading: false,
            error: None,
            bytes: None,
            bytes_rx: None,
            player_rx: None,
            audio: None,
            video: None,
            video_tex: None,
            last_frame_idx: u64::MAX,
            waveform: None,
            img_dims: None,
            img_key: String::new(),
            autoplay_started: false,
            window_pos: None,
        }
    }

    /// Open a viewer for `name`. `kind` may be supplied as a hint; when `Unknown`
    /// it is inferred from the filename extension.
    pub(crate) fn open(
        source: ViewerSource,
        name: String,
        kind: MediaKind,
        bytes_rx: mpsc::Receiver<Result<Vec<u8>, String>>,
    ) -> Self {
        let kind = match kind {
            MediaKind::Unknown => kind_from_name(&name),
            k => k,
        };
        let img_key = format!(
            "viewer-img-{}-{}",
            name,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        Viewer {
            open: true,
            source: Some(source),
            name,
            kind,
            loading: true,
            error: None,
            bytes: None,
            bytes_rx: Some(bytes_rx),
            player_rx: None,
            audio: None,
            video: None,
            video_tex: None,
            last_frame_idx: u64::MAX,
            waveform: None,
            img_dims: None,
            img_key,
            autoplay_started: false,
            window_pos: None,
        }
    }

    /// Drain background channels (network bytes → player construction).
    pub(crate) fn poll(&mut self) {
        let mut got_bytes = false;
        if let Some(rx) = &self.bytes_rx {
            if let Ok(res) = rx.try_recv() {
                got_bytes = true;
                self.loading = false;
                match res {
                    Ok(b) => self.bytes = Some(b),
                    Err(e) => self.error = Some(e),
                }
            }
        }
        if got_bytes {
            self.bytes_rx = None;
            if self.bytes.is_some() {
                self.start_build();
            }
        }

        let mut got_player = false;
        if let Some(rx) = &self.player_rx {
            if let Ok(res) = rx.try_recv() {
                got_player = true;
                match res {
                    Ok(PlayerInit::Audio(a)) => self.audio = Some(a),
                    Ok(PlayerInit::Video(v)) => self.video = Some(v),
                    Ok(PlayerInit::None) => {}
                    Err(e) => self.error = Some(e),
                }
            }
        }
        if got_player {
            self.player_rx = None;
        }
    }

    /// Drain any decode-thread error into `self.error` so the UI can show it
    /// instead of hanging on "Loading…" forever.
    pub(crate) fn poll_decode_error(&mut self) {
        if self.error.is_some() {
            return;
        }
        if let Some(v) = &self.video {
            if let Some(err) = v.take_decode_error() {
                self.error = Some(err);
            }
        }
    }

    fn start_build(&mut self) {
        let bytes = match self.bytes.clone() {
            Some(b) => b,
            None => return,
        };
        let name = self.name.clone();
        let kind = self.kind;
        let (tx, rx) = mpsc::channel::<Result<PlayerInit, String>>();
        self.player_rx = Some(rx);
        std::thread::spawn(move || {
            let res = match kind {
                MediaKind::Audio => AudioPlayer::from_bytes(&bytes).map(PlayerInit::Audio),
                MediaKind::Video => VideoPlayer::from_bytes(&bytes, &name).map(PlayerInit::Video),
                _ => Ok(PlayerInit::None),
            };
            let _ = tx.send(res);
        });
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.audio = None;
        self.video = None;
        self.video_tex = None;
        self.bytes = None;
        self.bytes_rx = None;
        self.player_rx = None;
        self.error = None;
        self.loading = false;
        self.waveform = None;
        self.img_dims = None;
        self.source = None;
        self.window_pos = None;
    }

    /// Write the loaded bytes to a temp file and open it in the OS player.
    pub(crate) fn open_externally(&self) -> bool {
        let bytes = match &self.bytes {
            Some(b) => b,
            None => return false,
        };
        let path = crate::media::temp_path_for(&self.name);
        if std::fs::write(&path, bytes).is_err() {
            return false;
        }
        crate::media::open_path_externally(&path).is_ok()
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

pub(crate) fn draw(app: &mut H3App, ctx: &egui::Context) {
    if !app.viewer.open {
        return;
    }
    app.viewer.poll();
    app.viewer.poll_decode_error();

    // ESC closes.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.viewer.close();
        return;
    }

    // Autoplay once a player is ready.
    if !app.viewer.autoplay_started {
        let ready = app.viewer.audio.is_some()
            || app.viewer.video.is_some()
            || (app.viewer.bytes.is_some() && app.viewer.kind == MediaKind::Image);
        if ready {
            if let Some(a) = &app.viewer.audio {
                a.play();
            }
            if let Some(v) = &mut app.viewer.video {
                v.play();
            }
            app.viewer.autoplay_started = true;
        }
    }

    let lang = app.lang();
    let screen = ctx.screen_rect();

    // Dimmed backdrop — clicking outside the window closes the viewer.
    let backdrop = egui::Area::new(egui::Id::new("viewer-backdrop"))
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::BLACK.linear_multiply(0.65));
            resp
        })
        .inner;
    if backdrop.clicked() {
        app.viewer.close();
        return;
    }

    // Pre-resolve image dimensions so the window can size to the media's
    // aspect ratio instead of a fixed (often too-tall) default box.
    if app.viewer.img_dims.is_none() {
        if let Some(b) = &app.viewer.bytes {
            if let Ok(img) = image::load_from_memory(b) {
                app.viewer.img_dims = Some((img.width(), img.height()));
            }
        }
    }
    let aspect = media_aspect(&app.viewer);

    // Chrome: custom title bar + 14px frame padding each side + the rows
    // reserved below the media for playback controls / metadata.
    let title_h = 30.0;
    let margin = 20.0;
    // Extra vertical clearance: 100px top + 100px bottom (200 total) so the
    // viewer no longer nearly fills the screen. Horizontal stays at 20px.
    let v_margin = 120.0;
    let frame_pad = 28.0;
    let controls_reserve = match app.viewer.kind {
        // Matches `render_content`'s `controls_h` (controls/meta rows + gaps).
        MediaKind::Video => (66.0 + 8.0) + (22.0 + 4.0),
        MediaKind::Audio => 66.0 + 8.0,
        MediaKind::Image => 22.0 + 4.0,
        MediaKind::Unknown => 0.0,
    };
    // Hard caps on the whole viewer window (title + media + controls), so a
    // huge screen never produces an oversized preview dialog. The media budget
    // is derived from the same caps so the aspect fit stays correct.
    let max_win_w = 1100.0;
    let max_win_h = 880.0;
    let max_media_w = (screen.width() - margin * 2.0 - frame_pad)
        .min(max_win_w - frame_pad)
        .max(360.0);
    let max_media_h = (screen.height() - v_margin * 2.0 - title_h - frame_pad - controls_reserve - 16.0)
        .min(max_win_h - title_h - 6.0 - controls_reserve - frame_pad)
        .max(240.0);
    // Largest media rectangle that keeps the aspect ratio within the budget.
    let (media_w, media_h) = if max_media_w / max_media_h >= aspect {
        (max_media_h * aspect, max_media_h)
    } else {
        (max_media_w, max_media_w / aspect)
    };
    let media_w = media_w.clamp(360.0, max_media_w);
    let media_h = media_h.clamp(240.0, max_media_h);

    let win_w = media_w + frame_pad;
    let win_h = title_h + 6.0 + media_h + controls_reserve + frame_pad;
    // Hard clamp so the whole window (incl. title bar) never leaves the screen,
    // and never exceeds the 1100×880 dialog cap.
    let win_w = win_w
        .min(screen.width() - margin * 2.0)
        .min(max_win_w)
        .max(420.0);
    let win_h = win_h
        .min(screen.height() - v_margin * 2.0)
        .min(max_win_h)
        .max(360.0);

    // Center on open; remember where the user dragged it.
    let default_pos = egui::pos2(screen.center().x - win_w / 2.0, screen.center().y - win_h / 2.0);
    let win_pos = app.viewer.window_pos.unwrap_or(default_pos);
    let win_pos = egui::pos2(
        win_pos
            .x
            .clamp(screen.left(), (screen.right() - win_w).max(screen.left())),
        win_pos
            .y
            .clamp(screen.top(), (screen.bottom() - win_h).max(screen.top())),
    );

    egui::Window::new("")
        .id(egui::Id::new("viewer-win2"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        // `fixed_size` pins min=max=default to the clamped size every frame.
        // Without it egui's Resize state is persistent and monotonic
        // (`desired_size = max(desired_size, last_content_size)`), so the
        // window grows ~1px/frame and blows past the 880px cap. See resize.rs.
        .fixed_size(egui::vec2(win_w, win_h))
        .current_pos(win_pos)
        .frame(
            egui::Frame::NONE
                .fill(color::panel())
                .stroke(Stroke::new(1.0, color::border()))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(win_w - 28.0, win_h - 28.0));
            draw_title_bar(app, ui, lang, win_pos, title_h);
            render_content(app, ui, ctx, lang);
        });

    // Keep repainting so video frames / progress / audio position stay live.
    if app.viewer.open {
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

/// Aspect ratio (width / height) of the media being viewed, used to size the
/// window. Falls back to 4:3 while dimensions are still unknown.
fn media_aspect(viewer: &Viewer) -> f32 {
    let (w, h) = match viewer.kind {
        MediaKind::Image => viewer.img_dims,
        MediaKind::Video => viewer
            .video
            .as_ref()
            .map(|v| (v.width() as u32, v.height() as u32)),
        _ => None,
    }
    .unwrap_or((0, 0));
    if w > 0 && h > 0 {
        w as f32 / h as f32
    } else {
        4.0 / 3.0
    }
}

/// Custom title bar for the viewer: filename on the left, "open in system
/// player" + a prominent close button on the right. Dragging the bar moves
/// the window; its position is persisted in `Viewer::window_pos`.
fn draw_title_bar(
    app: &mut H3App,
    ui: &mut egui::Ui,
    lang: crate::i18n::Lang,
    win_pos: egui::Pos2,
    title_h: f32,
) {
    let (title_rect, title_resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), title_h), Sense::drag());

    // Bottom separator + filename (left).
    ui.painter().line_segment(
        [title_rect.left_bottom(), title_rect.right_bottom()],
        Stroke::new(1.0, color::border()),
    );
    ui.painter().text(
        egui::pos2(title_rect.left() + 10.0, title_rect.center().y),
        Align2::LEFT_CENTER,
        truncate(&app.viewer.name, 50),
        FontId::new(11.5, FontFamily::Proportional),
        color::text(),
    );

    // Right-aligned controls — drawn on top of the draggable bar so their
    // clicks take precedence over the drag.
    let mut right = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(title_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right.add_space(8.0);
    // Close button: bright-red fill with a painter-drawn X. The ✕ glyph
    // (U+2715) is missing from the loaded proportional font and rendered as
    // "?", so draw the cross with line segments instead.
    let (close_rect, close_resp) =
        right.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::click());
    let close_fill = if close_resp.hovered() {
        color::red().linear_multiply(1.15)
    } else {
        color::red()
    };
    right.painter().rect_filled(close_rect, 5.0, close_fill);
    let xp = 6.0;
    let xstroke = Stroke::new(1.8, Color32::WHITE);
    right.painter().line_segment(
        [
            close_rect.left_top() + egui::vec2(xp, xp),
            close_rect.right_bottom() - egui::vec2(xp, xp),
        ],
        xstroke,
    );
    right.painter().line_segment(
        [
            close_rect.right_top() + egui::vec2(-xp, xp),
            close_rect.left_bottom() + egui::vec2(xp, -xp),
        ],
        xstroke,
    );
    if close_resp.clicked() {
        app.viewer.close();
    }
    right.add_space(8.0);
    if right
        .button(tr(lang, "Open in system player"))
        .clicked()
    {
        if !app.viewer.open_externally() {
            app.set_toast(tr(lang, "Failed to load").to_string());
        }
    }

    if title_resp.dragged() {
        app.viewer.window_pos = Some(win_pos + title_resp.drag_delta());
    }
}

fn render_content(app: &mut H3App, ui: &mut egui::Ui, ctx: &egui::Context, lang: crate::i18n::Lang) {
    // The title bar (filename + external-open + close) is drawn by
    // `draw_title_bar`; leave a small gap before the media area.
    ui.add_space(2.0);

    let show_controls = matches!(
        app.viewer.kind,
        MediaKind::Audio | MediaKind::Video
    ) && app.viewer.error.is_none()
        && !app.viewer.loading;
    let show_meta = matches!(app.viewer.kind, MediaKind::Image | MediaKind::Video)
        && app.viewer.error.is_none()
        && !app.viewer.loading;
    // Reserve vertical space for the controls row + the metadata line (plus the
    // small gaps painted between them) so the controls aren't pushed below the
    // window's visible area. Must stay in sync with `controls_reserve` in draw().
    let controls_h = (if show_controls { 66.0 + 8.0 } else { 0.0 })
        + if show_meta { 22.0 + 4.0 } else { 0.0 };
    let avail = ui.available_size();
    let media_h = (avail.y - controls_h).max(120.0);
    let (media_rect, _) =
        ui.allocate_exact_size(egui::vec2(avail.x, media_h), Sense::hover());
    ui.painter().rect_filled(media_rect, 8.0, color::bg());
    ui.painter().rect_stroke(
        media_rect,
        8.0,
        Stroke::new(1.0, color::border()),
        StrokeKind::Middle,
    );

    if app.viewer.loading {
        centered_text(
            ui,
            media_rect,
            tr(lang, "Loading…"),
            13.0,
            color::text2(),
        );
    } else if let Some(err) = app.viewer.error.clone() {
        centered_text(
            ui,
            media_rect,
            &format!("{}: {}", tr(lang, "Failed to load"), err),
            12.0,
            color::amber(),
        );
    } else {
        match app.viewer.kind {
            MediaKind::Image => draw_image(app, ui, media_rect, ctx),
            MediaKind::Audio => draw_audio(app, ui, media_rect, lang),
            MediaKind::Video => draw_video(app, ui, media_rect, ctx, lang),
            MediaKind::Unknown => centered_text(
                ui,
                media_rect,
                tr(lang, "No preview available"),
                12.0,
                color::text2(),
            ),
        }
    }

    // Optional metadata line (resolution / frame rate) — uses the player's
    // probed dimensions once available.
    if !app.viewer.loading && app.viewer.error.is_none() {
        let meta = match app.viewer.kind {
            MediaKind::Video => app.viewer.video.as_ref().map(|v| {
                format!("{} × {} · {:.0} fps", v.width(), v.height(), v.fps)
            }),
            MediaKind::Image => app
                .viewer
                .img_dims
                .map(|(w, h)| format!("{} × {}", w, h)),
            _ => None,
        };
        if let Some(m) = meta {
            ui.add_space(4.0);
            ui.colored_label(color::text2(), m);
        }
    }

    if show_controls {
        ui.add_space(8.0);
        match app.viewer.kind {
            MediaKind::Audio => audio_controls(app, ui, lang),
            MediaKind::Video => video_controls(app, ui, lang),
            _ => {}
        }
    }
}

fn draw_image(app: &mut H3App, ui: &mut egui::Ui, rect: Rect, _ctx: &egui::Context) {
    let bytes = match &app.viewer.bytes {
        Some(b) => b,
        None => return,
    };
    // Resolve dimensions lazily (once).
    if app.viewer.img_dims.is_none() {
        let dims = app
            .viewer
            .bytes
            .as_ref()
            .and_then(|b| image::load_from_memory(b).ok())
            .map(|i| (i.width(), i.height()));
        app.viewer.img_dims = dims;
    }
    let (iw, ih) = app.viewer.img_dims.unwrap_or((0, 0));
    let key = app.viewer.img_key.clone();
    if let Some(tex) = app.textures.get(ui.ctx(), &key, bytes) {
        let [tw, th] = tex.size();
        let draw = fit_rect(rect, tw as f32, th as f32);
        ui.painter().image(
            tex.id(),
            draw,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            Color32::WHITE,
        );
        // Footer: dimensions + file size.
        let kb = bytes.len() / 1024;
        let footer = tf(
            app.lang(),
            "{} × {} · {} KB",
            &[&iw, &ih, &kb],
        );
        ui.painter().text(
            egui::pos2(rect.left() + 10.0, rect.bottom() - 16.0),
            Align2::LEFT_CENTER,
            footer,
            FontId::new(9.5, FontFamily::Monospace),
            color::text3(),
        );
    } else {
        centered_text(
            ui,
            rect,
            tr(app.lang(), "No preview available"),
            12.0,
            color::text2(),
        );
    }
}

fn draw_audio(app: &mut H3App, ui: &mut egui::Ui, rect: Rect, lang: crate::i18n::Lang) {
    // Waveform from decoded samples (computed once).
    if app.viewer.waveform.is_none() {
        if let Some(a) = &app.viewer.audio {
            app.viewer.waveform = Some(compute_peaks(a.samples(), 200));
        }
    }
    if let Some(peaks) = &app.viewer.waveform {
        let n = peaks.len();
        let bw = rect.width() / n as f32;
        for (i, &p) in peaks.iter().enumerate() {
            let bh = (p * rect.height() * 0.7).max(2.0);
            let x = rect.left() + i as f32 * bw;
            let y = rect.center().y - bh / 2.0;
            ui.painter().rect_filled(
                Rect::from_min_size(egui::pos2(x, y), egui::vec2(bw.max(1.0) - 1.0, bh)),
                1.0,
                color::indigo().linear_multiply(0.8),
            );
        }
    } else {
        centered_text(ui, rect, tr(lang, "Loading…"), 12.0, color::text2());
    }
}

fn draw_video(
    app: &mut H3App,
    ui: &mut egui::Ui,
    rect: Rect,
    ctx: &egui::Context,
    lang: crate::i18n::Lang,
) {
    let frame = app.viewer.video.as_ref().and_then(|v| v.latest_frame());
    if let Some(f) = frame {
        if f.idx != app.viewer.last_frame_idx {
            app.viewer.last_frame_idx = f.idx;
            let img = egui::ColorImage::from_rgba_unmultiplied([f.width, f.height], &f.data);
            let tex = app.viewer.video_tex.get_or_insert_with(|| {
                ctx.load_texture(
                    "viewer-video",
                    egui::ColorImage::new([1, 1], Color32::BLACK),
                    egui::TextureOptions::LINEAR,
                )
            });
            tex.set(img, egui::TextureOptions::LINEAR);
        }
    }
    if let Some(tex) = &app.viewer.video_tex {
        let [tw, th] = tex.size();
        let draw = fit_rect(rect, tw as f32, th as f32);
        ui.painter().image(
            tex.id(),
            draw,
            Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else if app.viewer.error.is_none() {
        // ffmpeg may still be spinning up; show a hint instead of a blank frame.
        let hint = if has_ffmpeg() {
            tr(lang, "Loading…")
        } else {
            tr(lang, "ffmpeg not found — install ffmpeg to preview video, or open in system player")
        };
        centered_text(ui, rect, hint, 11.0, color::text2());
    }
}

fn audio_controls(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang) {
    ui.horizontal(|ui| {
        let playing = app.viewer.audio.as_ref().map(|a| a.is_playing()).unwrap_or(false);
        let label = if playing { tr(lang, "Pause") } else { tr(lang, "Play") };
        if ui.button(label).clicked() {
            if let Some(a) = &app.viewer.audio {
                a.toggle();
            }
        }
        let (pos, dur) = app
            .viewer
            .audio
            .as_ref()
            .map(|a| (a.position(), a.duration()))
            .unwrap_or((0.0, 0.0));
        let mut t = pos;
        let slider = egui::Slider::new(&mut t, 0.0..=dur.max(0.0001))
            .show_value(false)
            .clamping(egui::SliderClamping::Never);
        if ui.add_sized([ui.available_width() - 120.0, 18.0], slider).changed() {
            if let Some(a) = &app.viewer.audio {
                a.seek(t);
            }
        }
        ui.label(format!("{} / {}", fmt_time(pos), fmt_time(dur)));
    });
}

fn video_controls(app: &mut H3App, ui: &mut egui::Ui, lang: crate::i18n::Lang) {
    ui.horizontal(|ui| {
        let playing = app.viewer.video.as_ref().map(|v| v.is_playing()).unwrap_or(false);
        let label = if playing { tr(lang, "Pause") } else { tr(lang, "Play") };
        if ui.button(label).clicked() {
            if let Some(v) = &mut app.viewer.video {
                v.toggle();
            }
        }
        let (pos, dur) = app
            .viewer
            .video
            .as_ref()
            .map(|v| (v.position(), v.duration()))
            .unwrap_or((0.0, 0.0));
        let mut t = pos;
        let slider = egui::Slider::new(&mut t, 0.0..=dur.max(0.0001))
            .show_value(false)
            .clamping(egui::SliderClamping::Never);
        if ui.add_sized([ui.available_width() - 120.0, 18.0], slider).changed() {
            if let Some(v) = &mut app.viewer.video {
                v.seek(t);
            }
        }
        ui.label(format!("{} / {}", fmt_time(pos), fmt_time(dur)));
    });
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn centered_text(ui: &egui::Ui, rect: Rect, text: &str, size: f32, col: Color32) {
    // Wrap long text by painting via a label-like layout; keep simple for short hints.
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::new(size, FontFamily::Proportional),
        col,
    );
}

fn fit_rect(container: Rect, w: f32, h: f32) -> Rect {
    if w <= 0.0 || h <= 0.0 {
        return container;
    }
    let scale = (container.width() / w).min(container.height() / h);
    let dw = w * scale;
    let dh = h * scale;
    let x = container.left() + (container.width() - dw) / 2.0;
    let y = container.top() + (container.height() - dh) / 2.0;
    Rect::from_min_size(egui::pos2(x, y), egui::vec2(dw, dh))
}

fn compute_peaks(samples: &[f32], bars: usize) -> Vec<f32> {
    let frames = samples.len() / 2; // stereo interleaved
    if frames == 0 || bars == 0 {
        return Vec::new();
    }
    let bucket = (frames / bars).max(1);
    let mut out = Vec::with_capacity(bars);
    for b in 0..bars {
        let start = b * bucket;
        let end = (start + bucket).min(frames);
        let mut peak = 0.0f32;
        for f in start..end {
            let m = (samples[f * 2].abs() + samples[f * 2 + 1].abs()) * 0.5;
            if m > peak {
                peak = m;
            }
        }
        out.push(peak.min(1.0));
    }
    out
}

fn fmt_time(t: f64) -> String {
    if !t.is_finite() || t < 0.0 {
        return "0:00".to_string();
    }
    let s = t as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let cut: String = s.chars().take(max - 1).collect();
        format!("{cut}…")
    } else {
        s.to_string()
    }
}
