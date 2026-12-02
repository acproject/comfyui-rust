use crate::agent::{AgentAction, AgentConfig, ChatMessage, ChatRequest};
use crate::agent_store::AgentMessageRecord;
use crate::assets::AssetFilters;
use crate::config::ComfyConfig;
use crate::error::ApiError;
use crate::llm::LlmConfig;
use crate::state::AppState;
use crate::ws::WsMessage;
use axum::body::Body;
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct PromptRequest {
    pub prompt: HashMap<String, Value>,
    #[serde(default)]
    pub extra_data: HashMap<String, Value>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub prompt_id: Option<String>,
    #[serde(default)]
    pub front: Option<bool>,
}

pub async fn post_prompt(
    State(state): State<AppState>,
    Json(body): Json<PromptRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let prompt = body.prompt;
    let extra_data = body.extra_data;
    let client_id = body.client_id;
    let front = body.front.unwrap_or(false);

    let validation = state.executor.validate_prompt(&prompt);
    if !validation.valid {
        return Err(ApiError::Validation(validation));
    }

    let (prompt_id, number) = state.queue.put(prompt, extra_data, client_id, front).await;

    let queue_info = state.queue.get_queue_info().await;
    state.broadcaster.send(WsMessage::status(queue_info, ""));

    Ok(Json(json!({
        "prompt_id": prompt_id,
        "number": number,
        "node_errors": validation.node_errors,
    })))
}

pub async fn get_prompt(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let queue_info = state.queue.get_queue_info().await;
    Ok(Json(queue_info))
}

#[derive(Deserialize)]
pub struct QueueRequest {
    #[serde(default)]
    pub clear: Option<bool>,
    #[serde(default)]
    pub delete: Option<Vec<String>>,
}

pub async fn post_queue(
    State(state): State<AppState>,
    Json(body): Json<QueueRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if body.clear.unwrap_or(false) {
        state.queue.clear_queue().await;
    }

    if let Some(delete_ids) = body.delete {
        for id in delete_ids {
            state.queue.delete_queue_item(&id).await;
        }
    }

    let queue_info = state.queue.get_queue_info().await;
    state.broadcaster.send(WsMessage::status(queue_info, ""));

    Ok(axum::http::StatusCode::OK)
}

pub async fn get_queue(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let queue_info = state.queue.get_queue_info().await;
    Ok(Json(queue_info))
}

pub async fn post_interrupt(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    state.queue.interrupt().await;
    Ok(axum::http::StatusCode::OK)
}

#[derive(Deserialize)]
pub struct FreeRequest {
    #[serde(default)]
    pub unload_models: Option<bool>,
    #[serde(default)]
    pub free_memory: Option<bool>,
}

pub async fn post_free(
    State(_state): State<AppState>,
    Json(_body): Json<FreeRequest>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(axum::http::StatusCode::OK)
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    pub max_items: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Deserialize)]
pub struct HistoryDeleteRequest {
    #[serde(default)]
    pub clear: Option<bool>,
    #[serde(default)]
    pub delete: Option<Vec<String>>,
}

pub async fn get_history(
    State(state): State<AppState>,
    Query(query): Query<HistoryQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let history = state
        .queue
        .get_history(None, query.max_items, query.offset)
        .await;
    Ok(Json(json!(history)))
}

