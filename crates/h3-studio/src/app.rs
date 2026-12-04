//! H3 Studio — application shell: sidebar, top bar, status bar, screen router.

pub mod icons;

use egui::{Align2, Color32, FontId, FontFamily, Margin, Stroke, StrokeKind};
use crate::theme::{color, metrics, typography};
use crate::widgets;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Projects,
    Storyboard,
    Characters,
    Assets,
    Studio,
    Queue,
    Gpu,
    Review,
    Export,
    RemoveBg,
    TextToImage,
    Cinematic,
    MultiView,
    Combined,
    /// Single-shot run screen: review first/last frame + prompt, press Run to
    /// submit, Back to return to the storyboard, or Stop while running.
    ShotRun,
}

impl Screen {
    pub fn from_name(name: &str) -> Option<Screen> {
        let n = name.to_lowercase();
        Some(match n.as_str() {
            "home" => Screen::Home,
            "projects" | "project" => Screen::Projects,
            "storyboard" | "sb" => Screen::Storyboard,
            "characters" | "character" => Screen::Characters,
            "assets" | "reference" | "reference-assets" => Screen::Assets,
            "studio" | "generation" | "fl2va" | "ref2va" => Screen::Studio,
            "queue" => Screen::Queue,
            "gpu" | "settings" => Screen::Gpu,
            "review" => Screen::Review,
            "export" => Screen::Export,
            "remove-background" | "removebackground" | "removebg" | "bg" => Screen::RemoveBg,
            "cinematic" | "cine" => Screen::Cinematic,
            "multiview" | "multi-view" | "4view" | "turnaround" => Screen::MultiView,
            "combined" | "pipeline" | "chain" => Screen::Combined,
            "text-to-image" | "text2image" | "t2i" | "txt2img" => Screen::TextToImage,
            "shot-run" | "run" | "shotrun" => Screen::ShotRun,
            _ => return None,
        })
    }

    pub fn title(&self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Projects => "Project",
            Screen::Storyboard => "Storyboard",
            Screen::Characters => "Character Library",
            Screen::Assets => "Reference Assets",
            Screen::Studio => "Generation Studio",
            Screen::Queue => "Generation Queue",
            Screen::Gpu => "GPU Monitor",
            Screen::Review => "Video Review",
            Screen::Export => "Export",
            Screen::RemoveBg => "Remove Background",
            Screen::TextToImage => "Text to Image",
            Screen::Cinematic => "Cinematic from Reference",
            Screen::MultiView => "Multi-View Turnaround",
            Screen::Combined => "Combined Pipeline",
            Screen::ShotRun => "Shot Run",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Screen::Home => "Local project library · 2 workers live · GPU 0/1/2",
            Screen::Projects => "Project workspace",
            Screen::Storyboard => "Bamboo Grove · Scene 01 · Rainy Bamboo Forest",
            Screen::Characters => "Reusable identity across projects · click a card to open the full asset panel",
            Screen::Assets => "Drag & drop to import · assign reference roles explicitly",
            Screen::Studio => "Bamboo Grove · S01 · Shot 003 — Rain walk through bamboo",
            Screen::Queue => "live · 3 running · 2 queued · 10 completed · 2 failed",
            Screen::Gpu => "3× NVIDIA V100 · separate memory pools",
            Screen::Review => "Bamboo Grove · S01 · Shot 002 · Sword drawn close-up · 4s",
            Screen::Export => "Bamboo Grove · 8 shots selected · project-level assembly",
            Screen::RemoveBg => "去背景 · isolate subject to transparent PNG · mock preview",
            Screen::TextToImage => "文生图 · pure text → image with Qwen-Image 2.1 · no reference input",
            Screen::Cinematic => "参卡图 → 电影画质 · reference-locked cinematic still · mock preview",
            Screen::MultiView => "人物 → 4 视图 · save merged 2×2 or each view individually · mock preview",
            Screen::Combined => "去背景 → 4 视图 chained · cinematic runs in parallel · mock overview",
            Screen::ShotRun => "Review first/last frame + prompt, then run",
        }
    }

    pub fn nav_tab(&self) -> Option<NavTab> {
        Some(match self {
            Screen::Home => NavTab::Home,
            Screen::Projects => NavTab::Projects,
            Screen::Storyboard => NavTab::Storyboard,
            Screen::Characters => NavTab::Characters,
            Screen::Assets => NavTab::Assets,
            Screen::Studio | Screen::RemoveBg | Screen::TextToImage | Screen::Cinematic | Screen::MultiView | Screen::Combined => NavTab::Studio,
            Screen::Queue => NavTab::Queue,
            Screen::Gpu => NavTab::Gpu,
            Screen::Review => NavTab::Review,
            Screen::Export => NavTab::Export,
            Screen::ShotRun => NavTab::Storyboard,
        })
    }
}

/// Categorizes a toast so its title, accent color, and border match the
/// design system's state palette (indigo info / teal success / amber warning /
/// red error — see H3_Studio_Design/00-design-system.svg).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

impl ToastKind {
    /// Accent color for the left bar, title, and (dimmed) border.
    pub fn accent(&self) -> Color32 {
        match self {
            ToastKind::Info => color::indigo(),
            ToastKind::Success => color::teal(),
            ToastKind::Warning => color::amber(),
            ToastKind::Error => color::red(),
        }
    }

    /// i18n key for the category title shown in the toast (提示/成功/警告/错误).
    pub fn title_key(&self) -> &'static str {
        match self {
            ToastKind::Info => "Info",
            ToastKind::Success => "Success",
            ToastKind::Warning => "Warning",
            ToastKind::Error => "Error",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home, Projects, Storyboard, Characters, Assets, Studio, Queue, Review, Export, Gpu,
}

impl NavTab {
    pub fn label(&self) -> &'static str {
        match self {
            NavTab::Home => "Home",
            NavTab::Projects => "Projects",
            NavTab::Storyboard => "Storyboard",
            NavTab::Characters => "Characters",
            NavTab::Assets => "Reference Assets",
            NavTab::Studio => "Generation Studio",
            NavTab::Queue => "Generation Queue",
            NavTab::Review => "Video Review",
            NavTab::Export => "Export",
            NavTab::Gpu => "Model & GPU Settings",
        }
    }
}

/// What the background telemetry worker sends back.
#[derive(Default)]
pub struct PollResult {
    pub ok: bool,
    pub gpus: Vec<crate::gpu::GpuInfo>,
    pub host: crate::gpu::HostInfo,
    pub queue: serde_json::Value,
    pub history_recent: serde_json::Value,
    pub assets: serde_json::Value,
    pub input_images: Vec<String>,
}

/// Which UI preview slot a generated output filename should populate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutputSlot { Cutout, Cinematic, Multiview, T2I, None }

impl Default for OutputSlot {
    fn default() -> Self { OutputSlot::None }
}

/// Message from a background workflow submission.
#[derive(Default)]
pub struct JobResult {
    pub ok: bool,
    pub msg: String,
    /// Output filenames discovered by polling /history/{prompt_id}, mapped to UI slots.
    pub outputs: Vec<(OutputSlot, String)>,
    /// prompt_id returned by the server (set on both the queued ack and the
    /// ready/error terminal messages) so the UI can correlate the job.
    pub prompt_id: Option<String>,
    /// When this job was submitted for a storyboard shot, the shot id so the
    /// ingest path can write status + output back onto the shot.
    pub shot_id: Option<String>,
    /// Which preview slot this submission targets (so the WS success event can
    /// backfill `last_*` even when filename-prefix classification misses).
    pub slot: OutputSlot,
}

/// Live progress for a running prompt_id, received over WebSocket.
#[derive(Debug, Clone)]
pub struct WsProgressEntry {
    pub value: f64,
    pub max: f64,
    pub updated: std::time::Instant,
}

#[derive(Default)]
pub struct AssetResult {
    pub key: String,
    pub bytes: Vec<u8>,
}

/// Pull every saved output filename out of a /history/{prompt_id} response
/// and classify it to a UI preview slot by its filename prefix.
///
/// `expected` is a fallback: the first image whose prefix doesn't classify is
/// assigned to `expected` (once). This keeps capture working when the server's
/// SaveImage naming differs from the `h3_*` prefixes the classifier expects.
fn extract_output_files(
    history: &serde_json::Value,
    prompt_id: &str,
    expected: Option<OutputSlot>,
) -> Option<Vec<(OutputSlot, String)>> {
    let outputs = history.get(prompt_id)?.get("outputs")?.as_object()?;
    let mut files = Vec::new();
    let mut fallback_assigned = false;
    for (_node, node_out) in outputs {
        for key in ["images", "gifs", "videos"] {
            if let Some(arr) = node_out.get(key).and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(fname) = item.get("filename").and_then(|v| v.as_str()) {
                        let mut slot = classify_slot(fname);
                        if slot == OutputSlot::None {
                            if let Some(exp) = expected {
                                if !fallback_assigned {
                                    slot = exp;
                                    fallback_assigned = true;
                                }
                            }
                        }
                        if slot != OutputSlot::None {
                            files.push((slot, fname.to_string()));
                        }
                    }
                }
            }
        }
    }
    if files.is_empty() { None } else { Some(files) }
}

/// Write a captured output filename into the matching `last_*` preview field.
impl H3App {
    fn apply_output_slot(&mut self, slot: OutputSlot, filename: &str) {
        match slot {
            OutputSlot::Cutout => self.last_cutout = Some(filename.to_string()),
            OutputSlot::Cinematic => self.last_cinematic = Some(filename.to_string()),
            OutputSlot::Multiview => self.last_multiview = Some(filename.to_string()),
            OutputSlot::T2I => self.last_t2i = Some(filename.to_string()),
            OutputSlot::None => {}
        }
    }
}