pub async fn get_history_by_id(
    State(state): State<AppState>,
    Path(prompt_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let history = state.queue.get_history(Some(&prompt_id), None, None).await;
    if history.is_empty() {
        return Err(ApiError::NotFound(format!(
            "History not found for prompt_id: {}",
            prompt_id
        )));
    }
    Ok(Json(json!(history)))
}

pub async fn post_history(
    State(state): State<AppState>,
    Json(body): Json<HistoryDeleteRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if body.clear.unwrap_or(false) {
        state.queue.clear_history().await;
    }

    if let Some(delete_ids) = body.delete {
        for id in delete_ids {
            state.queue.delete_history_item(&id).await;
        }
    }

    Ok(axum::http::StatusCode::OK)
}

pub async fn get_object_info(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let registry = state.registry.lock().await;
    let info = registry.get_all_class_defs();

    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
    let models_dir = &state.models_dir;

    let mut model_cache: HashMap<String, Vec<String>> = HashMap::new();
    for model_type in ComfyConfig::model_types() {
        let sub_dir = config.get_model_type_dir(model_type);
        let dir_path = models_dir.join(&sub_dir);
        let mut files: Vec<String> = Vec::new();
        if dir_path.exists() {
            collect_model_filenames(&dir_path, &dir_path, &mut files);
        }
        model_cache.insert(model_type.to_string(), files);
    }

    let input_to_model_type: HashMap<&str, &str> = {
        let mut m = HashMap::new();
        m.insert("ckpt_name", "checkpoints");
        m.insert("unet_name", "diffusion_models");
        m.insert("model_name", "checkpoints");
        m.insert("vae_name", "vae");
        m.insert("audio_vae_name", "vae");
        m.insert("lora_name", "loras");
        m.insert("clip_name", "text_encoders");
        m.insert("clip_name1", "text_encoders");
        m.insert("clip_name2", "text_encoders");
        m.insert("clip_vision_name", "clip_vision");
        m.insert("control_net_name", "controlnet");
        m.insert("upscale_model_name", "upscale_models");
        m.insert("latent_upscale_model_name", "latent_upscale_models");
        m.insert("embedding_name", "embeddings");
        m.insert("style_model_name", "style_models");
        m.insert("gligen_name", "gligen");
        m.insert("hypernetwork_name", "hypernetworks");
        m.insert("photomaker_name", "photomarker");
        m.insert("classifier_name", "classifiers");
        m.insert("audio_encoder_name", "audio_encoders");
        m.insert("patch_name", "model_patches");
        m.insert("image", "input_images");
        m.insert("llm_model_name", "llm");
        m.insert("llm_name", "text_encoders");
        m.insert("embeddings_connectors_name", "text_encoders");
        m.insert("audio", "input_audio");
        m.insert("triposplat_model_name", "triposplat");
        m.insert("rmbg_model_name", "background_removal");
        m
    };

    let sampler_choices: Vec<String> = vec![
        "euler".into(), "euler_ancestral".into(), "heun".into(),
        "heunpp2".into(), "dpm_2".into(), "dpm_2_ancestral".into(),
        "lms".into(), "dpm_fast".into(), "dpm_adaptive".into(),
        "dpmpp_2s_ancestral".into(), "dpmpp_sde".into(),
        "dpmpp_sde_gpu".into(), "dpmpp_2m".into(),
        "dpmpp_2m_sde".into(), "dpmpp_2m_sde_gpu".into(),
        "dpmpp_3m_sde".into(), "dpmpp_3m_sde_gpu".into(),
        "ddpm".into(), "lcm".into(), "ddim".into(),
        "uni_pc".into(), "uni_pc_bh2".into(),
    ];

    let scheduler_choices: Vec<String> = vec![
        "normal".into(), "karras".into(), "exponential".into(),
        "sgm_uniform".into(), "simple".into(), "ddim_uniform".into(),
        "beta".into(),
    ];

    let weight_dtype_choices: Vec<String> = vec![
        "default".into(), "fp8_e4m3fn".into(), "fp8_e5m2".into(),
        "fp16".into(), "bf16".into(),
    ];

    let channel_choices: Vec<String> = vec![
        "red".into(), "green".into(), "blue".into(), "alpha".into(),
    ];

    let mask_operation_choices: Vec<String> = vec![
        "add".into(), "subtract".into(), "multiply".into(),
        "divide".into(), "intersect".into(), "difference".into(),
    ];

    let dual_clip_type_choices: Vec<String> = vec![
        "sdxl".into(), "flux".into(), "sd3".into(), "wan".into(),
    ];

    let video_format_choices: Vec<String> = vec![
        "gif".into(), "mp4".into(), "webm".into(),
    ];

    let audio_format_choices: Vec<String> = vec![
        "wav".into(), "mp3".into(), "flac".into(), "ogg".into(),
    ];

    let mut result = HashMap::new();

    for (class_type, class_def) in info {
        let mut val = serde_json::to_value(class_def).unwrap_or(Value::Null);

        if let Some(obj) = val.as_object_mut() {
            if let Some(input_types) = obj.get_mut("input_types").and_then(|v| v.as_object_mut()) {
                for section in ["required", "optional"] {
                    if let Some(inputs) = input_types.get_mut(section).and_then(|v| v.as_object_mut()) {
                        for (input_name, spec) in inputs.iter_mut() {
                            if let Some(spec_obj) = spec.as_object_mut() {
                                if spec_obj.get("type_name").and_then(|v| v.as_str()) == Some("COMBO") {
                                    let extra = spec_obj
                                        .entry("extra")
                                        .or_insert_with(|| Value::Object(serde_json::Map::new()))
                                        .as_object_mut();

                                    if let Some(extra_obj) = extra {
                                        if !extra_obj.contains_key("choices") {
                                            // 兼容：节点定义用 extra.options 声明 COMBO 选项（如
                                            // H3Director.mode），前端只认 extra.choices，直接透传，
                                            // 避免下拉选项为空、保存后值丢失。
                                            if let Some(opts) = extra_obj.get("options").cloned() {
                                                extra_obj.insert("choices".to_string(), opts);
                                            } else {
                                            let choices: Vec<String> = if input_name == "sampler_name" {
                                                sampler_choices.clone()
                                            } else if input_name == "scheduler" {
                                                scheduler_choices.clone()
                                            } else if input_name == "weight_dtype" {
                                                weight_dtype_choices.clone()
                                            } else if input_name == "channel" {
                                                channel_choices.clone()
                                            } else if input_name == "operation" {
                                                mask_operation_choices.clone()
                                            } else if input_name == "type" {
                                                dual_clip_type_choices.clone()
                                            } else if input_name == "format" {
                                                if class_type == "SaveAudio" {
                                                    audio_format_choices.clone()
                                                } else {
                                                    video_format_choices.clone()
                                                }
                                            } else if input_name == "video" {
                                                let input_dir = &state.input_dir;
                                                let mut videos: Vec<String> = Vec::new();
                                                if input_dir.exists() {
                                                    collect_video_filenames(input_dir, input_dir, &mut videos);
                                                }
                                                videos
                                            } else if let Some(&model_type) = input_to_model_type.get(input_name.as_str()) {
                                                if model_type == "input_images" {
                                                    let input_dir = &state.input_dir;
                                                    let mut images: Vec<String> = Vec::new();
                                                    if input_dir.exists() {
                                                        collect_image_filenames(input_dir, input_dir, &mut images);
                                                    }
                                                    images
                                                } else if model_type == "input_audio" {
                                                    let input_dir = &state.input_dir;
                                                    let mut audios: Vec<String> = Vec::new();
                                                    if input_dir.exists() {
                                                        collect_audio_filenames(input_dir, input_dir, &mut audios);
                                                    }
                                                    audios
                                                } else {
                                                    let files = model_cache.get(model_type).cloned().unwrap_or_default();
                                                    // Filter triposplat models by filename
                                                    if model_type == "triposplat" {
                                                        files.into_iter().filter(|f| f.to_lowercase().contains("triposplat")).collect()
                                                    } else {
                                                        files
                                                    }
                                                }
                                            } else {
                                                vec![]
                                            };

                                            extra_obj.insert(
                                                "choices".to_string(),
                                                Value::Array(choices.into_iter().map(Value::String).collect()),
                                            );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        result.insert(class_type.to_string(), val);
    }

    Ok(Json(json!(result)))
}

pub async fn get_object_info_by_class(
    State(state): State<AppState>,
    Path(node_class): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let registry = state.registry.lock().await;
    match registry.get_class_def(&node_class) {
        Some(class_def) => Ok(Json(serde_json::to_value(class_def).unwrap_or(Value::Null))),
        None => Err(ApiError::NotFound(format!(
            "Node class not found: {}",
            node_class
        ))),
    }
}

pub async fn get_system_stats(
    State(_state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(json!({
        "system": {
            "cpu": "unknown",
            "memory": "unknown",
        },
        "devices": [],
    })))
}

pub async fn get_embeddings(
    State(_state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(json!([])))
}

pub async fn get_models(
    State(_state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(json!([])))
}

#[derive(Deserialize)]
pub struct ModelListQuery {
    pub model_type: Option<String>,
}

/// Recognised weight-file extensions (note: bare `.json` config files are NOT
/// considered models; directory-based/diffusers repos are reported under the
/// synthetic `modular` category by `scan_root_model_dirs`).
const WEIGHT_EXTENSIONS: &[&str] = &[
    ".safetensors",
    ".ckpt",
    ".pt",
    ".pth",
    ".bin",
    ".onnx",
    ".gguf",
    ".sft",
];

fn is_weight_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    WEIGHT_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}

pub async fn list_model_files(
    State(state): State<AppState>,
    Query(query): Query<ModelListQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;

    if let Some(ref mt) = query.model_type {
        let mut result = serde_json::Map::new();
        if mt == "modular" {
            result.insert(
                "modular".to_string(),
                Value::Array(scan_root_model_dirs(&state.models_dir, &config)),
            );
        } else {
            result.insert(
                mt.to_string(),
                Value::Array(scan_typed_model_dir(&state.models_dir, &config, mt)),
            );
        }
        return Ok(Json(Value::Object(result)));
    }

    Ok(Json(Value::Object(collect_all_models(
        &state.models_dir,
        &config,
    ))))
}

/// Full on-demand scan of COMFY_MODELS_DIR: every configured category subdir
/// plus directory-based model repos living directly under the model root
/// (e.g. MiniMax-H3, MiniMax-Music3, Bernini-R, Qwen-Image-2.1).
pub async fn scan_models(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
    let models = collect_all_models(&state.models_dir, &config);

    let mut category_counts = serde_json::Map::new();
    let mut total_files: u64 = 0;
    let mut total_size: u64 = 0;
    for (cat, arr) in &models {
        let items = arr.as_array().cloned().unwrap_or_default();
        let n = items.len() as u64;
        let size: u64 = items
            .iter()
            .filter_map(|v| v.get("size").and_then(|s| s.as_u64()))
            .sum();
        total_files += n;
        total_size += size;
        category_counts.insert(cat.clone(), json!({ "count": n, "size": size }));
    }

    Ok(Json(json!({
        "ok": true,
        "models_dir": state.models_dir.to_string_lossy(),
        "total_files": total_files,
        "total_size": total_size,
        "categories": category_counts,
        "models": Value::Object(models),
    })))
}

/// Scan every known category + the root-level modular repos.
fn collect_all_models(
    models_dir: &std::path::Path,
    config: &ComfyConfig,
) -> serde_json::Map<String, Value> {
    let mut result = serde_json::Map::new();

    for model_type in ComfyConfig::model_types() {
        result.insert(
            model_type.to_string(),
            Value::Array(scan_typed_model_dir(models_dir, config, model_type)),
        );
    }

    result.insert(
        "modular".to_string(),
        Value::Array(scan_root_model_dirs(models_dir, config)),
    );

    result
}

fn scan_typed_model_dir(
    models_dir: &std::path::Path,
    config: &ComfyConfig,
    model_type: &str,
) -> Vec<Value> {
    let sub_dir = config.get_model_type_dir(model_type);
    let dir_path = models_dir.join(&sub_dir);

    let mut files: Vec<Value> = Vec::new();
    if dir_path.exists() {
        scan_model_files(&dir_path, &dir_path, &mut files);
    }
    files
}

fn scan_model_files(
    dir: &std::path::Path,
    base: &std::path::Path,
    results: &mut Vec<serde_json::Value>,
) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                scan_model_files(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if is_weight_file(name) {
                    if let Ok(rel) = path.strip_prefix(base) {
                        let rel_path = rel.to_string_lossy().to_string();
                        let metadata = std::fs::metadata(&path).ok();
                        let size = metadata.as_ref().map(|m| m.len()).unwrap_or(0);
                        let modified = metadata
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs());

                        results.push(json!({
                            "name": name,
                            "path": rel_path,
                            "size": size,
                            "modified": modified,
                        }));
                    }
                }
            }
        }
    }
}

/// Names of subdirectories owned by the configured category layout — anything
/// else directly under the model root is treated as a standalone model repo.
fn known_category_dirs(config: &ComfyConfig) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    for mt in ComfyConfig::model_types() {
        set.insert(mt.to_string());
        set.insert(config.get_model_type_dir(mt));
    }
    set
}

/// Classify a directory-based model repo from its index/config markers.
fn detect_modular_kind(dir: &std::path::Path, dir_name: &str) -> Option<String> {
    let mut marker: Option<String> = None;
    for marker_name in ["modular_model_index.json", "model_index.json", "config.json"] {
        if let Ok(text) = std::fs::read_to_string(dir.join(marker_name)) {
            if let Ok(json) = serde_json::from_str::<Value>(&text) {
                let class = json
                    .get("_class_name")
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        json.get("architectures")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.first())
                            .and_then(|v| v.as_str())
                    })
                    .map(|s| s.to_string());
                if class.is_some() {
                    marker = class;
                    break;
                }
            }
        }
    }

    let haystack = marker.unwrap_or_default().to_lowercase();
    let name_lower = dir_name.to_lowercase();
    let kind = if haystack.contains("minimaxh3") || name_lower.contains("minimax-h3")
        || name_lower.contains("minimax_h3")
    {
        "MiniMax-H3"
    } else if haystack.contains("music3") || name_lower.contains("music3") {
        "MiniMax-Music3"
    } else if haystack.contains("bernini") || name_lower.contains("bernini") {
        "Bernini"
    } else if haystack.contains("triposplat") || name_lower.contains("triposplat") {
        "TripoSplat"
    } else if haystack.contains("qwen") || name_lower.contains("qwen-image") {
        "Qwen-Image"
    } else if name_lower.contains("boogu") {
        "Boogu"
    } else if !haystack.is_empty() {
        "diffusers"
    } else {
        // No JSON marker: only treat as a model repo if it holds weight files.
        return None;
    };
    Some(kind.to_string())
}

/// Total size/newest mtime of weight files inside a model repo directory.
fn dir_weight_stats(dir: &std::path::Path) -> (u64, Option<u64>, u64) {
    fn walk(path: &std::path::Path, size: &mut u64, mtime: &mut u64, count: &mut u64) {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, size, mtime, count);
                } else if p.file_name().and_then(|n| n.to_str()).map_or(false, is_weight_file) {
                    if let Ok(meta) = std::fs::metadata(&p) {
                        *size += meta.len();
                        *count += 1;
                        if let Ok(modified) = meta.modified() {
                            if let Ok(secs) = modified.duration_since(std::time::UNIX_EPOCH) {
                                *mtime = (*mtime).max(secs.as_secs());
                            }
                        }
                    }
                }
            }
        }
    }
    let (mut size, mut mtime, mut count) = (0u64, 0u64, 0u64);
    walk(dir, &mut size, &mut mtime, &mut count);
    (size, if mtime > 0 { Some(mtime) } else { None }, count)
}