fn classify_slot(filename: &str) -> OutputSlot {
    if filename.starts_with("h3_bg") {
        OutputSlot::Cutout
    } else if filename.starts_with("h3_4view") {
        OutputSlot::Multiview
    } else if filename.starts_with("h3_cinematic") {
        OutputSlot::Cinematic
    } else if filename.starts_with("h3_t2i") {
        OutputSlot::T2I
    } else {
        OutputSlot::None
    }
}

/// Pull the first saved filename (image/video/audio) out of an outputs value,
/// regardless of which node produced it. Used to record a shot's output even
/// for video jobs (whose filenames don't match the h3_* image prefixes).
pub fn first_output_filename(outputs: &serde_json::Value) -> Option<String> {
    fn walk(v: &serde_json::Value, found: &mut Option<String>) {
        if found.is_some() {
            return;
        }
        match v {
            serde_json::Value::Object(map) => {
                if let Some(f) = map.get("filename").and_then(|x| x.as_str()) {
                    *found = Some(f.to_string());
                    return;
                }
                for val in map.values() {
                    walk(val, found);
                    if found.is_some() {
                        return;
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for val in arr {
                    walk(val, found);
                    if found.is_some() {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
    let mut found = None;
    walk(outputs, &mut found);
    found
}

/// First 8 chars of a prompt_id for compact log/row display.
fn short_id(prompt_id: &str) -> String {
    prompt_id.chars().take(8).collect()
}

/// Current wall-clock time as unix milliseconds (UTC). Used to persist
/// job start/end times that survive a restart (Instant does not serialize).
fn unix_ms_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct H3App {
    pub screen: Screen,
    pub server_url: String,
    pub client: crate::client::ComfyClient,
    pub local: crate::state::AppLocalState,

    pub gpus: Vec<crate::gpu::GpuInfo>,
    pub host: crate::gpu::HostInfo,
    pub connect_ok: bool,
    pub last_poll: std::time::Instant,
    pub queue: serde_json::Value,
    pub history_recent: serde_json::Value,
    pub input_images: Vec<String>,
    pub assets: serde_json::Value,

    /// Channel + sender used to deliver background telemetry/texture bytes.
    pub telemetry_rx: Option<std::sync::mpsc::Receiver<PollResult>>,
    pub telemetry_tx: Option<std::sync::mpsc::Sender<PollResult>>,
    pub texture_rx: Option<std::sync::mpsc::Receiver<AssetResult>>,
    pub texture_tx: Option<std::sync::mpsc::Sender<AssetResult>>,
    pub job_rx: Option<std::sync::mpsc::Receiver<JobResult>>,
    pub job_tx: Option<std::sync::mpsc::Sender<JobResult>>,

    /// Live WebSocket feed — real-time progress + execution lifecycle events.
    pub ws_rx: Option<std::sync::mpsc::Receiver<crate::ws::WsEvent>>,
    pub ws_connected: bool,
    /// prompt_id → live progress (value/max) from the last `progress` event.
    pub ws_progress: std::collections::HashMap<String, WsProgressEntry>,
    /// prompt_id → currently executing node id (from `executing` events).
    pub ws_node: std::collections::HashMap<String, String>,
    /// prompt_id → the instant execution started (for elapsed-time display).
    pub job_started_at: std::collections::HashMap<String, std::time::Instant>,
    /// prompt_id → the instant execution finished (success or error).
    pub job_completed_at: std::collections::HashMap<String, std::time::Instant>,
    /// prompt_id → wall-clock start (unix ms), for persisting completed-job
    /// start times across restarts (Instant is not serializable).
    pub job_started_wall: std::collections::HashMap<String, u64>,
    /// Persisted task-log feed (newest last). Replaces the old in-memory
    /// 300-line ring buffer; survives restarts and supports per-line delete.
    pub log_store: crate::log_store::LogStore,

    /// Input image key → source description for the last generated/uploaded image.
    pub selected_input_image: Option<String>,
    pub last_cutout: Option<String>,
    pub last_cinematic: Option<String>,
    pub last_multiview: Option<String>,
    pub last_t2i: Option<String>,
    /// prompt_id → which UI preview slot a standalone workflow submission
    /// targets. Lets the WS `execution_success` event (which carries the real
    /// output filename) backfill `last_*` even when filename-prefix
    /// classification misses. Consumed (removed) once the slot is set.
    pub prompt_slots: std::collections::HashMap<String, OutputSlot>,

    pub textures: TextureCache,
    pub pending_inputs: std::collections::HashSet<String>,
    pub toast: Option<(ToastKind, String, std::time::Instant)>,
    /// Modal reference-material viewer (image / audio / video).
    pub viewer: crate::viewer::Viewer,
    pub initialized: bool,
    pub multiview_save_as: crate::workflows::SaveAs,
    pub studio_mode: crate::screens::studio::StudioMode,
    pub studio_prompt: String,
    pub studio_params: crate::screens::studio::StudioParams,
    /// FL2VA first-frame image selection — a name resolvable under the server's
    /// input folder (e.g. "frame_a.png" or "images/frame_a.png"). `None` falls
    /// back to the first server-listed input image.
    pub studio_fl2va_first: Option<String>,
    /// FL2VA last-frame image selection. `None` falls back to the second
    /// server-listed input image, then to the first frame.
    pub studio_fl2va_last: Option<String>,
    /// Ref2VA ordered image references.
    pub studio_ref_images: Vec<String>,
    /// Ref2VA video references (2–15s each, 15s total; validated server-side).
    pub studio_ref_videos: Vec<String>,
    /// Ref2VA standalone audio references (2–15s each, 15s total).
    pub studio_ref_audios: Vec<String>,
    /// When set, the asset-library picker modal is open for this target.
    pub studio_asset_picker: Option<crate::screens::studio::AssetPickerTarget>,
    /// Current page inside the asset-library picker (0-based). Reset to 0 when
    /// the picker opens; only the current page's thumbnails are requested/rendered.
    pub studio_asset_picker_page: usize,
    pub cine_prompt: String,
    pub t2i_prompt: String,
    /// New-character modal (Characters screen) — open flag + input buffers.
    pub show_new_character: bool,
    pub new_character_name: String,
    pub new_character_role: String,
    /// Target project for a new character (chosen in the modal; defaults to the
    /// selected project). Characters are project-scoped (1 : n).
    pub new_character_project: Option<String>,
    /// Character id whose delete is pending two-step confirmation (Characters
    /// screen list).
    pub confirm_delete_character: Option<String>,
    /// Shot id opened in the run screen that hasn't been submitted yet.
    pub run_pending_shot_id: Option<String>,
    /// Screen to return to when the run screen's Back button is pressed.
    pub run_return_screen: Screen,
    /// Screen to return to when an image workflow screen's Back chip is pressed.
    pub workflow_return: Screen,

    /// Transient, in-memory UI selections/toggles (not persisted).
    pub ui: crate::ui_state::UiState,

    /// When set, the app captures its own window to this PNG after a few frames
    /// and exits. Used for headless screenshot verification (H3_SCREENSHOT_TO).
    pub screenshot_path: Option<String>,
    pub screenshot_taken: bool,
    pub frame: u64,
}

pub struct TextureCache {
    map: std::collections::HashMap<String, egui::TextureHandle>,
    failed: std::collections::HashSet<String>,
}

impl TextureCache {
    pub fn new() -> Self {
        TextureCache { map: Default::default(), failed: Default::default() }
    }

    /// Decode bytes → texture handle. Returns None if unusable.
    pub fn get(&mut self, ctx: &egui::Context, key: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
        if let Some(t) = self.map.get(key) { return Some(t.clone()); }
        if self.failed.contains(key) { return None; }
        let img = image::load_from_memory(bytes).ok()?;
        let size = [img.width() as usize, img.height() as usize];
        let rgba = img.to_rgba8();
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let texture = ctx.load_texture(format!("img-{}", key), color_image, egui::TextureOptions::LINEAR);
        self.map.insert(key.to_string(), texture.clone());
        Some(texture)
    }

    pub fn peek(&self, key: &str) -> Option<egui::TextureHandle> {
        self.map.get(key).cloned()
    }

    /// Drop a cached texture (e.g. when its asset is deleted).
    pub fn remove(&mut self, key: &str) {
        self.map.remove(key);
        self.failed.remove(key);
    }

    pub fn note_failure(&mut self, key: &str) {
        self.failed.insert(key.to_string());
    }
}

impl H3App {
    /// Current UI language, read from the persisted local state.
    pub fn lang(&self) -> crate::i18n::Lang {
        crate::i18n::Lang::from_str(&self.local.language)
    }

    pub fn set_language(&mut self, lang: crate::i18n::Lang) {
        self.local.language = lang.as_str().to_string();
        self.local.save();
    }

    pub fn new(initial_screen: Screen, server_url: String) -> Self {
        let local = crate::state::AppLocalState::load();
        // Live WebSocket feed for real-time progress / execution events.
        let (ws_tx, ws_rx) = std::sync::mpsc::channel::<crate::ws::WsEvent>();
        crate::ws::spawn(server_url.clone(), "h3-studio".to_string(), ws_tx);
        H3App {
            screen: initial_screen,
            client: crate::client::ComfyClient::new(&server_url),
            server_url,
            local,
            gpus: Vec::new(),
            host: crate::gpu::HostInfo::default(),
            connect_ok: false,
            last_poll: std::time::Instant::now() - std::time::Duration::from_secs(999),
            queue: serde_json::json!({"queue_running": [], "queue_pending": []}),
            history_recent: serde_json::json!({}),
            input_images: Vec::new(),
            assets: serde_json::json!({"assets": []}),
            telemetry_rx: None,
            telemetry_tx: None,
            texture_rx: None,
            texture_tx: None,
            job_rx: None,
            job_tx: None,
            ws_rx: Some(ws_rx),
            ws_connected: false,
            ws_progress: std::collections::HashMap::new(),
            ws_node: std::collections::HashMap::new(),
            job_started_at: std::collections::HashMap::new(),
            job_completed_at: std::collections::HashMap::new(),
            job_started_wall: std::collections::HashMap::new(),
            log_store: crate::log_store::LogStore::load(),
            selected_input_image: None,
            last_cutout: None,
            last_cinematic: None,
            last_multiview: None,
            last_t2i: None,
            prompt_slots: std::collections::HashMap::new(),
            textures: TextureCache::new(),
            pending_inputs: std::collections::HashSet::new(),
            toast: None,
            viewer: crate::viewer::Viewer::default(),
            initialized: false,
            multiview_save_as: crate::workflows::SaveAs::Merged,
            studio_mode: crate::screens::studio::StudioMode::default(),
            studio_prompt: String::new(),
            studio_params: crate::screens::studio::StudioParams::default(),
            studio_fl2va_first: None,
            studio_fl2va_last: None,
            studio_ref_images: Vec::new(),
            studio_ref_videos: Vec::new(),
            studio_ref_audios: Vec::new(),
            studio_asset_picker: None,
            studio_asset_picker_page: 0,
            cine_prompt: String::new(),
            t2i_prompt: String::new(),
            show_new_character: false,
            new_character_name: String::new(),
            new_character_role: String::new(),
            new_character_project: None,
            confirm_delete_character: None,
            run_pending_shot_id: None,
            run_return_screen: Screen::Storyboard,
            workflow_return: Screen::Characters,
            ui: crate::ui_state::UiState {
                new_project_aspect: "16:9".into(),
                new_project_style: "Cinematic Wuxia".into(),
                export_container: "MP4".into(),
                export_resolution: "2560×1440".into(),
                export_fps: "24".into(),
                export_select_all: true,
                export_selected: ["S01 · 001", "S01 · 002", "S01 · 003", "S01 · 004"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                review_version: 1,
                asset_page: 1,
                asset_page_size: 12,
                ..Default::default()
            },
            screenshot_path: std::env::var("H3_SCREENSHOT_TO").ok(),
            screenshot_taken: false,
            frame: 0,
        }
    }

    pub fn nav_to(&mut self, screen: Screen) {
        self.screen = screen;
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((ToastKind::Info, msg.into(), std::time::Instant::now()));
    }

    pub fn toast_success(&mut self, msg: impl Into<String>) {
        self.toast = Some((ToastKind::Success, msg.into(), std::time::Instant::now()));
    }

    pub fn toast_warning(&mut self, msg: impl Into<String>) {
        self.toast = Some((ToastKind::Warning, msg.into(), std::time::Instant::now()));
    }

    /// Open the modal reference-material viewer for an input image, asset, or
    /// output. Bytes are fetched off-thread; the viewer polls the channel each
    /// frame. Assigning drops any previously-open viewer (stopping playback).
    pub fn open_viewer(
        &mut self,
        source: crate::media::ViewerSource,
        name: String,
        kind: crate::media::MediaKind,
    ) {
        let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>, String>>();
        let client = self.client.clone();
        let src = source.clone();
        std::thread::spawn(move || {
            let res = match &src {
                crate::media::ViewerSource::Input(f) => client.view_input_image(f),
                crate::media::ViewerSource::Asset(p) => client.view_asset(p),
                crate::media::ViewerSource::Output(f) => client.view_output_image(f),
            };
            let _ = tx.send(res);
        });
        self.viewer = crate::viewer::Viewer::open(source, name, kind, rx);
    }

    pub fn toast_error(&mut self, msg: impl Into<String>) {
        self.toast = Some((ToastKind::Error, msg.into(), std::time::Instant::now()));
    }

    /// Lazily create the job result channel.
    fn ensure_job_channel(&mut self) -> std::sync::mpsc::Sender<JobResult> {
        if self.job_tx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel::<JobResult>();
            self.job_tx = Some(tx);
            self.job_rx = Some(rx);
        }
        self.job_tx.clone().unwrap()
    }

    /// Submit a workflow graph to the server in the background (no shot link).
    /// Surfaces a "Queued" toast immediately, then polls /history/{prompt_id}
    /// and surfaces a "Ready" toast once the saved output filenames appear, so
    /// the preview panel can fetch and display the real generated image.
    pub fn submit_workflow(&mut self, graph: serde_json::Value, label: &str, slot: OutputSlot) {
        self.submit_workflow_inner(graph, label, None, slot);
    }

    /// Submit a storyboard shot's workflow. Marks the shot Queued immediately
    /// (persisted) and threads `shot_id` through the job so the ingest path can
    /// write the returned prompt_id and, on completion, the output filename +
    /// Done/Failed status back onto the shot.
    pub fn submit_shot(&mut self, shot_id: &str, graph: serde_json::Value, label: &str) {
        if let Some(shot) = self.local.shot_mut(shot_id) {
            shot.status = crate::state::ShotStatus::Queued;
            shot.output = None;
            self.local.save();
        }
        self.submit_workflow_inner(graph, label, Some(shot_id.to_string()), OutputSlot::None);
    }

    /// Build the shot's workflow graph and submit it to the server. Called from
    /// the run screen's Run button — the storyboard only navigates here, it does
    /// not submit directly, so the user can review first/last frame + prompt.
    pub fn run_shot(&mut self, shot_id: &str) {
        let Some(shot) = self.local.shot(shot_id).map(|(_, _, s)| s.clone()) else {
            return;
        };
        let graph = crate::screens::build_shot_graph(self, &shot);
        let label = format!("Shot {:02} · {}", shot.number, shot.title);
        self.submit_shot(shot_id, graph, &label);
        // Optimistically mark Queued so the run screen flips to the
        // progress/Stop view immediately, before the async job result arrives.
        if let Some(shot) = self.local.shot_mut(shot_id) {
            if shot.status != crate::state::ShotStatus::Running {
                shot.status = crate::state::ShotStatus::Queued;
            }
            self.local.save();
        }
        self.run_pending_shot_id = None;
    }

    /// Stop a single shot's job: interrupt it if it is running, or remove it
    /// from the pending queue if it has not started. Marks the shot Failed
    /// locally so the UI reflects the stop before the server confirms.
    pub fn stop_shot(&mut self, shot_id: &str) {
        let (pid, status) = match self.local.shot(shot_id) {
            Some((_, _, s)) => (s.prompt_id.clone(), s.status),
            None => return,
        };
        let lang = self.lang();
        let Some(pid) = pid else {
            if let Some(shot) = self.local.shot_mut(shot_id) {
                shot.status = crate::state::ShotStatus::Failed;
                self.local.save();
            }
            self.run_pending_shot_id = None;
            self.toast_warning(crate::i18n::tr(lang, "Job stopped"));
            return;
        };
        let client = self.client.clone();
        let pid_t = pid.clone();
        let is_running = status == crate::state::ShotStatus::Running;
        std::thread::spawn(move || {
            if is_running {
                let _ = client.interrupt();
            } else {
                let _ = client.delete_queue(&[pid_t.clone()]);
            }
        });
        if let Some(shot) = self.local.shot_mut(shot_id) {
            shot.status = crate::state::ShotStatus::Failed;
            self.local.save();
        }
        self.ws_progress.remove(&pid);
        self.ws_node.remove(&pid);
        self.push_log(Some(pid.as_str()), format!("[{}] stopped by user", short_id(&pid)));
        self.toast_warning(crate::i18n::tr(lang, "Job stopped"));
    }

    /// Stop every active job: interrupt whatever is currently running and delete
    /// all pending queue entries. Backs the "Pause All" button in the queue
    /// screen (the server has no pause primitive, so this is a hard stop).
    pub fn stop_all_jobs(&mut self) {
        let ids = |key: &str| -> Vec<String> {
            self.queue
                .get(key)
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|i| i.get("prompt_id").and_then(|x| x.as_str()).map(String::from))
                .collect()
        };
        let running = ids("queue_running");
        let pending = ids("queue_pending");
        let lang = self.lang();
        if running.is_empty() && pending.is_empty() {
            self.set_toast(crate::i18n::tr(lang, "No active jobs to stop"));
            return;
        }
        let client = self.client.clone();
        let pending_t = pending.clone();
        let has_running = !running.is_empty();
        std::thread::spawn(move || {
            if has_running {
                let _ = client.interrupt();
            }
            if !pending_t.is_empty() {
                let _ = client.delete_queue(&pending_t);
            }
        });
        let all: Vec<String> = running.into_iter().chain(pending).collect();
        for pid in &all {
            let shot_id = self.local.shot_by_prompt(pid).map(|(_, _, s)| s.id.clone());
            if let Some(id) = shot_id {
                if let Some(shot) = self.local.shot_mut(&id) {
                    shot.status = crate::state::ShotStatus::Failed;
                }
            }
            self.ws_progress.remove(pid);
            self.ws_node.remove(pid);
            self.push_log(Some(pid.as_str()), format!("[{}] stopped by user", short_id(pid)));
        }
        self.local.save();
        self.toast_warning(crate::i18n::tr(lang, "All jobs stopped"));
    }

    /// Stop a job by its prompt_id. `running` selects `/interrupt` (currently
    /// executing) vs. queue deletion (pending). Backs the per-row Stop button
    /// in the queue screen. Marks any correlated shot Failed so the UI updates
    /// before the server confirms.
    pub fn stop_prompt(&mut self, pid: &str, running: bool) {
        let client = self.client.clone();
        let pid_t = pid.to_string();
        std::thread::spawn(move || {
            if running {
                let _ = client.interrupt();
            } else {
                let _ = client.delete_queue(&[pid_t.clone()]);
            }
        });
        let shot_id = self.local.shot_by_prompt(pid).map(|(_, _, s)| s.id.clone());
        if let Some(id) = shot_id {
            if let Some(shot) = self.local.shot_mut(&id) {
                shot.status = crate::state::ShotStatus::Failed;
            }
        }
        self.local.save();
        self.ws_progress.remove(pid);
        self.ws_node.remove(pid);
        self.push_log(Some(pid), format!("[{}] stopped by user", short_id(pid)));
        let lang = self.lang();
        self.toast_warning(crate::i18n::tr(lang, "Job stopped"));
    }

    fn submit_workflow_inner(
        &mut self,
        graph: serde_json::Value,
        label: &str,
        shot_id: Option<String>,
        slot: OutputSlot,
    ) {
        let tx = self.ensure_job_channel();
        let client = self.client.clone();
        let label_owned = label.to_string();
        let shot_id_owned = shot_id.clone();
        let lang = self.lang();
        // Tag generated outputs with the active project so they can be filtered
        // by project in the asset library.
        let project_id = self.local.selected_project_id.clone();
        std::thread::spawn(move || {
            let prompt_id = match client.submit_prompt(graph, "h3-studio", project_id.as_deref()) {
                Ok(resp) => {
                    let id = resp.get("prompt_id").and_then(|v| v.as_str()).unwrap_or("?").to_string();
                    Some(id)
                }
                Err(e) => {
                    let _ = tx.send(JobResult {
                        ok: false,
                        msg: format!("✗ {} — {}", label_owned, e),
                        outputs: Vec::new(),
                        prompt_id: None,
                        shot_id: shot_id_owned.clone(),
                        slot,
                    });
                    return;
                }
            };
            let id_str = prompt_id.clone().unwrap_or_default();
            let _ = tx.send(JobResult {
                ok: true,
                msg: crate::i18n::tf(lang, "✓ Queued ({}) · {}", &[&label_owned, &id_str]),
                outputs: Vec::new(),
                prompt_id: prompt_id.clone(),
                shot_id: shot_id_owned.clone(),
                slot,
            });
            // Poll history until the saved output(s) appear (≤ ~3 min).
            if let Some(id) = prompt_id {
                for attempt in 0..180 {
                    let delay = if attempt == 0 { 800 } else { 1000 };
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    if let Some(outs) = client
                        .history(&id)
                        .ok()
                        .and_then(|h| extract_output_files(&h, &id, Some(slot)))
                    {
                        if !outs.is_empty() {
                            let names: Vec<&str> = outs.iter().map(|(_, f)| f.as_str()).collect();
                            let joined = names.join(", ");
                            let _ = tx.send(JobResult {
                                ok: true,
                                msg: crate::i18n::tf(lang, "✓ Ready ({}) · {}", &[&label_owned, &joined]),
                                outputs: outs,
                                prompt_id: Some(id.clone()),
                                shot_id: shot_id_owned.clone(),
                                slot,
                            });
                            return;
                        }
                    }
                }
            }
        });
    }

    /// Lazily create the texture channel (shared by all in-flight image fetches).
    fn ensure_texture_channel(&mut self) -> std::sync::mpsc::Sender<AssetResult> {
        if self.texture_tx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel::<AssetResult>();
            self.texture_tx = Some(tx);
            self.texture_rx = Some(rx);
        }
        self.texture_tx.clone().unwrap()
    }

    /// Schedule a texture download in the background.
    /// `filename` is the server-relative input-image name.
    pub fn request_image_bytes(&mut self, key: &str, filename: &str) {
        if self.pending_inputs.contains(key) || self.textures.peek(key).is_some() { return; }
        self.pending_inputs.insert(key.to_string());
        let tx = self.ensure_texture_channel();
        let client = self.client.clone();
        let key_owned = key.to_string();
        let file_owned = filename.to_string();
        std::thread::spawn(move || {
            let result = client.view_input_image(&file_owned).unwrap_or_default();
            let _ = tx.send(AssetResult { key: key_owned, bytes: result });
        });
    }

    /// Schedule a texture download for an asset's relative_path (input or output).
    pub fn request_asset_bytes(&mut self, key: &str, relative_path: &str) {
        if self.pending_inputs.contains(key) || self.textures.peek(key).is_some() { return; }
        self.pending_inputs.insert(key.to_string());
        let tx = self.ensure_texture_channel();
        let client = self.client.clone();
        let key_owned = key.to_string();
        let path_owned = relative_path.to_string();
        std::thread::spawn(move || {
            let result = client.view_asset(&path_owned).unwrap_or_default();
            let _ = tx.send(AssetResult { key: key_owned, bytes: result });
        });
    }

    /// Delete an asset from the server. Removes it from the local `app.assets`
    /// snapshot immediately (optimistic — the 1.5s poll re-syncs from the
    /// server), drops its cached texture, and clears the selection if it was
    /// the selected card.
    pub fn delete_asset(&mut self, id: i64, key: &str) {
        let client = self.client.clone();
        std::thread::spawn(move || {
            let _ = client.delete_asset(id);
        });
        if let Some(arr) = self.assets.get_mut("assets").and_then(|v| v.as_array_mut()) {
            arr.retain(|a| a.get("id").and_then(|x| x.as_i64()) != Some(id));
        }
        self.pending_inputs.remove(key);
        self.textures.remove(key);
        if self.ui.selected_asset.as_deref() == Some(key) {
            self.ui.selected_asset = None;
        }
    }

    /// Schedule a texture download for a generated output file.
    /// `filename` is the output-relative name (e.g. "h3_bg_00000.png").
    pub fn request_output_bytes(&mut self, key: &str, filename: &str) {
        if self.pending_inputs.contains(key) || self.textures.peek(key).is_some() { return; }
        self.pending_inputs.insert(key.to_string());
        let tx = self.ensure_texture_channel();
        let client = self.client.clone();
        let key_owned = key.to_string();
        let file_owned = filename.to_string();
        std::thread::spawn(move || {
            let result = client.view_output_image(&file_owned).unwrap_or_default();
            let _ = tx.send(AssetResult { key: key_owned, bytes: result });
        });
    }

    /// Ingest background telemetry + texture payloads.
    fn ingest_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.telemetry_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(result) => {
                        self.connect_ok = result.ok;
                        if !result.gpus.is_empty() { self.gpus = result.gpus; }
                        self.host = result.host;
                        self.queue = result.queue;
                        self.history_recent = result.history_recent;
                        self.assets = result.assets;
                        self.input_images = result.input_images;
                        self.telemetry_tx = None;
                        self.telemetry_rx = None;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        let mut pending_texture_load = Vec::new();
        if let Some(rx) = self.texture_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(result) => pending_texture_load.push(result),
                    Err(_) => break,
                }
            }
        }
        for result in pending_texture_load {
            self.pending_inputs.remove(&result.key);
            if result.bytes.is_empty() {
                self.textures.note_failure(&result.key);
            } else {
                let _ = self.textures.get(ctx, &result.key, &result.bytes);
            }
        }
        // Live WebSocket events — progress, execution lifecycle, task log.
        self.ingest_ws_events();
        // Job results (workflow submissions).
        let mut job_results = Vec::new();
        if let Some(rx) = self.job_rx.as_ref() {
            while let Ok(result) = rx.try_recv() {
                job_results.push(result);
            }
        }
        for result in job_results {
            if result.ok {
                self.toast_success(result.msg.clone());
            } else {
                self.toast_error(result.msg.clone());
            }
            // Remember which preview slot this prompt targets, so the WS
            // execution_success event (which carries the real filename) can
            // backfill last_* even if prefix classification misses.
            if let Some(pid) = result.prompt_id.as_deref() {
                if result.slot != OutputSlot::None {
                    self.prompt_slots.insert(pid.to_string(), result.slot);
                }
            }
            // Resolve the shot this job belongs to (storyboard submissions).
            if let Some(shot_id) = result.shot_id.as_deref() {
                let mut changed = false;
                // Queued ack: write the server-issued prompt_id onto the shot.
                if let Some(pid) = result.prompt_id.as_deref() {
                    if let Some(shot) = self.local.shot_mut(shot_id) {
                        if shot.prompt_id.as_deref() != Some(pid) {
                            shot.prompt_id = Some(pid.to_string());
                            changed = true;
                        }
                    }
                }
                if !result.outputs.is_empty() {
                    // Terminal success for image workflows — record output + Done.
                    if let Some((_, fname)) = result.outputs.first() {
                        if let Some(shot) = self.local.shot_mut(shot_id) {
                            shot.output = Some(fname.clone());
                            shot.status = crate::state::ShotStatus::Done;
                            changed = true;
                        }
                    }
                } else if !result.ok {
                    if let Some(shot) = self.local.shot_mut(shot_id) {
                        shot.status = crate::state::ShotStatus::Failed;
                        changed = true;
                    }
                }
                if changed {
                    self.local.save();
                }
            }
            for (slot, filename) in &result.outputs {
                self.apply_output_slot(*slot, filename);
            }
            // Polling delivered the output — drop the slot reservation so a
            // later WS event can't clobber with a different file.
            if let Some(pid) = result.prompt_id.as_deref() {
                if !result.outputs.is_empty() {
                    self.prompt_slots.remove(pid);
                }
            }
        }
        // Bound the slot map (defensive; entries are normally consumed).
        if self.prompt_slots.len() > 1000 {
            self.prompt_slots.clear();
        }
    }

    /// Drain pending WebSocket events into the live progress maps, task log,
    /// and shot statuses.
    fn ingest_ws_events(&mut self) {
        let Some(rx) = self.ws_rx.as_ref() else { return };
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        if events.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let now_ms = unix_ms_now();
        for ev in events {
            match ev {
                crate::ws::WsEvent::Connected => {
                    self.ws_connected = true;
                    self.push_log(None, "ws · connected to server".into());
                }
                crate::ws::WsEvent::Disconnected => {
                    self.ws_connected = false;
                    self.push_log(None, "ws · disconnected, reconnecting…".into());
                }
                crate::ws::WsEvent::Status(q) => {
                    if q.get("queue_running").is_some() {
                        self.queue = q;
                    }
                }
                crate::ws::WsEvent::Progress { prompt_id, value, max, node } => {
                    self.ws_progress
                        .insert(prompt_id.clone(), WsProgressEntry { value, max, updated: now });
                    if !node.is_empty() {
                        self.ws_node.insert(prompt_id, node);
                    }
                }
                crate::ws::WsEvent::ExecStart { prompt_id } => {
                    self.job_started_at.insert(prompt_id.clone(), now);
                    self.job_started_wall.insert(prompt_id.clone(), now_ms);
                    // A re-run clears any prior terminal record so the row
                    // moves back to "running" instead of showing stale done.
                    self.local.completed_jobs.remove(&prompt_id);
                    self.ws_progress.remove(&prompt_id);
                    self.mark_shot_running(&prompt_id);
                    self.push_log(Some(prompt_id.as_str()), format!("[{}] execution_start", short_id(&prompt_id)));
                }
                crate::ws::WsEvent::Executing { prompt_id, node } => {
                    if let Some(n) = node.as_deref() {
                        self.ws_node.insert(prompt_id.clone(), n.to_string());
                        self.push_log(Some(prompt_id.as_str()), format!("[{}] executing node {}", short_id(&prompt_id), n));
                    }
                }
                crate::ws::WsEvent::ExecSuccess { prompt_id, output } => {
                    self.job_completed_at.insert(prompt_id.clone(), now);
                    let fname = first_output_filename(&output).unwrap_or_default();
                    self.mark_shot_done(&prompt_id, &fname);
                    // Record the terminal outcome locally so the queue can
                    // show it even if GET /history is slow/unavailable.
                    self.local.completed_jobs.insert(
                        prompt_id.clone(),
                        crate::state::CompletedJob {
                            status: "success".to_string(),
                            output: if fname.is_empty() { None } else { Some(fname.clone()) },
                            error: None,
                            started_at: self.job_started_wall.get(&prompt_id).copied(),
                            completed_at: now_ms,
                        },
                    );
                    self.local.save();
                    // Backfill the workflow preview slot with the real output
                    // filename. This path does NOT depend on filename-prefix
                    // classification, so the preview always matches what the
                    // queue log shows.
                    if let Some(slot) = self.prompt_slots.remove(&prompt_id) {
                        if !fname.is_empty() {
                            self.apply_output_slot(slot, &fname);
                        }
                    }
                    if fname.is_empty() {
                        self.push_log(Some(prompt_id.as_str()), format!("[{}] execution_success", short_id(&prompt_id)));
                    } else {
                        self.push_log(Some(prompt_id.as_str()), format!("[{}] execution_success · {}", short_id(&prompt_id), fname));
                    }
                }
                crate::ws::WsEvent::ExecError { prompt_id, error } => {
                    self.job_completed_at.insert(prompt_id.clone(), now);
                    self.mark_shot_failed(&prompt_id);
                    self.local.completed_jobs.insert(
                        prompt_id.clone(),
                        crate::state::CompletedJob {
                            status: "error".to_string(),
                            output: None,
                            error: Some(error.clone()),
                            started_at: self.job_started_wall.get(&prompt_id).copied(),
                            completed_at: now_ms,
                        },
                    );
                    self.local.save();
                    self.push_log(Some(prompt_id.as_str()), format!("[{}] execution_error · {}", short_id(&prompt_id), error));
                }
            }
        }
    }

    /// Append a log line, optionally tagged to a job (prompt_id). Persisted via
    /// [`crate::log_store::LogStore`]; flushed to disk on the 1.5s poll cadence.
    fn push_log(&mut self, prompt_id: Option<&str>, line: String) {
        self.log_store.append(prompt_id, line);
    }

    /// Delete a single persisted log entry by id (user clicked the row's ×).
    /// Saves immediately so the deletion survives a restart.
    pub fn delete_log(&mut self, id: &str) {
        if self.log_store.remove(id) {
            self.log_store.save();
        }
    }

    fn mark_shot_running(&mut self, prompt_id: &str) {
        let shot_id = self.local.shot_by_prompt(prompt_id).map(|(_, _, s)| s.id.clone());
        if let Some(id) = shot_id {
            if let Some(shot) = self.local.shot_mut(&id) {
                if shot.status != crate::state::ShotStatus::Running {
                    shot.status = crate::state::ShotStatus::Running;
                    self.local.save();
                }
            }
        }
    }

    fn mark_shot_done(&mut self, prompt_id: &str, output: &str) {
        let shot_id = self.local.shot_by_prompt(prompt_id).map(|(_, _, s)| s.id.clone());
        if let Some(id) = shot_id {
            if let Some(shot) = self.local.shot_mut(&id) {
                if !output.is_empty() {
                    shot.output = Some(output.to_string());
                }
                if shot.status != crate::state::ShotStatus::Done {
                    shot.status = crate::state::ShotStatus::Done;
                    self.local.save();
                }
            }
        }
    }

    fn mark_shot_failed(&mut self, prompt_id: &str) {
        let shot_id = self.local.shot_by_prompt(prompt_id).map(|(_, _, s)| s.id.clone());
        if let Some(id) = shot_id {
            if let Some(shot) = self.local.shot_mut(&id) {
                if shot.status != crate::state::ShotStatus::Failed {
                    shot.status = crate::state::ShotStatus::Failed;
                    self.local.save();
                }
            }
        }
    }

    /// Reconcile every shot's status from the live /queue + /history snapshots
    /// (authoritative fallback / complement to WebSocket events). Called once
    /// per poll tick.
    fn sync_shot_statuses(&mut self) {
        use crate::state::ShotStatus;
        let ids = |key: &str| -> std::collections::HashSet<String> {
            self.queue
                .get(key)
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|i| i.get("prompt_id").and_then(|x| x.as_str()).map(String::from))
                .collect()
        };
        let running = ids("queue_running");
        let pending = ids("queue_pending");
        let history = self.history_recent.as_object();

        // Snapshot (id, prompt_id) pairs to avoid borrowing self.local mutably
        // while iterating it.
        let pairs: Vec<(String, Option<String>)> = self
            .local
            .projects
            .iter()
            .flat_map(|p| p.scenes.iter())
            .flat_map(|s| s.shots.iter())
            .map(|s| (s.id.clone(), s.prompt_id.clone()))
            .collect();

        let mut changed = false;
        for (shot_id, pid) in pairs {
            let Some(pid) = pid else { continue };
            let new_status = if running.contains(&pid) {
                ShotStatus::Running
            } else if pending.contains(&pid) {
                ShotStatus::Queued
            } else if let Some(h) = history.and_then(|m| m.get(&pid)) {
                match h.get("status") {
                    Some(serde_json::Value::String(s)) if s == "Completed" => ShotStatus::Done,
                    Some(serde_json::Value::String(s)) if s == "Failed" => ShotStatus::Failed,
                    Some(serde_json::Value::Object(_)) => ShotStatus::Failed,
                    _ => continue,
                }
            } else {
                continue;
            };
            if let Some(shot) = self.local.shot_mut(&shot_id) {
                if shot.status != new_status {
                    shot.status = new_status;
                    changed = true;
                }
                if (new_status == ShotStatus::Done || new_status == ShotStatus::Failed)
                    && shot.output.is_none()
                {
                    if let Some(h) = history.and_then(|m| m.get(&pid)) {
                        if let Some(f) =
                            first_output_filename(&h.get("outputs").cloned().unwrap_or_default())
                        {
                            shot.output = Some(f);
                        }
                    }
                }
            }
        }
        if changed {
            self.local.save();
        }
    }

    /// Number of completed/failed jobs in history that aren't currently active
    /// in the queue. Used by both the topbar subtitle and the queue filter chip
    /// so the two counts always agree.
    pub fn completed_count(&self) -> usize {
        fn terminal(status: Option<&serde_json::Value>) -> bool {
            match status {
                Some(serde_json::Value::String(s)) => s == "Completed" || s == "Failed",
                Some(serde_json::Value::Object(_)) => true,
                _ => false,
            }
        }
        let mut active = std::collections::HashSet::new();
        for key in ["queue_running", "queue_pending"] {
            if let Some(a) = self.queue.get(key).and_then(|v| v.as_array()) {
                for it in a {
                    if let Some(pid) = it.get("prompt_id").and_then(|x| x.as_str()) {
                        active.insert(pid.to_string());
                    }
                }
            }
        }
        let mut counted: std::collections::HashSet<String> = self
            .history_recent
            .as_object()
            .map(|m| {
                m.iter()
                    .filter(|(pid, e)| !active.contains(pid.as_str()) && terminal(e.get("status")))
                    .map(|(pid, _)| pid.clone())
                    .collect()
            })
            .unwrap_or_default();
        // Also count terminal jobs recorded locally from WebSocket events (so
        // the count stays correct even when GET /history is unavailable),
        // deduplicated against history and excluding active jobs. (Dismissed
        // jobs are already removed from this map by dismiss_job.)
        for pid in self.local.completed_jobs.keys() {
            if !active.contains(pid) {
                counted.insert(pid.clone());
            }
        }
        counted.len()
    }

    /// Poll server + local telemetry ~every 1.5s.
    fn maybe_poll(&mut self, ctx: &egui::Context) {
        self.ingest_background(ctx);
        // Keep shot statuses in sync with the live /queue + /history snapshots
        // (complements the faster WebSocket lifecycle events).
        self.sync_shot_statuses();
        // Flush persisted task logs on the poll cadence (debounced write — the
        // store marks itself dirty on every append/delete).
        if self.log_store.take_dirty() {
            self.log_store.save();
        }
        let every = std::time::Duration::from_millis(1500);
        if !self.initialized || self.last_poll.elapsed() >= every {
            self.initialized = true;
            self.last_poll = std::time::Instant::now();
            let (tx, rx) = std::sync::mpsc::channel::<PollResult>();
            self.telemetry_rx = Some(rx);
            self.telemetry_tx = Some(tx.clone());
            let client = self.client.clone();
            std::thread::spawn(move || {
                let gpus = crate::gpu::collect_gpus();
                let host = crate::gpu::collect_host();
                let queue = client.queue().unwrap_or_else(|_| serde_json::json!({"queue_running": [], "queue_pending": []}));
                let history = client.history_recent().unwrap_or_else(|_| serde_json::json!({}));
                let assets = client.list_assets().unwrap_or_else(|_| serde_json::json!({"assets": []}));
                let inputs = client.list_input_images().unwrap_or_else(|_| serde_json::json!({"images": []}));
                let images = inputs.get("images").and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>())
                    .unwrap_or_default();
                let ok = client.ping();
                let _ = tx.send(PollResult { ok, gpus, host, queue, history_recent: history, assets, input_images: images });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        } else {
            // While waiting for the poll to return, keep the UI ticking.
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        if self.screen == Screen::Gpu {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        use egui::{CornerRadius, Margin};
        let mut style = (*ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.override_text_color = Some(color::text());
        style.visuals.faint_bg_color = color::bg();
        style.visuals.panel_fill = color::bg();
        style.visuals.extreme_bg_color = color::thumb();
        style.visuals.code_bg_color = color::thumb();
        style.visuals.selection.bg_fill = color::indigo_dim();
        style.visuals.selection.stroke.color = color::indigo();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.window_margin = Margin::same(10);
        style.spacing.menu_margin = Margin::same(4);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size = egui::vec2(20.0, 22.0);
        // Default desired width for TextEdits without an explicit .desired_width().
        // Rendered width is min(this, available_width), so this acts as a max cap:
        // on wide layouts inputs stay ≤ 870px instead of stretching to fill the row.
        style.spacing.text_edit_width = 870.0;
        // Scroll bars: egui's default is a *floating* bar whose handle goes
        // fully transparent when idle (dormant_handle_opacity = 0), so a page
        // that overflows gives no visual hint that it is scrollable. Make the
        // handle visible at rest while keeping the bar floating (it overlays
        // the content instead of shrinking the content width — important for
        // grid layouts like the Assets screen).
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 12.0,
            floating_allocated_width: 10.0,
            foreground_color: true,
            // Keep the handle fully opaque at rest: the default `floating()`
            // style sets this to 0.0, which makes the scroll bar invisible
            // until hovered — so users can't tell an over-long page scrolls.
            dormant_handle_opacity: 1.0,
            active_handle_opacity: 1.0,
            interact_handle_opacity: 1.0,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.25,
            interact_background_opacity: 0.5,
            ..egui::style::ScrollStyle::solid()
        };
        style.visuals.widgets.inactive.bg_fill = color::card();
        // TextEdit draws its border from `bg_stroke` (not `fg_stroke`); without
        // this the frame stays at egui's faint default and input fields look
        // borderless. Themed to match: border at rest, indigo on hover/focus.
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, color::border());
        // Foreground strokes (checkbox checkmark, slider value line, combo arrow,
        // …) are drawn on top of `bg_fill` (= card, #282D34). `border` (#343A43)
        // is nearly the same dark shade, which makes a checked checkbox's tick
        // invisible at rest — the user clicks, the state flips, but no tick
        // shows until hover/press (indigo). Use the light text color so the
        // tick is legible against the dark card.
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5, color::text());
        style.visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.hovered.bg_fill = color::card();
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.2, color::indigo());
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.2, color::indigo());
        style.visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.active.bg_fill = color::indigo_dim();
        style.visuals.widgets.active.bg_stroke = Stroke::new(1.6, color::indigo());
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.6, color::indigo());
        style.visuals.widgets.active.corner_radius = CornerRadius::same(8);
        style.visuals.widgets.noninteractive.bg_fill = color::panel();
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, color::border());
        style.visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);
        ctx.set_style(style);
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let compact = self.ui.compact_mode;
        let sidebar_w = if compact { 76.0 } else { metrics::SIDEBAR };
        egui::SidePanel::left("side")
            .exact_width(sidebar_w)
            .frame(egui::Frame::NONE.fill(color::sidebar()))
            .show(ctx, |ui| {
                if compact {
                    self.draw_sidebar_compact(ui);
                } else {
                    self.draw_sidebar_expanded(ui);
                }
            });
    }

    /// Collapse button (expanded sidebar only) — a "panel-left" glyph pinned to the
    /// top-right corner of the sidebar. No text; colors follow the sidebar control
    /// pattern (muted `text3` by default, `indigo` on hover) shared with the compact
    /// expand chevron. Clicking collapses the sidebar to compact mode.
    fn draw_sidebar_collapse_button(&mut self, ui: &mut egui::Ui) -> bool {
        let lang = self.lang();
        let panel = ui.max_rect();
        let (btn, margin) = (28.0_f32, 10.0_f32);
        let rect = egui::Rect::from_min_size(
            egui::pos2(panel.right() - btn - margin, panel.top() + margin),
            egui::vec2(btn, btn),
        );
        let resp = ui.interact(rect, ui.make_persistent_id("sidebar_collapse"), egui::Sense::click());
        let col = if resp.hovered() { color::indigo() } else { color::text3() };
        let painter = ui.painter();

        // 16×16 "panel-left" glyph centered in the button: a rounded-square frame
        // with a filled vertical panel docked to the left (matches the design icon).
        let (cx, cy) = (rect.center().x, rect.center().y);
        let (s, inset, bar_w, radius) = (16.0_f32, 2.5_f32, 5.0_f32, 3.5_f32);
        let frame = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(s, s));
        painter.rect_stroke(frame, radius, Stroke::new(1.5, col), StrokeKind::Middle);
        let bar = egui::Rect::from_min_max(
            egui::pos2(frame.left() + inset, frame.top() + inset),
            egui::pos2(frame.left() + inset + bar_w, frame.bottom() - inset),
        );
        painter.rect_filled(bar, 1.5, col);

        resp.on_hover_text(crate::i18n::tr(lang, "Collapse sidebar")).clicked()
    }

    fn draw_sidebar_expanded(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang();
        // Collapse affordance — panel glyph pinned to the top-right corner.
        if self.draw_sidebar_collapse_button(ui) {
            self.ui.compact_mode = true;
        }
        // 18px gap between the top edge and the brand — aligns it with the
        // topbar title / action button.
        ui.add_space(18.0);
        // Brand
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 44.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 10.0f32, color::panel());
                    ui.painter().rect_stroke(rect, 10.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "H3",
                        FontId::new(17.0, FontFamily::Monospace),
                        color::indigo(),
                    );
                    ui.add_space(9.0);
                    ui.vertical(|ui| {
                        ui.colored_label(color::text(), egui::RichText::new(crate::i18n::tr(lang, "STUDIO")).size(13.0).strong());
                        ui.colored_label(color::text2(), egui::RichText::new(crate::i18n::tr(lang, "AI filmmaking workstation")).size(9.5));
                    });
                });
            });
        });
        ui.add_space(10.0);

        // Language toggle — global Chinese/English switch
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            for (lang_opt, label) in [(crate::i18n::Lang::Zh, "中文"), (crate::i18n::Lang::En, "EN")] {
                let active = lang == lang_opt;
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(70.0, 26.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 7.0f32, if active { color::indigo_dim() } else { Color32::TRANSPARENT });
                ui.painter().rect_stroke(rect, 7.0f32, Stroke::new(1.0, if active { color::indigo() } else { color::border() }), StrokeKind::Middle);
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::new(10.5, FontFamily::Proportional),
                    if active { color::indigo() } else { color::text2() },
                );
                if resp.clicked() && !active {
                    self.set_language(lang_opt);
                }
                ui.add_space(4.0);
            }
        });
        ui.add_space(8.0);

        // Nav
        let active = self.screen.nav_tab();
        let nav_items = [
            (NavTab::Home, Screen::Home),
            (NavTab::Projects, Screen::Projects),
            (NavTab::Storyboard, Screen::Storyboard),
            (NavTab::Characters, Screen::Characters),
            (NavTab::Assets, Screen::Assets),
            (NavTab::Studio, Screen::Studio),
            (NavTab::Queue, Screen::Queue),
            (NavTab::Review, Screen::Review),
            (NavTab::Export, Screen::Export),
            (NavTab::Gpu, Screen::Gpu),
        ];
        let mut nav_click = None;
        for (tab, screen) in nav_items {
            let is_active = active == Some(tab);
            let height = 40.0;
            let (rect, response) = ui.allocate_exact_size(egui::vec2(196.0, height), egui::Sense::click());
            if is_active {
                ui.painter().rect_filled(rect, 8.0f32, color::indigo_selected());
            }
            let icon_color = if is_active { color::indigo() } else { color::indigo().linear_multiply(0.45) };
            icons::draw_icon(ui.painter(), tab, rect.left() + 26.0, rect.center().y, icon_color);
            let label_col = if is_active { color::indigo() } else { color::text2() };
            let tab_label = crate::i18n::tr(lang, tab.label()).to_string();
            let galley = ui.painter().layout_no_wrap(
                tab_label.clone(),
                FontId::new(13.0, FontFamily::Proportional),
                Color32::PLACEHOLDER,
            );
            ui.painter().galley(
                egui::pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0),
                galley,
                label_col,
            );
            let response = response.on_hover_text(tab_label);
            if response.clicked() {
                nav_click = Some(screen);
            }
            ui.add_space(6.0);
        }
        if let Some(screen) = nav_click {
            self.nav_to(screen);
        }

        // Filler
        let remaining = ui.available_height() - 64.0;
        if remaining > 0.0 {
            ui.add_space(remaining);
        }

        // Bottom pill
        let (rect, _) = ui.allocate_exact_size(egui::vec2(184.0, 46.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 8.0f32, color::panel());
        ui.painter().rect_stroke(rect, 8.0f32, Stroke::new(1.0, color::border()), StrokeKind::Middle);
        ui.painter().circle_filled(egui::pos2(rect.left() + 15.0, rect.center().y), 5.0, color::teal());
        ui.painter().text(
            egui::pos2(rect.left() + 29.0, rect.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::tr(lang, "Local inference · 3× GPU"),
            FontId::new(11.0, FontFamily::Proportional),
            color::text2(),
        );
    }

    /// Compact icon rail — sidebar collapsed to 76px: brand tile (click to expand),
    /// a chevron expand button, icon-only nav, and a status dot.
    fn draw_sidebar_compact(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang();

        // Brand tile — clickable to expand
        let (brect, bresp) = ui.allocate_exact_size(egui::vec2(76.0, 60.0), egui::Sense::click());
        let tile = egui::Rect::from_min_size(egui::pos2(brect.center().x - 20.0, brect.center().y - 22.0), egui::vec2(40.0, 44.0));
        ui.painter().rect_filled(tile, 10.0, color::panel());
        ui.painter().rect_stroke(tile, 10.0, Stroke::new(1.0, color::border()), StrokeKind::Middle);
        ui.painter().text(tile.center(), Align2::CENTER_CENTER, "H3", FontId::new(17.0, FontFamily::Monospace), color::indigo());

        // Expand chevron
        let (erect, eresp) = ui.allocate_exact_size(egui::vec2(76.0, 26.0), egui::Sense::click());
        let ecol = if eresp.hovered() { color::indigo() } else { color::text3() };
        ui.painter().text(erect.center(), Align2::CENTER_CENTER, "»", FontId::new(16.0, FontFamily::Proportional), ecol);

        let tip = crate::i18n::tr(lang, "Expand sidebar");
        let bresp = bresp.on_hover_text(tip);
        let eresp = eresp.on_hover_text(tip);
        if bresp.clicked() || eresp.clicked() {
            self.ui.compact_mode = false;
        }
        ui.add_space(8.0);

        // Nav — icon only
        let active = self.screen.nav_tab();
        let nav_items = [
            (NavTab::Home, Screen::Home),
            (NavTab::Projects, Screen::Projects),
            (NavTab::Storyboard, Screen::Storyboard),
            (NavTab::Characters, Screen::Characters),
            (NavTab::Assets, Screen::Assets),
            (NavTab::Studio, Screen::Studio),
            (NavTab::Queue, Screen::Queue),
            (NavTab::Review, Screen::Review),
            (NavTab::Export, Screen::Export),
            (NavTab::Gpu, Screen::Gpu),
        ];
        let mut nav_click = None;
        for (tab, screen) in nav_items {
            let is_active = active == Some(tab);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(76.0, 44.0), egui::Sense::click());
            if is_active {
                ui.painter().rect_filled(rect, 8.0, color::indigo_selected());
            }
            let icon_color = if is_active { color::indigo() } else { color::indigo().linear_multiply(0.45) };
            icons::draw_icon(ui.painter(), tab, rect.center().x, rect.center().y, icon_color);
            let resp = resp.on_hover_text(crate::i18n::tr(lang, tab.label()).to_string());
            if resp.clicked() {
                nav_click = Some(screen);
            }
            ui.add_space(4.0);
        }
        if let Some(screen) = nav_click {
            self.nav_to(screen);
        }

        // Filler
        let remaining = ui.available_height() - 56.0;
        if remaining > 0.0 {
            ui.add_space(remaining);
        }

        // Bottom status dot
        let (rect, _) = ui.allocate_exact_size(egui::vec2(76.0, 40.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color::teal());
    }

    fn draw_topbar(&mut self, ctx: &egui::Context) {
        use crate::i18n::{tr, tf};
        let lang = self.lang();
        // Projects topbar text is driven by the selected project (real data)
        // instead of the hardcoded design-mock name / counts.
        let (title_text, subtitle_text): (String, String) = if self.screen == Screen::Projects {
            let proj = self.local.project().cloned();
            let name = proj.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| tr(lang, "Project").to_string());
            let (n_scenes, n_shots, n_done) = proj.as_ref().map(|p| {
                let shots: Vec<_> = p.scenes.iter().flat_map(|s| &s.shots).collect();
                let done = shots.iter().filter(|s| s.status == crate::state::ShotStatus::Done).count();
                (p.scenes.len(), shots.len(), done)
            }).unwrap_or((0, 0, 0));
            (name, tf(lang, "Project · {} scenes · {} shots · {} generated", &[&n_scenes, &n_shots, &n_done]))
        } else if self.screen == Screen::Queue {
            let running = self.queue.get("queue_running").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            let pending = self.queue.get("queue_pending").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            let completed = self.completed_count();
            let sub = if self.connect_ok {
                tf(lang, "live · {} running · {} queued · {} completed", &[&running, &pending, &completed])
            } else {
                tr(lang, "Server offline — start comfy-server on :8188").to_string()
            };
            (tr(lang, self.screen.title()).to_string(), sub)
        } else if self.screen == Screen::Storyboard {
            let sub = self.local.selected_shot().map(|(p, sc, s)| {
                tf(lang, "{} · {} · Shot {:02} · {} ({}s)", &[&p.name, &sc.name, &s.number, &s.title, &s.duration])
            }).unwrap_or_else(|| tr(lang, self.screen.subtitle()).to_string());
            (tr(lang, self.screen.title()).to_string(), sub)
        } else {
            (tr(lang, self.screen.title()).to_string(), tr(lang, self.screen.subtitle()).to_string())
        };
        egui::TopBottomPanel::top("topbar")
            .exact_height(metrics::TOPBAR)
            .frame(egui::Frame::NONE.fill(color::topbar()))
            .show(ctx, |ui| {
                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(4.0, metrics::TOPBAR)), 0.0f32, color::border());
                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(24.0, 15.0), egui::vec2(26.0, 4.0)), 2.0f32, color::indigo());
                // 18px gap between the top edge and the title / action button.
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(56.0);
                    ui.vertical(|ui| {
                        ui.colored_label(color::text(), egui::RichText::new(&title_text).size(typography::H1).strong());
                        ui.colored_label(color::text2(), &subtitle_text);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // 40px gap between the action button and the topbar's right edge.
                        ui.add_space(40.0);
                        self.topbar_action(ui);
                    });
                });
            });
    }

    fn topbar_action(&mut self, ui: &mut egui::Ui) {
        use crate::i18n::tr;
        let lang = self.lang();
        match self.screen {
            Screen::Home => {
                if widgets::primary_button(ui, tr(lang, "New Project"), 150.0, 36.0) {
                    self.set_toast(tr(lang, "New project — pick a template to get started"));
                }
            }
            Screen::Storyboard => {
                if widgets::outline_button(ui, tr(lang, "Add Shot"), 170.0, 36.0) {
                    self.set_toast(tr(lang, "Shot editor — coming soon"));
                }
            }
            Screen::Characters => {
                if widgets::outline_button(ui, tr(lang, "New Character"), 200.0, 36.0) {
                    self.show_new_character = true;
                    self.new_character_name.clear();
                    self.new_character_role.clear();
                    // Default target project = current selection (fallback: first project).
                    self.new_character_project = self
                        .local
                        .selected_project_id
                        .clone()
                        .or_else(|| self.local.projects.first().map(|p| p.id.clone()));
                    self.confirm_delete_character = None;
                }
            }
            Screen::Assets => {
                if widgets::outline_button_indigo(ui, tr(lang, "Import Assets"), 170.0, 36.0) {
                    self.set_toast(tr(lang, "Use the import zone — or press the Import button"));
                }
            }
            Screen::Queue => {
                if widgets::outline_button(ui, tr(lang, "Pause All"), 170.0, 36.0) {
                    self.stop_all_jobs();
                }
            }
            Screen::ShotRun => {}
            Screen::Review => {
                if widgets::primary_button(ui, tr(lang, "Approve Shot"), 170.0, 36.0) {
                    self.toast_success(tr(lang, "Shot approved (demo)"));
                }
            }
            Screen::Export => {
                if widgets::primary_button(ui, tr(lang, "Start Export"), 170.0, 36.0) {
                    self.set_toast(tr(lang, "Export — coming soon"));
                }
            }
            Screen::Gpu => {
                if widgets::outline_button_indigo(ui, tr(lang, "Auto-refresh 1s"), 180.0, 36.0) {
                    self.set_toast(tr(lang, "Auto-refresh is on"));
                }
            }
            Screen::RemoveBg | Screen::TextToImage | Screen::Cinematic | Screen::MultiView | Screen::Combined => {
                if widgets::outline_button(ui, tr(lang, "Characters"), 170.0, 36.0) {
                    self.nav_to(Screen::Characters);
                }
            }
            Screen::Projects => {}
            Screen::Studio => {
                use crate::screens::studio::StudioMode;
                let next = match self.studio_mode {
                    StudioMode::T2VA => StudioMode::Fl2VA,
                    StudioMode::Fl2VA => StudioMode::Ref2VA,
                    StudioMode::Ref2VA => StudioMode::T2VA,
                };
                let label = match next {
                    StudioMode::T2VA => "switch to T2V",
                    StudioMode::Fl2VA => "switch to FL2VA",
                    StudioMode::Ref2VA => "switch to Ref2VA",
                };
                if widgets::outline_button(ui, tr(lang, label), 200.0, 36.0) {
                    self.studio_mode = next;
                }
            }
        }
    }

    fn draw_statusbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("statusbar")
            .exact_height(metrics::BOTTOMBAR)
            .frame(egui::Frame::NONE.fill(color::bg()))
            .show(ctx, |ui| {
                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(metrics::TOPBAR * 0.0 + ui.available_width() + metrics::SIDEBAR - metrics::SIDEBAR, 1.0)), 0.0f32, color::border());
                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    let dot_col = if self.connect_ok { color::teal() } else { color::red() };
                    ui.painter().circle_filled(ui.cursor().min + egui::vec2(5.0, ui.cursor().height() / 2.0), 4.5, dot_col);
                    ui.add_space(18.0);
                    let label_col = if self.connect_ok { color::text() } else { color::red() };
                    let label = if self.connect_ok {
                        crate::i18n::tf(self.lang(), "Server · {}", &[&self.server_url])
                    } else {
                        crate::i18n::tr(self.lang(), "Server offline — start comfy-server on :8188").to_string()
                    };
                    ui.colored_label(label_col, egui::RichText::new(label).monospace().size(typography::SMALL));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(color::text3(), egui::RichText::new(crate::i18n::tf(self.lang(), "{} GPUs detected", &[&self.gpus.len()])).size(typography::SMALL));
                    });
                });
            });
    }
}