/// Find directory-based model repos directly under the model root that are not
/// part of the configured category layout (MiniMax-H3, Bernini-R, etc.).
fn scan_root_model_dirs(
    models_dir: &std::path::Path,
    config: &ComfyConfig,
) -> Vec<Value> {
    let mut results = Vec::new();
    let known = known_category_dirs(config);

    let entries = match std::fs::read_dir(models_dir) {
        Ok(e) => e,
        Err(_) => return results,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };
        if known.contains(&name) {
            continue;
        }

        let kind = match detect_modular_kind(&path, &name) {
            Some(k) => k,
            None => continue,
        };

        // Repos without JSON markers still need at least one weight file;
        // dir_weight_stats also powers the displayed size.
        let (size, modified, file_count) = dir_weight_stats(&path);
        if file_count == 0 {
            continue;
        }

        results.push(json!({
            "name": name,
            "path": name,
            "size": size,
            "modified": modified,
            "kind": kind,
            "is_dir": true,
            "file_count": file_count,
        }));
    }

    results.sort_by(|a, b| {
        a.get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .cmp(b.get("name").and_then(|n| n.as_str()).unwrap_or(""))
    });
    results
}

fn collect_video_filenames(
    dir: &std::path::Path,
    base: &std::path::Path,
    results: &mut Vec<String>,
) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_video_filenames(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                let is_video = lower.ends_with(".gif")
                    || lower.ends_with(".mp4")
                    || lower.ends_with(".webm")
                    || lower.ends_with(".avi")
                    || lower.ends_with(".mov");

                if is_video {
                    if let Ok(rel) = path.strip_prefix(base) {
                        results.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
}

fn collect_audio_filenames(
    dir: &std::path::Path,
    base: &std::path::Path,
    results: &mut Vec<String>,
) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_audio_filenames(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                let is_audio = lower.ends_with(".wav")
                    || lower.ends_with(".mp3")
                    || lower.ends_with(".flac")
                    || lower.ends_with(".ogg")
                    || lower.ends_with(".aac")
                    || lower.ends_with(".m4a")
                    || lower.ends_with(".wma")
                    || lower.ends_with(".opus");

                if is_audio {
                    if let Ok(rel) = path.strip_prefix(base) {
                        results.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
}

fn collect_model_filenames(
    dir: &std::path::Path,
    base: &std::path::Path,
    results: &mut Vec<String>,
) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_model_filenames(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                let is_aux = lower.starts_with("mmproj-");
                let is_model = !is_aux && (
                    lower.ends_with(".safetensors")
                    || lower.ends_with(".ckpt")
                    || lower.ends_with(".pt")
                    || lower.ends_with(".pth")
                    || lower.ends_with(".bin")
                    || lower.ends_with(".onnx")
                    || lower.ends_with(".gguf")
                    || lower.ends_with(".sft")
                );

                if is_model {
                    if let Ok(rel) = path.strip_prefix(base) {
                        results.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
}

fn collect_image_filenames(
    dir: &std::path::Path,
    base: &std::path::Path,
    results: &mut Vec<String>,
) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_image_filenames(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                let is_image = lower.ends_with(".png")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                    || lower.ends_with(".webp")
                    || lower.ends_with(".gif")
                    || lower.ends_with(".bmp");

                if is_image {
                    if let Ok(rel) = path.strip_prefix(base) {
                        results.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct DeleteModelRequest {
    pub model_type: String,
    pub path: String,
}

pub async fn delete_model_file(
    State(state): State<AppState>,
    Json(body): Json<DeleteModelRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
    let sub_dir = config.get_model_type_dir(&body.model_type);
    let file_path = state.models_dir.join(&sub_dir).join(&body.path);

    if !file_path.exists() {
        return Err(ApiError::NotFound(format!(
            "Model file not found: {}",
            body.path
        )));
    }

    let canonical = file_path.canonicalize().map_err(|e| ApiError::Internal(e.to_string()))?;
    let models_canonical = state.models_dir.canonicalize().map_err(|e| ApiError::Internal(e.to_string()))?;

    if !canonical.starts_with(&models_canonical) {
        return Err(ApiError::BadRequest("Invalid model path".to_string()));
    }

    std::fs::remove_file(&canonical).map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(json!({ "success": true, "path": body.path })))
}

pub async fn upload_model_file(
    State(state): State<AppState>,
    mut multipart: axum::extract::Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let mut model_type = String::new();
    let mut filename = String::new();
    let mut file_path: Option<std::path::PathBuf> = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::BadRequest(format!("Multipart error: {}", e))
    })? {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                filename = field.file_name().unwrap_or("model.safetensors").to_string();

                if model_type.is_empty() {
                    return Err(ApiError::BadRequest("model_type must come before file in multipart form".to_string()));
                }

                let dir = {
                    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
                    let sub_dir = config.get_model_type_dir(&model_type);
                    state.models_dir.join(&sub_dir)
                };
                std::fs::create_dir_all(&dir).map_err(|e| ApiError::Internal(e.to_string()))?;

                let dest = dir.join(&filename);
                let mut f = tokio::fs::File::create(&dest).await
                    .map_err(|e| ApiError::Internal(format!("Failed to create file: {}", e)))?;
                use tokio::io::AsyncWriteExt;

                let mut stream = field;
                while let Some(chunk) = stream.chunk().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))? {
                    f.write_all(&chunk).await
                        .map_err(|e| ApiError::Internal(format!("Write error: {}", e)))?;
                }
                f.flush().await
                    .map_err(|e| ApiError::Internal(format!("Flush error: {}", e)))?;

                file_path = Some(dest);
            }
            "model_type" => {
                model_type = String::from_utf8(
                    field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec(),
                ).unwrap_or_default();
            }
            _ => {}
        }
    }

    if file_path.is_none() {
        return Err(ApiError::BadRequest("No file data provided".to_string()));
    }

    if model_type.is_empty() {
        return Err(ApiError::BadRequest("model_type is required".to_string()));
    }

    Ok(Json(json!({
        "name": filename,
        "model_type": model_type,
        "path": filename,
    })))
}

pub async fn get_input_images(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let input_dir = state.input_dir.clone();
    let mut images: Vec<String> = Vec::new();

    if input_dir.exists() {
        scan_image_files(&input_dir, &input_dir, &mut images);
    }

    Ok(Json(json!({ "images": images })))
}

fn scan_image_files(dir: &std::path::Path, base: &std::path::Path, results: &mut Vec<String>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                scan_image_files(&path, base, results);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp") || lower.ends_with(".gif") || lower.ends_with(".bmp") {
                    if let Ok(rel) = path.strip_prefix(base) {
                        results.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
}

pub async fn post_upload_input_image(
    State(state): State<AppState>,
    mut multipart: axum::extract::Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let mut filename = String::new();
    let mut subfolder = String::new();
    let mut data = Vec::new();

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::BadRequest(format!("Multipart error: {}", e))
    })? {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "image" => {
                filename = field.file_name().unwrap_or("upload.png").to_string();
                data = field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec();
            }
            "subfolder" => {
                subfolder = String::from_utf8(
                    field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec(),
                ).unwrap_or_default();
            }
            _ => {}
        }
    }

    if data.is_empty() {
        return Err(ApiError::BadRequest("No image data provided".to_string()));
    }

    let dir = if subfolder.is_empty() {
        state.input_dir.clone()
    } else {
        let dir = state.input_dir.join(&subfolder);
        std::fs::create_dir_all(&dir).map_err(|e| ApiError::Internal(e.to_string()))?;
        dir
    };

    let file_path = dir.join(&filename);
    std::fs::write(&file_path, &data).map_err(|e| ApiError::Internal(e.to_string()))?;

    let name = if subfolder.is_empty() {
        filename.clone()
    } else {
        format!("{}/{}", subfolder, filename)
    };

    Ok(Json(json!({
        "name": name,
        "subfolder": subfolder,
        "type": "input",
    })))
}