impl eframe::App for H3App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame += 1;
        if self.frame <= 4 || self.frame % 60 == 0 {
            eprintln!("[h3] frame {} screen={:?}", self.frame, self.screen);
        }

        // App-level screenshot capture. Unlike eframe's auto __screenshot
        // (which reads the framebuffer *after* swap_buffers and returns blank
        // on this platform), ViewportCommand::Screenshot is serviced *before*
        // swap_buffers, so the returned ColorImage contains the painted UI.
        if let Some(path) = self.screenshot_path.clone() {
            let target_frame: u64 = std::env::var("H3_SCREENSHOT_FRAMES")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(12);
            if !self.screenshot_taken && self.frame >= target_frame {
                self.screenshot_taken = true;
                eprintln!("[h3] requesting screenshot -> {}", path);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let mut shot: Option<std::sync::Arc<egui::ColorImage>> = None;
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Screenshot { image, .. } = ev {
                        shot = Some(image.clone());
                    }
                }
            });
            if let Some(img) = shot {
                let rgba = img.as_raw();
                match image::save_buffer(
                    &path,
                    rgba,
                    img.width() as u32,
                    img.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    Ok(_) => eprintln!(
                        "[h3] screenshot saved {} ({}x{})",
                        path, img.width(), img.height()
                    ),
                    Err(e) => eprintln!("[h3] screenshot save FAILED: {}", e),
                }
                std::process::exit(0);
            }
            // Keep ticking so we reach the target frame and receive the reply.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        self.apply_theme(ctx);
        self.maybe_poll(ctx);

        if let Some((_, _, t)) = &self.toast {
            if t.elapsed() > std::time::Duration::from_secs(4) {
                self.toast = None;
            }
        }

        self.draw_sidebar(ctx);
        self.draw_topbar(ctx);
        self.draw_statusbar(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(color::bg()))
            .show(ctx, |ui| {
                crate::screens::draw(self, ui);
            });

        // Toast banner — categorized by kind: a colored category pill (accent
        // fill + white bold label, mirroring the design system status chips)
        // followed by the message, with a dimmed border of the same accent.
        // Colors follow the design system state palette.
        if let Some((kind, ref msg, _)) = self.toast {
            let lang = self.lang();
            let accent = kind.accent();
            let title = crate::i18n::tr(lang, kind.title_key());
            let border = accent.linear_multiply(0.5);
            egui::Window::new("__toast__")
                .fixed_pos(egui::pos2(ctx.screen_rect().center().x - 230.0, ctx.screen_rect().bottom() - 86.0))
                .fixed_size(egui::vec2(460.0, 52.0))
                .collapsible(false)
                .title_bar(false)
                .frame(egui::Frame::NONE
                    .fill(color::card())
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(egui::CornerRadius::same(10)))
                .show(ctx, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        // Drive spacing from explicit add_space values (no auto item_spacing)
                        // so the pill/dot/message offsets stay exactly as specified.
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(16.0);
                        // Colored category pill — matches design system status chips
                        // (accent fill, fully rounded, white bold label).
                        egui::Frame::NONE
                            // .fill(accent)
                            // .corner_radius(egui::CornerRadius::same(10))
                            // .inner_margin(egui::Margin::symmetric(10, 3))
                            .show(ui, |ui| {
                                ui.colored_label(accent,
                                    egui::RichText::new(title).size(typography::CAPTION).strong());
                            });
                        // ui.add_space(8.0);
                        ui.colored_label(color::text3(), egui::RichText::new("·").size(typography::CAPTION));
                        // ui.add_space(8.0);
                        ui.colored_label(color::text(), egui::RichText::new(msg).size(typography::CAPTION));
                        ui.add_space(16.0);
                    });
                });
        }

        // Modal reference-material viewer (image / audio / video) — drawn as a
        // topmost overlay after everything else, like the toast.
        crate::viewer::draw(self, ctx);

        // New-character dialog (Characters screen top-right button).
        self.draw_new_character_modal(ctx);

        // FL2VA frame picker — choose the first / last frame from the asset
        // library (opened from the Studio screen's input wells).
        crate::screens::studio::draw_asset_picker(self, ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Flush any pending log writes so nothing is lost on clean shutdown.
        self.log_store.save();
        self.local.save();
    }
}

impl H3App {
    /// Centered modal: enter a name (+ optional role) and create a character
    /// under the selected project. Characters are project-scoped (1 : n).
    fn draw_new_character_modal(&mut self, ctx: &egui::Context) {
        use crate::i18n::{tf, tr};
        if !self.show_new_character {
            return;
        }
        let lang = self.lang();

        // Close on Escape.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_new_character = false;
            return;
        }

        let screen = ctx.screen_rect();
        let win_w = 420.0;
        let win_h = 286.0;
        let win_pos = egui::pos2(
            ((screen.width() - win_w) / 2.0).max(0.0),
            ((screen.height() - win_h) / 2.0).max(0.0),
        );

        let mut close = false;
        let mut submit = false;
        let projects: Vec<(String, String)> = self
            .local
            .projects
            .iter()
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect();
        egui::Window::new("__new_character__")
            .id(egui::Id::new("new-character-modal"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(win_pos)
            .fixed_size(egui::vec2(win_w, win_h))
            .frame(
                egui::Frame::NONE
                    .fill(color::card())
                    .stroke(Stroke::new(1.0, color::border()))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.colored_label(
                        color::text(),
                        egui::RichText::new(tr(lang, "New Character")).size(15.0).strong(),
                    );
                    ui.add_space(12.0);

                    // Project picker — characters are project-scoped (1 : n).
                    ui.colored_label(color::text2(), tr(lang, "Project"));
                    let cur_name = projects
                        .iter()
                        .find(|(id, _)| self.new_character_project.as_deref() == Some(id.as_str()))
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| tr(lang, "Select a project").to_string());
                    egui::ComboBox::from_id_source("new-char-project")
                        .selected_text(cur_name)
                        .width(win_w - 36.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in &projects {
                                if ui
                                    .selectable_label(
                                        self.new_character_project.as_deref() == Some(id.as_str()),
                                        name,
                                    )
                                    .clicked()
                                {
                                    self.new_character_project = Some(id.clone());
                                }
                            }
                        });
                    ui.add_space(10.0);
                    ui.colored_label(color::text2(), tr(lang, "Name"));
                    let name_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.new_character_name)
                            .desired_width(win_w - 36.0)
                            .hint_text(tr(lang, "e.g. Xiao Mei")),
                    );
                    if name_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if self.new_character_name.is_empty() && ctx.memory(|m| m.focused().is_none()) {
                        name_resp.request_focus();
                    }

                    ui.add_space(10.0);
                    ui.colored_label(color::text2(), tr(lang, "Role"));
                    let role_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.new_character_role)
                            .desired_width(win_w - 36.0)
                            .hint_text(tr(lang, "e.g. Swordswoman")),
                    );
                    if role_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }

                    ui.add_space(18.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::primary_button(ui, tr(lang, "Create"), 100.0, 30.0) {
                            submit = true;
                        }
                        ui.add_space(10.0);
                        if widgets::outline_button(ui, tr(lang, "Cancel"), 90.0, 30.0) {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.show_new_character = false;
        }
        if submit {
            let name = self.new_character_name.trim().to_string();
            if name.is_empty() {
                self.toast_warning(tr(lang, "Enter a character name").to_string());
            } else if let Some(pid) = self.new_character_project.clone() {
                let role = self.new_character_role.clone();
                match self.local.add_character(&pid, &name, &role) {
                    Some(_) => {
                        self.toast_success(tf(lang, "Created character · {}", &[&name]));
                        self.show_new_character = false;
                    }
                    None => {
                        self.toast_warning(tr(lang, "Select a project").to_string());
                    }
                }
            } else {
                self.toast_warning(tr(lang, "Select a project").to_string());
            }
        }
    }
}