pub async fn get_extensions(
    State(_state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(json!([])))
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(params): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let client_id = params.get("clientId").cloned().unwrap_or_default();
    ws.on_upgrade(move |socket| handle_ws(socket, state, client_id))
}

async fn handle_ws(socket: axum::extract::ws::WebSocket, state: AppState, client_id: String) {
    let (mut sender, mut receiver) = socket.split();

    if !client_id.is_empty() {
        state
            .broadcaster
            .register_client(client_id.clone(), client_id.clone())
            .await;
    }

    let queue_info = state.queue.get_queue_info().await;
    let init_msg = WsMessage::status(queue_info, &client_id);
    if let Ok(text) = serde_json::to_string(&init_msg) {
        let _ = sender.send(axum::extract::ws::Message::Text(text.into())).await;
    }

    let mut rx = state.broadcaster.subscribe();
    let client_id_clone = client_id.clone();
    let state_clone = state.clone();

    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if let Ok(text) = serde_json::to_string(&msg) {
                if sender
                    .send(axum::extract::ws::Message::Text(text.into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    });

    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                axum::extract::ws::Message::Text(text) => {
                    if let Ok(data) = serde_json::from_str::<Value>(&text) {
                        let _msg_type = data.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    }
                }
                axum::extract::ws::Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }

    if !client_id_clone.is_empty() {
        state_clone
            .broadcaster
            .unregister_client(&client_id_clone)
            .await;
    }
}

#[derive(Deserialize)]
pub struct ImageQuery {
    pub subfolder: Option<String>,
    pub filename: Option<String>,
    pub type_: Option<String>,
}

pub async fn get_image(
    State(state): State<AppState>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let subfolder = query.subfolder.unwrap_or_default();
    let filename = query.filename.unwrap_or_default();

    if filename.is_empty() {
        return Err(ApiError::BadRequest("filename is required".to_string()));
    }

    let image_id = if subfolder.is_empty() {
        filename.clone()
    } else {
        format!("{}/{}", subfolder, filename)
    };

    match state.images.get_image(&image_id).await {
        Some((data, content_type)) => {
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, &content_type)
                .header(header::CACHE_CONTROL, "public, max-age=31536000")
                .body(Body::from(data))
                .map_err(|e| ApiError::Internal(e.to_string()))
        }
        None => {
            let output_dir = state.images.output_dir();
            let abs_output_dir = if output_dir.is_relative() {
                std::env::current_dir().unwrap_or_default().join(output_dir)
            } else {
                output_dir.to_path_buf()
            };
            let path = if subfolder.is_empty() {
                abs_output_dir.join(&filename)
            } else {
                abs_output_dir.join(&subfolder).join(&filename)
            };

            if !path.exists() {
                return Err(ApiError::NotFound(format!("Image not found: {}", image_id)));
            }

            let data = std::fs::read(&path).map_err(|e| ApiError::Internal(e.to_string()))?;
            let content_type = guess_content_type_from_path(std::path::Path::new(&filename));

            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, &content_type)
                .header(header::CACHE_CONTROL, "public, max-age=31536000")
                .body(Body::from(data))
                .map_err(|e| ApiError::Internal(e.to_string()))
        }
    }
}

pub async fn get_view_input_image(
    State(state): State<AppState>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let subfolder = query.subfolder.unwrap_or_default();
    let filename = query.filename.unwrap_or_default();

    if filename.is_empty() {
        return Err(ApiError::BadRequest("filename is required".to_string()));
    }

    let path = if subfolder.is_empty() {
        state.input_dir.join(&filename)
    } else {
        state.input_dir.join(&subfolder).join(&filename)
    };

    if !path.exists() {
        return Err(ApiError::NotFound(format!("Image not found: {}", filename)));
    }

    let data = std::fs::read(&path).map_err(|e| ApiError::Internal(e.to_string()))?;
    let content_type = guess_content_type_from_path(&path);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, &content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000")
        .body(Body::from(data))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

fn guess_content_type_from_path(path: &std::path::Path) -> String {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        _ => "application/octet-stream",
    }.to_string()
}

fn guess_video_content_type_from_path(path: &std::path::Path) -> String {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }.to_string()
}

fn guess_audio_content_type_from_path(path: &std::path::Path) -> String {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        "wma" => "audio/x-ms-wma",
        "opus" => "audio/opus",
        _ => "application/octet-stream",
    }.to_string()
}

pub async fn get_view_audio(
    State(state): State<AppState>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let subfolder = query.subfolder.unwrap_or_default();
    let filename = query.filename.unwrap_or_default();

    if filename.is_empty() {
        return Err(ApiError::BadRequest("filename is required".to_string()));
    }

    let path = if subfolder.is_empty() {
        state.images.output_dir().join(&filename)
    } else {
        state.images.output_dir().join(&subfolder).join(&filename)
    };

    if !path.exists() {
        let input_path = if subfolder.is_empty() {
            state.input_dir.join(&filename)
        } else {
            state.input_dir.join(&subfolder).join(&filename)
        };
        if input_path.exists() {
            let data = std::fs::read(&input_path).map_err(|e| ApiError::Internal(e.to_string()))?;
            let content_type = guess_audio_content_type_from_path(&input_path);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, &content_type)
                .header(header::CACHE_CONTROL, "public, max-age=31536000")
                .header(header::ACCEPT_RANGES, "bytes")
                .body(Body::from(data))
                .map_err(|e| ApiError::Internal(e.to_string()));
        }
        return Err(ApiError::NotFound(format!("Audio not found: {}", filename)));
    }

    let data = std::fs::read(&path).map_err(|e| ApiError::Internal(e.to_string()))?;
    let content_type = guess_audio_content_type_from_path(&path);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, &content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000")
        .header(header::ACCEPT_RANGES, "bytes")
        .body(Body::from(data))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn get_view_video(
    State(state): State<AppState>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ApiError> {
    let subfolder = query.subfolder.unwrap_or_default();
    let filename = query.filename.unwrap_or_default();

    if filename.is_empty() {
        return Err(ApiError::BadRequest("filename is required".to_string()));
    }

    let path = if subfolder.is_empty() {
        state.images.output_dir().join(&filename)
    } else {
        state.images.output_dir().join(&subfolder).join(&filename)
    };

    if !path.exists() {
        let input_path = if subfolder.is_empty() {
            state.input_dir.join(&filename)
        } else {
            state.input_dir.join(&subfolder).join(&filename)
        };
        if input_path.exists() {
            let data = std::fs::read(&input_path).map_err(|e| ApiError::Internal(e.to_string()))?;
            let content_type = guess_video_content_type_from_path(&input_path);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, &content_type)
                .header(header::CACHE_CONTROL, "public, max-age=31536000")
                .body(Body::from(data))
                .map_err(|e| ApiError::Internal(e.to_string()));
        }
        return Err(ApiError::NotFound(format!("Video not found: {}", filename)));
    }

    let data = std::fs::read(&path).map_err(|e| ApiError::Internal(e.to_string()))?;
    let content_type = guess_video_content_type_from_path(&path);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, &content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000")
        .body(Body::from(data))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn get_image_list(
    State(state): State<AppState>,
    Query(query): Query<ImageQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let subfolder = query.subfolder.as_deref();
    let images = state.images.list_images(subfolder).await;

    let entries: Vec<Value> = images
        .iter()
        .map(|entry| {
            json!({
                "filename": entry.filename,
                "subfolder": entry.subfolder,
                "type": "output",
            })
        })
        .collect();

    Ok(Json(json!({
        "images": entries,
    })))
}

pub async fn post_upload_image(
    State(state): State<AppState>,
    mut multipart: axum::extract::Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let mut filename = String::new();
    let mut subfolder = String::new();
    let mut data = Vec::new();

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::BadRequest(format!("Multipart error: {}", e))
    })? {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "image" => {
                filename = field
                    .file_name()
                    .unwrap_or("upload.png")
                    .to_string();
                data = field
                    .bytes()
                    .await
                    .map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?
                    .to_vec();
            }
            "subfolder" => {
                subfolder = String::from_utf8(
                    field
                        .bytes()
                        .await
                        .map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?
                        .to_vec(),
                )
                .unwrap_or_default();
            }
            _ => {}
        }
    }

    if data.is_empty() {
        return Err(ApiError::BadRequest("No image data provided".to_string()));
    }

    let _image_id = state
        .images
        .save_image(&data, &filename, &subfolder, None)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(json!({
        "name": filename,
        "subfolder": subfolder,
        "type": "output",
    })))
}

#[derive(Deserialize)]
pub struct SaveWorkflowRequest {
    pub name: String,
    pub workflow: serde_json::Value,
    #[serde(default)]
    pub description: Option<String>,
}

pub async fn post_save_workflow(
    State(state): State<AppState>,
    Json(body): Json<SaveWorkflowRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let output_dir = state.images.output_dir();
    let workflows_dir = output_dir.join("workflows");
    std::fs::create_dir_all(&workflows_dir).map_err(|e| ApiError::Internal(e.to_string()))?;

    let filename = format!("{}.json", body.name);
    let path = workflows_dir.join(&filename);

    let workflow_data = serde_json::to_string_pretty(&body.workflow)
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    std::fs::write(&path, workflow_data).map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(json!({
        "name": body.name,
        "path": filename,
    })))
}

#[derive(Deserialize)]
pub struct LoadWorkflowQuery {
    pub name: String,
}

pub async fn get_load_workflow(
    State(state): State<AppState>,
    Query(query): Query<LoadWorkflowQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let output_dir = state.images.output_dir();
    let workflows_dir = output_dir.join("workflows");
    let filename = format!("{}.json", query.name);
    let path = workflows_dir.join(&filename);

    if !path.exists() {
        return Err(ApiError::NotFound(format!(
            "Workflow not found: {}",
            query.name
        )));
    }

    let data = std::fs::read_to_string(&path).map_err(|e| ApiError::Internal(e.to_string()))?;

    let workflow: serde_json::Value =
        serde_json::from_str(&data).map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(workflow))
}

pub async fn get_list_workflows(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let output_dir = state.images.output_dir();
    let workflows_dir = output_dir.join("workflows");

    if !workflows_dir.exists() {
        return Ok(Json(json!({ "workflows": [] })));
    }

    let mut workflows = Vec::new();
    let entries = std::fs::read_dir(&workflows_dir).map_err(|e| ApiError::Internal(e.to_string()))?;

    for entry in entries {
        let entry = entry.map_err(|e| ApiError::Internal(e.to_string()))?;
        let path = entry.path();
        if path.extension().map(|e| e == "json").unwrap_or(false) {
            if let Some(name) = path.file_stem().and_then(|s| s.to_str()) {
                let metadata = entry.metadata().map_err(|e| ApiError::Internal(e.to_string()))?;
                workflows.push(json!({
                    "name": name,
                    "size": metadata.len(),
                    "modified": metadata.modified().ok().map(|t| {
                        std::time::SystemTime::from(t)
                            .duration_since(std::time::UNIX_EPOCH)
                            .ok()
                            .map(|d| d.as_secs())
                    }),
                }));
            }
        }
    }

    Ok(Json(json!({ "workflows": workflows })))
}

pub async fn get_config(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(serde_json::to_value(&*config).unwrap_or(Value::Null)))
}

pub async fn post_config(
    State(state): State<AppState>,
    Json(body): Json<ComfyConfig>,
) -> Result<impl IntoResponse, ApiError> {
    {
        let mut config = state.config.write().map_err(|e| ApiError::Internal(e.to_string()))?;
        *config = body.clone();
    }
    let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
    config.save(&state.config_path)
        .map_err(|e| ApiError::Internal(format!("Failed to save config: {}", e)))?;

    if let Err(e) = state.db.set("comfy_config", &*config) {
        tracing::warn!("Failed to persist config to database: {}", e);
    }

    Ok(Json(serde_json::to_value(&*config).unwrap_or(Value::Null)))
}

pub async fn list_custom_nodes(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let custom_nodes_dir = &state.custom_nodes_dir;
    if !custom_nodes_dir.exists() {
        return Ok(Json(json!({ "nodes": [] })));
    }

    let mut nodes = Vec::new();
    let entries = std::fs::read_dir(custom_nodes_dir).map_err(|e| ApiError::Internal(e.to_string()))?;

    for entry in entries {
        let entry = entry.map_err(|e| ApiError::Internal(e.to_string()))?;
        let path = entry.path();
        if path.extension().map(|e| e == "json").unwrap_or(false) {
            let content = std::fs::read_to_string(&path).map_err(|e| ApiError::Internal(e.to_string()))?;
            if let Ok(node_value) = serde_json::from_str::<Value>(&content) {
                let filename = path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown")
                    .to_string();
                nodes.push(json!({
                    "filename": filename,
                    "definition": node_value,
                }));
            }
        }
    }

    Ok(Json(json!({ "nodes": nodes })))
}

#[derive(Deserialize)]
pub struct SaveCustomNodeRequest {
    pub filename: String,
    pub definition: serde_json::Value,
}

pub async fn save_custom_node(
    State(state): State<AppState>,
    Json(body): Json<SaveCustomNodeRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let custom_nodes_dir = &state.custom_nodes_dir;
    std::fs::create_dir_all(custom_nodes_dir).map_err(|e| ApiError::Internal(e.to_string()))?;

    let safe_filename = body.filename
        .replace("..", "")
        .replace("/", "")
        .replace("\\", "");
    if safe_filename.is_empty() {
        return Err(ApiError::BadRequest("Invalid filename".to_string()));
    }

    let filename = format!("{}.json", safe_filename);
    let path = custom_nodes_dir.join(&filename);

    let content = serde_json::to_string_pretty(&body.definition)
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    std::fs::write(&path, content).map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(Json(json!({
        "filename": safe_filename,
        "path": filename,
    })))
}

pub async fn delete_custom_node(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let safe_filename = filename
        .replace("..", "")
        .replace("/", "")
        .replace("\\", "");
    if safe_filename.is_empty() {
        return Err(ApiError::BadRequest("Invalid filename".to_string()));
    }

    let path = state.custom_nodes_dir.join(format!("{}.json", safe_filename));

    if !path.exists() {
        return Err(ApiError::NotFound(format!("Custom node not found: {}", safe_filename)));
    }

    std::fs::remove_file(&path).map_err(|e| ApiError::Internal(e.to_string()))?;

    Ok(axum::http::StatusCode::OK)
}

pub async fn get_agent_config(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.agent.get_config().await;
    let safe_config = AgentConfig {
        api_key: config.api_key.as_ref().map(|_| "********".to_string()),
        ..config
    };
    Ok(Json(serde_json::to_value(safe_config).unwrap_or(Value::Null)))
}

pub async fn post_agent_config(
    State(state): State<AppState>,
    Json(mut body): Json<AgentConfig>,
) -> Result<impl IntoResponse, ApiError> {
    if body.api_key.as_deref() == Some("********") {
        let existing = state.agent.get_config().await;
        body.api_key = existing.api_key;
    }
    state.agent.set_config(body.clone()).await;

    if let Err(e) = state.db.set("agent_config", &body) {
        tracing::warn!("Failed to persist agent config to database: {}", e);
    }

    let config = state.agent.get_config().await;
    let safe_config = AgentConfig {
        api_key: config.api_key.as_ref().map(|_| "********".to_string()),
        ..config
    };
    Ok(Json(serde_json::to_value(safe_config).unwrap_or(Value::Null)))
}

pub async fn post_agent_chat(
    State(state): State<AppState>,
    Json(body): Json<ChatRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(session_id) = body.session_id.clone() else {
        // Legacy stateless path: nothing is persisted.
        let response = state
            .agent
            .chat(body)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        return Ok(Json(serde_json::to_value(response).unwrap_or(Value::Null)));
    };

    // Persisted path: the database is the source of truth for history.
    if state
        .db
        .get_agent_session(&session_id)
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .is_none()
    {
        return Err(ApiError::NotFound(format!(
            "Agent session not found: {session_id}"
        )));
    }

    // The frontend always appends the new user turn to `messages`; take the
    // last one and rebuild the LLM input from stored history instead of
    // trusting the client-provided array.
    let latest_user = body
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .cloned()
        .ok_or_else(|| ApiError::BadRequest("No user message in request".to_string()))?;

    let history = state
        .db
        .list_agent_messages(&session_id, None)
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let mut replayed: Vec<ChatMessage> = history
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| ChatMessage {
            role: m.role.clone(),
            content: m.content.clone(),
        })
        .collect();
    replayed.push(latest_user.clone());

    let replay_request = ChatRequest {
        messages: replayed,
        context: body.context,
        session_id: Some(session_id.clone()),
    };
    let mut response = state
        .agent
        .chat(replay_request)
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    // Idempotency guard for client retries: skip the user row when the last
    // persisted message is already the identical user turn.
    let already_stored = history
        .last()
        .map(|m| m.role == "user" && m.content == latest_user.content)
        .unwrap_or(false);
    if !already_stored {
        state
            .db
            .add_agent_message(&session_id, "user", &latest_user.content, "[]")
            .map_err(|e| ApiError::Internal(e.to_string()))?;
    }
    let actions_json = serde_json::to_string(&response.actions)?;
    state
        .db
        .add_agent_message(
            &session_id,
            "assistant",
            &response.message.content,
            &actions_json,
        )
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    // Derive a title from the first user message when none was given.
    if let Some(session) = state
        .db
        .get_agent_session(&session_id)
        .map_err(|e| ApiError::Internal(e.to_string()))?
    {
        if session.title.is_empty() {
            let title = build_session_title(&latest_user.content);
            let _ = state.db.rename_agent_session(&session_id, &title);
        }
    }

    response.session_id = Some(session_id);
    Ok(Json(serde_json::to_value(response).unwrap_or(Value::Null)))
}

/// Truncate the first user message into a short session title.
fn build_session_title(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let max_chars = 40;
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut truncated: String = collapsed.chars().take(max_chars).collect();
        truncated.push('…');
        truncated
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub meta: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct RenameSessionRequest {
    pub title: String,
}

#[derive(Debug, Deserialize)]
pub struct AppendMessageRequest {
    pub role: String,
    pub content: String,
    /// Structured agent actions; serialized into the message's `actions` JSON.
    #[serde(default)]
    pub actions: Vec<AgentAction>,
}

#[derive(Debug, Deserialize)]
pub struct SessionListQuery {
    #[serde(default)]
    pub limit: Option<i64>,
}

pub async fn post_agent_session(
    State(state): State<AppState>,
    Json(body): Json<CreateSessionRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let meta = match &body.meta {
        Some(v) => serde_json::to_string(v)?,
        None => "{}".to_string(),
    };
    let session = state
        .db
        .create_agent_session(body.title.as_deref(), Some(&meta))
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(json!({ "session": session })))
}

pub async fn get_agent_sessions(
    State(state): State<AppState>,
    Query(query): Query<SessionListQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let sessions = state
        .db
        .list_agent_sessions(query.limit)
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(json!({ "sessions": sessions })))
}

pub async fn get_agent_session_messages(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<SessionListQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if state
        .db
        .get_agent_session(&session_id)
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .is_none()
    {
        return Err(ApiError::NotFound(format!(
            "Agent session not found: {session_id}"
        )));
    }
    let messages = state
        .db
        .list_agent_messages(&session_id, query.limit)
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(json!({
        "session_id": session_id,
        "messages": messages.iter().map(serialize_message).collect::<Vec<_>>()
    })))
}

pub async fn patch_agent_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Json(body): Json<RenameSessionRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let updated = state
        .db
        .rename_agent_session(&session_id, body.title.trim())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    if !updated {
        return Err(ApiError::NotFound(format!(
            "Agent session not found: {session_id}"
        )));
    }
    let session = state
        .db
        .get_agent_session(&session_id)
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .ok_or_else(|| ApiError::NotFound(format!("Agent session not found: {session_id}")))?;
    Ok(Json(json!({ "session": session })))
}

pub async fn delete_agent_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    // DELETE is idempotent: a missing session still returns 200.
    state
        .db
        .delete_agent_session(&session_id)
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(json!({ "deleted": session_id })))
}

pub async fn post_agent_session_message(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Json(body): Json<AppendMessageRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if !matches!(body.role.as_str(), "user" | "assistant" | "system") {
        return Err(ApiError::BadRequest(format!(
            "Invalid message role: {}",
            body.role
        )));
    }
    if body.content.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "Message content must not be empty".to_string(),
        ));
    }
    let actions_json = serde_json::to_string(&body.actions)?;
    let record = state
        .db
        .add_agent_message(&session_id, &body.role, &body.content, &actions_json)
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(json!({ "message": serialize_message(&record) })))
}

/// Render a stored message with its `actions` JSON parsed back into an array.
fn serialize_message(record: &AgentMessageRecord) -> Value {
    let actions: Value = serde_json::from_str(&record.actions).unwrap_or(json!([]));
    json!({
        "id": record.id,
        "session_id": record.session_id,
        "role": record.role,
        "content": record.content,
        "actions": actions,
        "created_at": record.created_at,
    })
}

pub async fn get_agent_models(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    match state.agent.list_models().await {
        Ok(models) => Ok(Json(json!({ "models": models }))),
        Err(e) => Err(ApiError::Internal(e.to_string())),
    }
}

pub async fn get_llm_config(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let config = state.llm.get_config().await;
    let safe_config = LlmConfig {
        api_key: config.api_key.as_ref().map(|_| "********".to_string()),
        ..config
    };
    Ok(Json(serde_json::to_value(safe_config).unwrap_or(Value::Null)))
}

pub async fn post_llm_config(
    State(state): State<AppState>,
    Json(mut body): Json<LlmConfig>,
) -> Result<impl IntoResponse, ApiError> {
    if body.api_key.as_deref() == Some("********") {
        let existing = state.llm.get_config().await;
        body.api_key = existing.api_key;
    }
    state.llm.set_config(body.clone()).await;

    if let Err(e) = state.db.set("llm_config", &body) {
        tracing::warn!("Failed to persist LLM config to database: {}", e);
    }

    let config = state.llm.get_config().await;
    let safe_config = LlmConfig {
        api_key: config.api_key.as_ref().map(|_| "********".to_string()),
        ..config
    };
    Ok(Json(serde_json::to_value(safe_config).unwrap_or(Value::Null)))
}

pub async fn get_model_download_list() -> Result<impl IntoResponse, ApiError> {
    let list = crate::model_downloads::get_model_download_list();
    Ok(Json(json!(list)))
}

#[derive(Deserialize)]
pub struct DownloadModelRequest {
    pub url: String,
    pub model_type: String,
    pub filename: Option<String>,
}

pub async fn post_download_model(
    State(state): State<AppState>,
    Json(body): Json<DownloadModelRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (dir, filename, hf_token) = {
        let config = state.config.read().map_err(|e| ApiError::Internal(e.to_string()))?;
        let sub_dir = config.get_model_type_dir(&body.model_type);
        let dir = state.models_dir.join(&sub_dir);
        std::fs::create_dir_all(&dir).map_err(|e| ApiError::Internal(e.to_string()))?;

        let filename = body.filename.clone().or_else(|| {
            body.url
                .split('/')
                .next_back()
                .map(|s| {
                    let s = s.to_string();
                    if s.contains('?') {
                        s.split('?').next().unwrap_or(&s).to_string()
                    } else {
                        s
                    }
                })
        }).unwrap_or_else(|| "model.bin".to_string());

        (dir, filename, config.inference.hf_token.clone())
    };

    let file_path = dir.join(&filename);

    if file_path.exists() {
        return Err(ApiError::BadRequest(format!("File already exists: {}", filename)));
    }

    let download_id = uuid::Uuid::new_v4().to_string();

    {
        let mut tracker = state.download_tracker.lock().await;
        tracker.add(crate::download_tracker::DownloadProgress {
            id: download_id.clone(),
            url: body.url.clone(),
            filename: filename.clone(),
            model_type: body.model_type.clone(),
            status: crate::download_tracker::DownloadStatus::Pending,
            downloaded_bytes: 0,
            total_bytes: 0,
            error: None,
        });
    }

    let url = body.url.clone();
    let file_path_clone = file_path.clone();
    let filename_clone = filename.clone();
    let tracker = state.download_tracker.clone();
    let download_id_clone = download_id.clone();

    let is_hf_url = url.contains("huggingface.co") || url.contains("hf.co");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    tokio::spawn(async move {
        let mut current_url = url.clone();
        let mut redirect_count = 0u32;
        let max_redirects = 20u32;

        let response = loop {
            let mut request = client.get(&current_url);
            if is_hf_url {
                if let Some(ref token) = hf_token {
                    if !token.is_empty() {
                        request = request.header("Authorization", format!("Bearer {}", token));
                    }
                }
            }

            match request.send().await {
                Ok(resp) => {
                    if resp.status().is_redirection() {
                        redirect_count += 1;
                        if redirect_count > max_redirects {
                            let mut t = tracker.lock().await;
                            t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, 0, 0, Some("Too many redirects".to_string()));
                            return;
                        }
                        if let Some(location) = resp.headers().get("location") {
                            if let Ok(loc_str) = location.to_str() {
                                current_url = if loc_str.starts_with("http://") || loc_str.starts_with("https://") {
                                    loc_str.to_string()
                                } else {
                                    let base = reqwest::Url::parse(&current_url).unwrap_or_else(|_| reqwest::Url::parse("https://huggingface.co").unwrap());
                                    base.join(loc_str).map(|u| u.to_string()).unwrap_or_else(|_| loc_str.to_string())
                                };
                                continue;
                            }
                        }
                        let mut t = tracker.lock().await;
                        t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, 0, 0, Some("Redirect without Location header".to_string()));
                        return;
                    }
                    break resp;
                }
                Err(e) => {
                    let mut t = tracker.lock().await;
                    t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, 0, 0, Some(e.to_string()));
                    tracing::error!("Download request failed: {}", e);
                    return;
                }
            }
        };

        if !response.status().is_success() {
            let mut t = tracker.lock().await;
            t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, 0, 0, Some(format!("HTTP {}", response.status())));
            tracing::error!("Download failed with status: {}", response.status());
            return;
        }

        let total_size = response.content_length().unwrap_or(0);

        use tokio::io::AsyncWriteExt;
        let mut file = match tokio::fs::File::create(&file_path_clone).await {
            Ok(f) => f,
            Err(e) => {
                let mut t = tracker.lock().await;
                t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, 0, 0, Some(e.to_string()));
                tracing::error!("Failed to create file: {}", e);
                return;
            }
        };

        {
            let mut t = tracker.lock().await;
            t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Downloading, 0, total_size, None);
        }

        let mut stream = response.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_report: u64 = 0;
        use futures::StreamExt;
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    downloaded += bytes.len() as u64;
                    if let Err(e) = file.write_all(&bytes).await {
                        let mut t = tracker.lock().await;
                        t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, downloaded, total_size, Some(e.to_string()));
                        let _ = tokio::fs::remove_file(&file_path_clone).await;
                        return;
                    }
                    if downloaded - last_report > 1024 * 1024 {
                        let mut t = tracker.lock().await;
                        t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Downloading, downloaded, total_size, None);
                        last_report = downloaded;
                    }
                }
                Err(e) => {
                    let mut t = tracker.lock().await;
                    t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, downloaded, total_size, Some(e.to_string()));
                    let _ = tokio::fs::remove_file(&file_path_clone).await;
                    return;
                }
            }
        }
        if let Err(e) = file.flush().await {
            let mut t = tracker.lock().await;
            t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Failed, downloaded, total_size, Some(e.to_string()));
            let _ = tokio::fs::remove_file(&file_path_clone).await;
            return;
        }
        {
            let mut t = tracker.lock().await;
            t.update(&download_id_clone, crate::download_tracker::DownloadStatus::Completed, downloaded, total_size, None);
        }
        tracing::info!("Downloaded model: {} ({} bytes)", filename_clone, downloaded);
    });

    Ok(Json(json!({
        "status": "downloading",
        "download_id": download_id,
        "filename": filename,
        "model_type": body.model_type,
        "url": body.url,
    })))
}

pub async fn get_download_progress(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let tracker = state.download_tracker.lock().await;
    let list = tracker.list();
    Ok(Json(json!({ "downloads": list })))
}

pub async fn delete_download_progress(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let mut tracker = state.download_tracker.lock().await;
    tracker.remove_completed();
    Ok(Json(json!({ "status": "ok" })))
}

pub async fn get_workflow_templates() -> Result<impl IntoResponse, ApiError> {
    let templates = crate::model_knowledge::get_workflow_templates();
    Ok(Json(json!({ "templates": templates })))
}

pub async fn get_workflow_template_by_id(
    Path(template_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    match crate::model_knowledge::get_template_by_id(&template_id) {
        Some(template) => Ok(Json(json!(template))),
        None => Err(ApiError::NotFound(format!(
            "Workflow template not found: {}",
            template_id
        ))),
    }
}

pub async fn get_model_knowledge() -> Result<impl IntoResponse, ApiError> {
    let knowledge = crate::model_knowledge::get_model_knowledge_base();
    Ok(Json(json!({ "models": knowledge })))
}

pub async fn get_model_knowledge_by_name(
    Path(model_name): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let knowledge = crate::model_knowledge::get_model_knowledge_base();
    let model = knowledge
        .iter()
        .find(|m| m.name.to_lowercase().replace(' ', "_") == model_name.to_lowercase().replace(' ', "_")
            || m.name.to_lowercase() == model_name.to_lowercase());
    match model {
        Some(m) => Ok(Json(json!(m))),
        None => Err(ApiError::NotFound(format!(
            "Model knowledge not found: {}",
            model_name
        ))),
    }
}

pub async fn recommend_models(
    Json(body): Json<RecommendModelsRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let knowledge = crate::model_knowledge::get_model_knowledge_base();
    let style_lower = body.style.to_lowercase();

    let recommendations: Vec<&crate::model_knowledge::ModelKnowledge> = knowledge
        .iter()
        .filter(|m| {
            m.style_tags.iter().any(|t| t.to_lowercase().contains(&style_lower))
                || m.name.to_lowercase().contains(&style_lower)
                || m.description.to_lowercase().contains(&style_lower)
                || format!("{:?}", m.category).to_lowercase().contains(&style_lower)
        })
        .collect();

    Ok(Json(json!({ "recommendations": recommendations })))
}

#[derive(Deserialize)]
pub struct RecommendModelsRequest {
    pub style: String,
}

// ===== Asset Management Routes =====

#[derive(Deserialize)]
pub struct AssetQueryParams {
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub asset_type: Option<String>,
    #[serde(default)]
    pub folder_id: Option<i64>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

pub async fn list_assets(
    State(state): State<AppState>,
    Query(params): Query<AssetQueryParams>,
) -> Result<impl IntoResponse, ApiError> {
    let filters = AssetFilters {
        source: params.source,
        asset_type: params.asset_type,
        folder_id: params.folder_id,
        project_id: params.project_id,
        search: params.search,
        limit: params.limit.or(Some(500)),
        offset: params.offset,
    };
    let assets = state.assets.list_assets(&filters)
        .map_err(|e| ApiError::Internal(e))?;
    let total = state.db.count_assets()
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    let asset_json: Vec<Value> = assets.iter().map(|a| {
        let tags: Vec<String> = serde_json::from_str(&a.tags).unwrap_or_default();
        json!({
            "id": a.id,
            "name": a.name,
            "relative_path": a.relative_path,
            "source": a.source,
            "asset_type": a.asset_type,
            "subfolder": a.subfolder,
            "file_size": a.file_size,
            "content_type": a.content_type,
            "prompt_id": a.prompt_id,
            "workflow_id": a.workflow_id,
            "tags": tags,
            "custom_folder_id": a.custom_folder_id,
            "meta": a.meta,
            "project_id": a.project_id,
            "created_at": a.created_at,
            "updated_at": a.updated_at,
        })
    }).collect();

    Ok(Json(json!({ "assets": asset_json, "total": total })))
}

pub async fn upload_asset(
    State(state): State<AppState>,
    mut multipart: axum::extract::Multipart,
) -> Result<impl IntoResponse, ApiError> {
    let mut filename = String::new();
    let mut subfolder = String::new();
    let mut project_id: Option<String> = None;
    let mut data: Vec<u8> = Vec::new();

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::BadRequest(format!("Multipart error: {}", e))
    })? {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                filename = field.file_name().unwrap_or("upload.bin").to_string();
                data = field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec();
            }
            "subfolder" => {
                subfolder = String::from_utf8(
                    field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec(),
                ).unwrap_or_default();
            }
            "project_id" => {
                project_id = String::from_utf8(
                    field.bytes().await.map_err(|e| ApiError::BadRequest(format!("Read error: {}", e)))?.to_vec(),
                ).ok();
            }
            _ => {}
        }
    }

    if data.is_empty() {
        return Err(ApiError::BadRequest("No file data provided".to_string()));
    }

    let asset_id = state.assets.save_uploaded_asset(&data, &filename, &subfolder, project_id.as_deref())
        .map_err(|e| ApiError::Internal(e))?;

    Ok(Json(json!({
        "id": asset_id,
        "name": filename,
        "subfolder": subfolder,
        "source": "uploaded",
    })))
}

pub async fn get_asset_by_id(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ApiError> {
    let asset = state.assets.get_asset(id)
        .map_err(|e| ApiError::Internal(e))?
        .ok_or_else(|| ApiError::NotFound(format!("Asset {} not found", id)))?;

    let tags: Vec<String> = serde_json::from_str(&asset.tags).unwrap_or_default();
    Ok(Json(json!({
        "id": asset.id,
        "name": asset.name,
        "relative_path": asset.relative_path,
        "source": asset.source,
        "asset_type": asset.asset_type,
        "subfolder": asset.subfolder,
        "file_size": asset.file_size,
        "content_type": asset.content_type,
        "prompt_id": asset.prompt_id,
        "workflow_id": asset.workflow_id,
        "tags": tags,
        "custom_folder_id": asset.custom_folder_id,
        "meta": asset.meta,
        "project_id": asset.project_id,
        "created_at": asset.created_at,
        "updated_at": asset.updated_at,
    })))
}

pub async fn delete_asset_by_id(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ApiError> {
    state.assets.delete_asset(id)
        .map_err(|e| ApiError::Internal(e))?;
    Ok(Json(json!({ "success": true, "id": id })))
}

#[derive(Deserialize)]
pub struct UpdateAssetRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub custom_folder_id: Option<Option<i64>>,
}

pub async fn update_asset_by_id(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateAssetRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if let Some(new_name) = body.name {
        state.assets.rename_asset(id, &new_name)
            .map_err(|e| ApiError::Internal(e))?;
    }
    if let Some(tags) = body.tags {
        let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string());
        state.assets.update_tags(id, &tags_json)
            .map_err(|e| ApiError::Internal(e))?;
    }
    if let Some(folder_id) = body.custom_folder_id {
        state.assets.move_to_folder(id, folder_id)
            .map_err(|e| ApiError::Internal(e))?;
    }
    Ok(Json(json!({ "success": true, "id": id })))
}

pub async fn scan_assets(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let count = state.assets.scan_and_sync()
        .map_err(|e| ApiError::Internal(e))?;
    Ok(Json(json!({ "success": true, "new_assets": count })))
}

pub async fn list_asset_folders(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let folders = state.assets.list_folders()
        .map_err(|e| ApiError::Internal(e))?;
    let folder_json: Vec<Value> = folders.iter().map(|f| {
        json!({
            "id": f.id,
            "name": f.name,
            "parent_id": f.parent_id,
            "color": f.color,
            "created_at": f.created_at,
        })
    }).collect();
    Ok(Json(json!({ "folders": folder_json })))
}

#[derive(Deserialize)]
pub struct CreateFolderRequest {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub color: Option<String>,
}

pub async fn create_asset_folder(
    State(state): State<AppState>,
    Json(body): Json<CreateFolderRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let color = body.color.unwrap_or_default();
    let id = state.assets.create_folder(&body.name, body.parent_id, &color)
        .map_err(|e| ApiError::Internal(e))?;
    Ok(Json(json!({ "id": id, "name": body.name, "parent_id": body.parent_id, "color": color })))
}

pub async fn delete_asset_folder(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<impl IntoResponse, ApiError> {
    state.assets.delete_folder(id)
        .map_err(|e| ApiError::Internal(e))?;
    Ok(Json(json!({ "success": true, "id": id })))
}

/// Serve an asset file by its relative path (used for viewing assets).
pub async fn view_asset(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<impl IntoResponse, ApiError> {
    let relative_path = params.get("path").ok_or_else(||
        ApiError::BadRequest("Missing 'path' parameter".to_string())
    )?;

    let abs_path = state.assets.resolve_abs_path(relative_path)
        .ok_or_else(|| ApiError::BadRequest("Invalid asset path".to_string()))?;

    if !abs_path.exists() {
        return Err(ApiError::NotFound(format!("Asset not found: {}", relative_path)));
    }

    // Security: ensure the resolved path is within input or output dir
    let abs_canonical = abs_path.canonicalize().map_err(|e| ApiError::Internal(e.to_string()))?;
    let input_canonical = state.assets.input_dir().canonicalize().unwrap_or_default();
    let output_canonical = state.assets.output_dir().canonicalize().unwrap_or_default();
    if !abs_canonical.starts_with(&input_canonical) && !abs_canonical.starts_with(&output_canonical) {
        return Err(ApiError::BadRequest("Path escapes allowed directories".to_string()));
    }

    let data = std::fs::read(&abs_canonical).map_err(|e| ApiError::Internal(e.to_string()))?;
    let filename_str = abs_canonical.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let content_type = crate::assets::AssetManager::guess_content_type(filename_str);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, &content_type)
        .header(header::CACHE_CONTROL, "public, max-age=31536000")
        .body(Body::from(data))
        .map_err(|e| ApiError::Internal(e.to_string()))
}

/// Build the stable-diffusion.cpp support-list payload: the (possibly cached)
/// upstream scan merged over the built-in snapshot, plus local model files
/// classified against it.
fn sdcpp_support_payload(models_base_dir: &str) -> Value {
    let snap = comfy_inference::sdcpp_snapshot();
    let mut local_models: Vec<Value> = Vec::new();
    let weight_exts = [".safetensors", ".gguf", ".ckpt", ".pt", ".pth"];

    for subdir in ["checkpoints", "diffusion_models"] {
        let dir = std::path::Path::new(models_base_dir).join(subdir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if !weight_exts.iter().any(|ext| lower.ends_with(ext)) {
                continue;
            }
            let family = comfy_inference::sdcpp_match(&name);
            local_models.push(json!({
                "directory": subdir,
                "file": name,
                "supported": family.is_some(),
                "family": family,
            }));
        }
    }
    local_models.sort_by(|a, b| {
        a["directory"]
            .as_str()
            .cmp(&b["directory"].as_str())
            .then_with(|| a["file"].as_str().cmp(&b["file"].as_str()))
    });

    json!({
        "upstream": snap.upstream,
        "source": snap.source,
        "fetched_at_unix": snap.fetched_at_unix,
        "models": snap.entries,
        "local_models": local_models,
    })
}

/// GET /sdcpp/supported_models — list supported families and classify local models.
pub async fn get_sdcpp_supported(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let base_dir = state.config.read().unwrap().models.base_dir.clone();
    Ok(Json(sdcpp_support_payload(&base_dir)))
}

/// POST /sdcpp/refresh — scan the upstream README on GitHub and rebuild the list.
pub async fn post_sdcpp_refresh(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let readme = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .get(comfy_inference::UPSTREAM_README)
        .header("User-Agent", "comfyui-rust")
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("fetch upstream README failed: {e}")))?
        .error_for_status()
        .map_err(|e| ApiError::Internal(format!("upstream HTTP error: {e}")))?
        .text()
        .await
        .map_err(|e| ApiError::Internal(format!("read upstream body failed: {e}")))?;

    let fetched_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let snapshot = comfy_inference::merge_upstream_readme(&readme, fetched_at);
    tracing::info!(
        "stable-diffusion.cpp support list refreshed from GitHub: {} families",
        snapshot.entries.len()
    );

    let base_dir = state.config.read().unwrap().models.base_dir.clone();
    Ok(Json(sdcpp_support_payload(&base_dir)))
}
