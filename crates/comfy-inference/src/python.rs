//! Python HF-model fallback backend.
//!
//! Many new models ship only in HuggingFace format (diffusers pipeline dirs
//! for diffusion, HF CausalLM dirs for LLMs); the C++ engines (sd-cli /
//! llama-cli) usually lag behind in supporting them. This backend shells out
//! to one-shot Python scripts (transformers / diffusers) living under
//! `py/flash_attn_v100/comfy_fallback/`, trading raw performance for fast
//! model coverage.
//!
//! [`FallbackBackend`] wraps a primary CLI/FFI backend and routes HF-format
//! models (or failed primary attempts) to Python automatically.

use crate::backend::InferenceBackend;
use crate::error::{InferenceError, InferenceResult};
use crate::image::{SdAudio, SdImage, SdVideo};
use crate::params::{
    BerniniVideoOutput, BerniniVideoParams, ContextIrParams, Gaussian3DOutput, Gaussian3DParams,
    H3Context, H3Mode, H3Params, ImageGenParams, Music3Output, Music3Params, UpscaleParams,
    VideoGenParams,
};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

/// Name of the fallback package directory inside py/flash_attn_v100.
pub const FALLBACK_PKG_DIR: &str = "py/flash_attn_v100/comfy_fallback";

#[derive(Debug, Clone)]
pub struct PythonInferConfig {
    /// Explicit interpreter path (None = auto-detect).
    pub python_path: Option<String>,
    /// Directory containing llm_generate.py / img_generate.py.
    /// None = `<workspace_root>/py/flash_attn_v100/comfy_fallback`.
    pub script_dir: Option<String>,
    /// "auto" | "cuda" | "cpu"
    pub device: String,
    /// "auto" | "float16" | "bfloat16" | "float32"
    pub dtype: String,
    /// Master switch for the Python fallback.
    pub enabled: bool,
}

impl Default for PythonInferConfig {
    fn default() -> Self {
        Self {
            python_path: None,
            script_dir: None,
            device: "auto".to_string(),
            dtype: "auto".to_string(),
            enabled: true,
        }
    }
}

/// Default fallback script directory relative to the workspace root.
pub fn default_script_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join(FALLBACK_PKG_DIR)
}

/// Resolve the fallback script directory:
/// explicit config -> env `COMFY_PYTHON_SCRIPT_DIR` -> `<workspace_root>/...` -> cwd-relative.
pub fn resolve_script_dir(explicit: Option<&str>, workspace_root: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(dir) = std::env::var("COMFY_PYTHON_SCRIPT_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Some(root) = workspace_root {
        let p = default_script_dir(root);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join(FALLBACK_PKG_DIR);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

/// Check that a venv interpreter still resolves into the venv with an
/// actually usable site-packages directory.
///
/// When `/usr/bin/python3` is upgraded (e.g. 3.12 -> 3.14), the venv's
/// `bin/python3` symlink re-points to the new interpreter. CPython still
/// honors `pyvenv.cfg` (so `sys.prefix` looks fine) but computes
/// `lib/python3.14/site-packages` from its own version — a directory the
/// venv does not have. Probing that the resolved purelib exists catches
/// this class of breakage.
fn venv_prefix_ok(venv_py: &Path) -> bool {
    let Ok(out) = Command::new(venv_py)
        .args(["-c", "import sysconfig; print(sysconfig.get_path('purelib'))"])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let purelib = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if purelib.is_empty() {
        return false;
    }
    let p = PathBuf::from(&purelib);
    // Canonicalize both sides: the venv path may contain unresolved `..`
    // segments (e.g. CARGO_MANIFEST_DIR/../../py/...).
    let in_venv = venv_py
        .ancestors()
        .nth(2)
        .and_then(|root| root.canonicalize().ok())
        .map(|root| {
            p.canonicalize()
                .map(|pc| pc.starts_with(&root))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    in_venv && p.is_dir()
}

/// Path to the Python executable inside a venv root.
///
/// On Windows venvs use `Scripts/python.exe`; on Unix they use `bin/python`.
pub fn venv_python_path(venv_root: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        venv_root.join("Scripts").join("python.exe")
    }
    #[cfg(not(windows))]
    {
        venv_root.join("bin").join("python")
    }
}

/// Re-link a broken venv `bin/python3` to the `/usr/bin/python3.<minor>`
/// matching the venv's `lib/python3.<minor>` site-packages directory.
///
/// This is a Unix-only repair: Windows venvs ship a real `python.exe` copy
/// (not a symlink), so there is nothing to heal there.
#[cfg(unix)]
fn heal_venv_python_link(venv_py: &Path) {
    let Some(bin) = venv_py.parent() else { return };
    let Some(root) = bin.parent() else { return };
    let Ok(entries) = std::fs::read_dir(root.join("lib")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("python3.") && entry.path().is_dir() {
            let sys_py = PathBuf::from("/usr/bin").join(&name);
            if sys_py.exists() {
                let bin_py3 = bin.join("python3");
                let _ = std::fs::remove_file(&bin_py3);
                if std::os::unix::fs::symlink(&sys_py, &bin_py3).is_ok() {
                    tracing::warn!(
                        "Self-healed broken venv interpreter: {} -> {} \
                         (system python3 was upgraded past the venv version)",
                        bin_py3.display(),
                        sys_py.display()
                    );
                }
                break;
            }
        }
    }
}

/// No-op on non-Unix platforms (Windows venvs use a copied python.exe).
#[cfg(not(unix))]
fn heal_venv_python_link(_venv_py: &Path) {}

/// Verify that a venv interpreter is actually usable.
///
/// A distro upgrade of `/usr/bin/python3` (e.g. 3.12 -> 3.14) silently breaks
/// venvs created with the older minor: the venv's `bin/python3` symlink then
/// resolves to an interpreter whose site-packages path no longer matches
/// `lib/python3.12/site-packages`, so `import torch` fails even though the
/// venv directory looks intact. Probe `sys.prefix` and, when it escapes the
/// venv root, re-link `bin/python3` to the matching `/usr/bin/python3.<minor>`
/// and retry. Returns `true` when `venv_py` is usable.
pub fn ensure_venv_python(venv_py: &Path) -> bool {
    if venv_prefix_ok(venv_py) {
        return true;
    }
    heal_venv_python_link(venv_py);
    venv_prefix_ok(venv_py)
}

/// Resolve a Python interpreter:
/// explicit -> env `COMFY_PYTHON_PATH` -> venvs next to the script dir ->
/// known venv locations -> system python.
pub fn resolve_python(explicit: Option<&str>, script_dir: Option<&Path>) -> String {
    if let Some(py) = explicit {
        if !py.is_empty() && py != "python3" && py != "python" {
            return py.to_string();
        }
    }
    if let Ok(py) = std::env::var("COMFY_PYTHON_PATH") {
        if !py.is_empty() {
            return py;
        }
    }

    // script_dir = <workspace>/py/flash_attn_v100/comfy_fallback;
    // its parent is the py project root that may contain a venv.
    if let Some(dir) = script_dir {
        if let Some(project_root) = dir.parent() {
            for venv in &["venv-cu128", ".venv", "venv", "env"] {
                let py = venv_python_path(&project_root.join(venv));
                if py.exists() && ensure_venv_python(&py) {
                    return py.to_string_lossy().to_string();
                }
            }
        }
    }

    // Prefer the venv shipped inside this repository's py project.
    let repo_venv = venv_python_path(&PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../py/flash_attn_v100/venv-cu128"
    )));
    if repo_venv.exists() && ensure_venv_python(&repo_venv) {
        return repo_venv.to_string_lossy().to_string();
    }

    // Platform-specific known venv locations.
    #[cfg(unix)]
    {
        let known = "/home/acproject/workspace/python_projects/flash_attn_v100/venv-cu128/bin/python";
        if Path::new(known).exists() && ensure_venv_python(Path::new(known)) {
            return known.to_string();
        }
    }
    #[cfg(windows)]
    {
        // Common Windows-side ComfyUI Python venv (e.g. M:\Git-ComfyUI\venv).
        for root in &[
            r"M:\Git-ComfyUI\venv",
            r"C:\Git-ComfyUI\venv",
            r"D:\Git-ComfyUI\venv",
        ] {
            let py = venv_python_path(Path::new(root));
            if py.exists() && ensure_venv_python(&py) {
                return py.to_string_lossy().to_string();
            }
        }
    }

    // System interpreter.
    #[cfg(windows)]
    {
        "python".to_string()
    }
    #[cfg(not(windows))]
    {
        "python3".to_string()
    }
}

/// A directory containing a HuggingFace checkpoint (config.json present).
pub fn is_hf_model_dir(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let p = Path::new(path);
    p.is_dir() && p.join("config.json").exists()
}

/// A directory containing a diffusers pipeline (model_index.json present),
/// e.g. `stable-diffusion-xl-base-1.0/` as produced by `snapshot_download`.
pub fn is_diffusers_pipeline_dir(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let p = Path::new(path);
    p.is_dir() && p.join("model_index.json").exists()
}

pub struct PythonBackend {
    config: PythonInferConfig,
    interpreter: String,
    script_dir: Option<PathBuf>,
}

impl std::fmt::Debug for PythonBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PythonBackend")
            .field("config", &self.config)
            .field("interpreter", &self.interpreter)
            .field("script_dir", &self.script_dir)
            .finish()
    }
}

impl PythonBackend {
    pub fn new(config: PythonInferConfig, workspace_root: Option<&Path>) -> Self {
        let script_dir = resolve_script_dir(config.script_dir.as_deref(), workspace_root);
        let interpreter = resolve_python(config.python_path.as_deref(), script_dir.as_deref());
        if script_dir.is_none() {
            tracing::warn!(
                "Python fallback scripts directory not found (looked for {}); \
                 Python inference will fail until it is available",
                FALLBACK_PKG_DIR
            );
        }
        Self {
            config,
            interpreter,
            script_dir,
        }
    }

    pub fn interpreter(&self) -> &str {
        &self.interpreter
    }

    fn script_path(&self, name: &str) -> InferenceResult<PathBuf> {
        let dir = self
            .script_dir
            .clone()
            .ok_or_else(|| InferenceError::BackendNotAvailable(
                "Python fallback script directory not found (py/flash_attn_v100/comfy_fallback)"
                    .to_string(),
            ))?;
        Ok(dir.join(name))
    }

    /// Best model path for HF routing: standalone checkpoint first,
    /// then a diffusion-model component dir. A component file inside a
    /// diffusers pipeline dir (e.g. `transformer/*.safetensors.index.json`)
    /// is resolved back up to the pipeline dir so from_pretrained works.
    fn pick_model_path(params: &ImageGenParams) -> Option<String> {
        let raw = params
            .model_config
            .model_path
            .clone()
            .or_else(|| params.model_config.diffusion_model_path.clone())?;
        let path = Path::new(&raw);
        if !path.is_dir() {
            for ancestor in path.ancestors().skip(1) {
                if ancestor.join("model_index.json").is_file() {
                    return Some(ancestor.to_string_lossy().to_string());
                }
            }
        }
        Some(raw)
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join("comfyui-rust");
        std::fs::create_dir_all(&dir).ok();
        dir
    }

    /// Directory for saved RefMod ``.safetensors`` files.
    fn refmods_dir() -> PathBuf {
        // Resolve relative to the workspace root: models/refmods/
        let candidates: Vec<PathBuf> = [
            std::env::var_os("COMFY_REFMODS_DIR").map(PathBuf::from),
            std::env::current_dir().ok().map(|d| d.join("models/refmods")),
            std::env::current_exe().ok().and_then(|p| {
                p.ancestors().nth(3).map(|r| r.join("models/refmods"))
            }),
        ].into_iter().flatten().collect();
        for c in candidates {
            if c.exists() || c.parent().map(|p| p.exists()).unwrap_or(false) {
                std::fs::create_dir_all(&c).ok();
                return c;
            }
        }
        let dir = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("models/refmods");
        std::fs::create_dir_all(&dir).ok();
        dir
    }

    fn write_temp_png(image: &SdImage, prefix: &str) -> InferenceResult<PathBuf> {
        // Per-call sequence so loop callers (e.g. multiple H3 reference
        // images) never overwrite each other's temp files.
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = Self::temp_dir().join(format!(
            "{}_{}_{}.png",
            prefix,
            std::process::id(),
            seq
        ));
        std::fs::write(&path, image.to_png_bytes()?)
            .map_err(|e| InferenceError::ImageDecodeError(e.to_string()))?;
        Ok(path)
    }

    pub fn generate_image_blocking(&self, params: &ImageGenParams) -> InferenceResult<Vec<SdImage>> {
        let model_path = Self::pick_model_path(params)
            .ok_or_else(|| InferenceError::InvalidParameter("No model path for Python backend".to_string()))?;
        let script = self.script_path("img_generate.py")?;

        let output_path = Self::temp_dir().join(format!("py_img_{}.png", params.seed));
        // Image-edit routing: when the caller supplied reference images
        // (edit input, e.g. Qwen-Image-Edit) rather than an explicit init
        // image, treat the first reference as the image to edit.
        // Instruction-edit pipelines expect a full denoise, so use
        // strength 1.0 instead of the img2img default.
        let init_from_ref = params.init_image.is_none() && !params.ref_images.is_empty();
        let init_path = match params.init_image.as_ref() {
            Some(img) => Some(Self::write_temp_png(img, "py_init")?),
            None if init_from_ref => {
                Some(Self::write_temp_png(&params.ref_images[0], "py_ref")?)
            }
            None => None,
        };
        let init_strength = if init_from_ref { 1.0 } else { params.strength };

        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--model-path".to_string(),
            model_path,
            "--prompt".to_string(),
            params.prompt.clone(),
            "--negative-prompt".to_string(),
            params.negative_prompt.clone(),
            "--width".to_string(),
            params.width.to_string(),
            "--height".to_string(),
            params.height.to_string(),
            "--steps".to_string(),
            params.sample_params.sample_steps.to_string(),
            "--guidance-scale".to_string(),
            params.sample_params.guidance.txt_cfg.to_string(),
            "--seed".to_string(),
            params.seed.to_string(),
            "--output".to_string(),
            output_path.to_string_lossy().to_string(),
            "--device".to_string(),
            self.config.device.clone(),
            "--dtype".to_string(),
            self.config.dtype.clone(),
        ];
        if let Some(ref init) = init_path {
            args.push("--init-image".to_string());
            args.push(init.to_string_lossy().to_string());
            args.push("--strength".to_string());
            args.push(format!("{}", init_strength));
        }
        // LoRA weights: one --lora / --lora-scale pair per entry.
        for lora in &params.loras {
            args.push("--lora".to_string());
            args.push(lora.path.clone());
            args.push("--lora-scale".to_string());
            args.push(format!("{}", lora.multiplier));
        }
        // Flow-matching shift (e.g. Qwen-Image-Edit 2509/2511 needs 3.0).
        if let Some(fs) = params.sample_params.flow_shift {
            args.push("--flow-shift".to_string());
            args.push(fs.to_string());
        }

        tracing::info!(
            "Python fallback image generation: {} {}",
            self.interpreter,
            args.join(" ")
        );

        // Spawn with piped stderr so we can stream progress logs to the server
        // log in real time (img_generate.py logs to stderr).
        let mut child = Command::new(&self.interpreter)
            .args(&args)
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}",
                self.interpreter, e
            )))?;

        // Stream stderr to the server log in real time. tqdm progress bars
        // use '\r' (carriage return) to update in place, so we split on BOTH
        // '\r' and '\n' — otherwise 40 steps of progress get buffered as one
        // giant line and never appear until the run finishes.
        let stderr = child.stderr.take().expect("stderr was piped");
        let mut reader = BufReader::new(stderr);
        let mut pending: Vec<u8> = Vec::new();
        let mut tail: Vec<String> = Vec::with_capacity(50);
        let mut chunk = vec![0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => {
                    // EOF: flush any trailing partial line.
                    if !pending.is_empty() {
                        let s = String::from_utf8_lossy(&pending).to_string();
                        tracing::info!("[img_generate] {}", s);
                        if tail.len() >= 50 { tail.remove(0); }
                        tail.push(s);
                    }
                    break;
                }
                Ok(n) => {
                    let data = &chunk[..n];
                    let mut start = 0;
                    for (i, &b) in data.iter().enumerate() {
                        if b == b'\r' || b == b'\n' {
                            pending.extend_from_slice(&data[start..i]);
                            if !pending.is_empty() {
                                let s = String::from_utf8_lossy(&pending).to_string();
                                tracing::info!("[img_generate] {}", s);
                                if tail.len() >= 50 { tail.remove(0); }
                                tail.push(s);
                                pending.clear();
                            }
                            start = i + 1;
                        }
                    }
                    pending.extend_from_slice(&data[start..]);
                }
                Err(_) => break,
            }
        }

        let status = child.wait().map_err(|e| {
            InferenceError::BackendNotAvailable(format!("Failed to wait for Python fallback: {}", e))
        })?;

        if !status.success() {
            let tail_str = tail.iter().rev().take(10).rev().cloned().collect::<Vec<_>>().join("\n");
            return Err(InferenceError::GenerationFailed(format!(
                "Python img_generate.py exited with status {}: {}",
                status, tail_str
            )));
        }

        if !output_path.exists() {
            return Err(InferenceError::GenerationFailed(
                "Python fallback produced no output image".to_string(),
            ));
        }

        let bytes = std::fs::read(&output_path)
            .map_err(|e| InferenceError::ImageDecodeError(e.to_string()))?;
        let img = SdImage::from_png_bytes(&bytes)?;
        Ok(vec![img])
    }

    /// Remove the background of an input image using rembg.
    ///
    /// Calls `py/flash_attn_v100/comfy_fallback/remove_background.py` which
    /// uses the rembg library (default model: bria-rmbg).
    pub fn remove_background_blocking(
        &self,
        image: &SdImage,
        model: &str,
    ) -> InferenceResult<Vec<SdImage>> {
        let script = self.script_path("remove_background.py")?;
        let input_path = Self::write_temp_png(image, "py_rmbg_in")?;
        let output_path = Self::temp_dir().join(format!(
            "py_rmbg_out_{}_{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));

        let args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--input".to_string(),
            input_path.to_string_lossy().to_string(),
            "--output".to_string(),
            output_path.to_string_lossy().to_string(),
            "--model".to_string(),
            model.to_string(),
            "--device".to_string(),
            self.config.device.clone(),
        ];

        tracing::info!(
            "Python fallback remove_background: {} {}",
            self.interpreter,
            args.join(" ")
        );

        let output = Command::new(&self.interpreter)
            .args(&args)
            .output()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}",
                self.interpreter, e
            )))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "Python remove_background.py exited with status {}: {}",
                output.status,
                stderr.lines().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
            )));
        }

        if !output_path.exists() {
            return Err(InferenceError::GenerationFailed(
                "Python fallback produced no output image".to_string(),
            ));
        }

        let bytes = std::fs::read(&output_path)
            .map_err(|e| InferenceError::ImageDecodeError(e.to_string()))?;
        let img = SdImage::from_png_bytes(&bytes)?;
        Ok(vec![img])
    }

    /// Extract a MiniMax H3 RefMod from reference images.
    ///
    /// Calls ``refmod.py extract`` which loads the H3 video VAE, encodes each
    /// image (pooling/optimising in training mode), and writes a
    /// ``.safetensors`` mod under ``models/refmods/``.  The printed stdout
    /// line is the saved path.
    pub fn refmod_extract_blocking(
        &self,
        image_paths: &[String],
        vae_dir: &str,
        name: &str,
        mode: &str,
        resolution: i64,
        pool: i64,
        identity: i64,
        concept_type: &str,
        description: &str,
    ) -> InferenceResult<String> {
        let script = self.script_path("refmod.py")?;
        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "extract".to_string(),
            "--vae".to_string(), vae_dir.to_string(),
            "--name".to_string(), name.to_string(),
            "--out".to_string(), Self::refmods_dir().to_string_lossy().to_string(),
            "--mode".to_string(), mode.to_string(),
            "--resolution".to_string(), resolution.to_string(),
            "--pool".to_string(), pool.to_string(),
            "--identity".to_string(), identity.to_string(),
            "--concept-type".to_string(), concept_type.to_string(),
            "--device".to_string(), self.config.device.clone(),
        ];
        for p in image_paths {
            args.push("--image".to_string());
            args.push(p.clone());
        }
        if !description.is_empty() {
            args.push("--description".to_string());
            args.push(description.to_string());
        }

        tracing::info!("Python refmod extract: {} {}", self.interpreter, args.join(" "));
        let output = Command::new(&self.interpreter).args(&args).output().map_err(|e| {
            InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python refmod.py: {}", e))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "refmod.py extract exited with status {}: {}",
                output.status,
                stderr.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let path = stdout.lines().last().unwrap_or("").trim().to_string();
        if path.is_empty() || !std::path::Path::new(&path).exists() {
            return Err(InferenceError::GenerationFailed(
                "refmod.py extract did not produce an output path".to_string(),
            ));
        }
        Ok(path)
    }

    /// Decode a RefMod's first latent frame back to an image.
    pub fn refmod_decode_blocking(
        &self,
        mod_path: &str,
        vae_dir: &str,
    ) -> InferenceResult<SdImage> {
        let script = self.script_path("refmod.py")?;
        let output_path = Self::temp_dir().join(format!(
            "py_refmod_decode_{}_{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos()).unwrap_or(0)
        ));

        let args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "decode".to_string(),
            "--vae".to_string(), vae_dir.to_string(),
            "--mod".to_string(), mod_path.to_string(),
            "--out".to_string(), output_path.to_string_lossy().to_string(),
            "--device".to_string(), self.config.device.clone(),
        ];

        tracing::info!("Python refmod decode: {} {}", self.interpreter, args.join(" "));
        let output = Command::new(&self.interpreter).args(&args).output().map_err(|e| {
            InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python refmod.py: {}", e))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "refmod.py decode exited with status {}: {}",
                output.status,
                stderr.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
            )));
        }

        let bytes = std::fs::read(&output_path)
            .map_err(|e| InferenceError::ImageDecodeError(e.to_string()))?;
        Ok(SdImage::from_png_bytes(&bytes)?)
    }

    /// Run the Bernini-R one-shot script (t2i / i2i single frame).
    pub fn generate_bernini_blocking(
        &self,
        params: &ImageGenParams,
    ) -> InferenceResult<Vec<SdImage>> {
        let model_path = Self::pick_model_path(params)
            .ok_or_else(|| InferenceError::InvalidParameter("No model path for Bernini fallback".to_string()))?;
        let script = self.script_path("bernini_generate.py")?;

        let output_path = Self::temp_dir().join(format!("py_bernini_{}.png", params.seed));
        let init_path = params
            .init_image
            .as_ref()
            .map(|img| Self::write_temp_png(img, "py_bernini_init"))
            .transpose()?;

        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--config".to_string(),
            model_path,
            "--prompt".to_string(),
            params.prompt.clone(),
            "--width".to_string(),
            params.width.to_string(),
            "--height".to_string(),
            params.height.to_string(),
            "--steps".to_string(),
            params.sample_params.sample_steps.to_string(),
            "--seed".to_string(),
            params.seed.to_string(),
            "--output".to_string(),
            output_path.to_string_lossy().to_string(),
            "--device".to_string(),
            self.config.device.clone(),
            "--dtype".to_string(),
            self.config.dtype.clone(),
        ];
        if !params.negative_prompt.is_empty() {
            args.push("--neg-prompt".to_string());
            args.push(params.negative_prompt.clone());
        }
        if let Some(ref init) = init_path {
            args.push("--input".to_string());
            args.push(init.to_string_lossy().to_string());
        }

        tracing::info!(
            "Python fallback Bernini-R image generation: {} {}",
            self.interpreter,
            args.join(" ")
        );

        let output = Command::new(&self.interpreter)
            .args(&args)
            .output()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}",
                self.interpreter, e
            )))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "Python bernini_generate.py exited with status {}: {}",
                output.status,
                stderr.lines().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
            )));
        }

        if !output_path.exists() {
            return Err(InferenceError::GenerationFailed(
                "Python Bernini fallback produced no output image".to_string(),
            ));
        }

        let bytes = std::fs::read(&output_path)
            .map_err(|e| InferenceError::ImageDecodeError(e.to_string()))?;
        let img = SdImage::from_png_bytes(&bytes)?;
        Ok(vec![img])
    }

    /// Run the Bernini-R one-shot script for video (t2v / v2v, mp4 output).
    pub fn generate_bernini_video_blocking(
        &self,
        params: &BerniniVideoParams,
    ) -> InferenceResult<BerniniVideoOutput> {
        let model_path = params
            .model_config
            .model_path
            .clone()
            .or_else(|| params.model_config.diffusion_model_path.clone())
            .ok_or_else(|| {
                InferenceError::InvalidParameter("No model path for Bernini video fallback".to_string())
            })?;
        // Pre-validate the model directory shape so a mismatched model fails
        // before any Python process is spawned. A missing path is reported
        // first (higher priority) than the Bernini shape rule.
        if !Path::new(&model_path).exists() {
            return Err(InferenceError::InvalidParameter(format!(
                "Bernini video model path does not exist: '{}'",
                model_path
            )));
        }
        if !Self::is_bernini_model_dir(&model_path) {
            return Err(InferenceError::InvalidParameter(format!(
                "'{}' is not a Bernini-R model directory: expected a directory whose name contains 'bernini' and which contains a config.json",
                model_path
            )));
        }
        let script = self.script_path("bernini_generate.py")?;

        let output_path = match params.output_path.clone() {
            Some(p) => PathBuf::from(p),
            None => Self::temp_dir().join(format!("py_bernini_v_{}.mp4", params.seed)),
        };
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent).ok();
        }

        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--config".to_string(),
            model_path,
            "--prompt".to_string(),
            params.prompt.clone(),
            "--output".to_string(),
            output_path.to_string_lossy().to_string(),
            "--steps".to_string(),
            params.steps.to_string(),
            "--seed".to_string(),
            params.seed.to_string(),
            "--num-frames".to_string(),
            params.num_frames.to_string(),
            "--fps".to_string(),
            params.fps.to_string(),
            "--max-image-size".to_string(),
            params.max_image_size.to_string(),
            "--device".to_string(),
            self.config.device.clone(),
            "--dtype".to_string(),
            self.config.dtype.clone(),
        ];
        // Width/height only drive t2v; v2v follows the source clip. The script
        // ignores them when --video is set, so passing them unconditionally is
        // harmless and keeps the CLI uniform.
        args.push("--width".to_string());
        args.push(params.width.to_string());
        args.push("--height".to_string());
        args.push(params.height.to_string());
        if !params.negative_prompt.is_empty() {
            args.push("--neg-prompt".to_string());
            args.push(params.negative_prompt.clone());
        }
        if let Some(ref video) = params.input_video_path {
            args.push("--video".to_string());
            args.push(video.clone());
        }
        if params.guidance_mode != "auto" {
            args.push("--guidance-mode".to_string());
            args.push(params.guidance_mode.clone());
        }

        tracing::info!(
            "Python fallback Bernini-R video generation: {} {}",
            self.interpreter,
            args.join(" ")
        );

        let output = Command::new(&self.interpreter)
            .args(&args)
            .output()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}",
                self.interpreter, e
            )))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "Python bernini_generate.py (video) exited with status {}: {}",
                output.status,
                stderr
                    .lines()
                    .rev()
                    .take(12)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            )));
        }

        // The script's last stdout line is a JSON result object. The script
        // may rename non-mp4 outputs, so prefer its reported path.
        let stdout = String::from_utf8_lossy(&output.stdout);
        let json_line = stdout
            .lines()
            .rev()
            .find(|l| l.trim_start().starts_with('{'))
            .map(|l| l.to_string());
        let parsed = json_line
            .as_deref()
            .and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok());

        let reported = parsed
            .as_ref()
            .and_then(|v| v.get("output").and_then(|x| x.as_str()))
            .map(PathBuf::from);
        let final_path = match reported {
            Some(p) if p.exists() => p,
            _ if output_path.exists() => output_path,
            _ => {
                return Err(InferenceError::GenerationFailed(
                    "Python Bernini video fallback produced no output mp4".to_string(),
                ));
            }
        };

        let as_str = |key: &str, default: &str| {
            parsed
                .as_ref()
                .and_then(|v| v.get(key).and_then(|x| x.as_str()))
                .unwrap_or(default)
                .to_string()
        };
        let task = if params.input_video_path.is_some() { "v2v" } else { "t2v" };

        Ok(BerniniVideoOutput {
            output_file: final_path.to_string_lossy().to_string(),
            task: as_str("task", task),
            guidance_mode: as_str("guidance_mode", &params.guidance_mode),
            num_frames: parsed
                .as_ref()
                .and_then(|v| v.get("num_frames").and_then(|x| x.as_i64()))
                .unwrap_or(params.num_frames as i64) as i32,
            fps: parsed
                .as_ref()
                .and_then(|v| v.get("fps").and_then(|x| x.as_i64()))
                .unwrap_or(params.fps as i64) as i32,
            seed: parsed
                .as_ref()
                .and_then(|v| v.get("seed").and_then(|x| x.as_i64()))
                .unwrap_or(params.seed),
        })
    }

    /// Whether `path` is a Bernini-R self-contained model directory.
    ///
    /// Such dirs ship a custom `config.json` (`model_type=bernini_renderer`)
    /// rather than a diffusers `model_index.json`, so the regular pipeline-dir
    /// detection does not see them.
    pub fn is_bernini_model_dir(path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        let p = Path::new(path);
        let name_ok = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase().contains("bernini"))
            .unwrap_or(false);
        name_ok && p.is_dir() && p.join("config.json").exists()
    }

    /// Run the TripoSplat one-shot script (image -> 3D Gaussian PLY/SPLAT).
    pub fn generate_3d_gaussian_blocking(
        &self,
        params: &Gaussian3DParams,
    ) -> InferenceResult<Gaussian3DOutput> {
        let script = self.script_path("triposplat_generate.py")?;
        let mc = &params.model_config;

        let ckpt = mc
            .model_path
            .clone()
            .or_else(|| mc.diffusion_model_path.clone())
            .ok_or_else(|| {
                InferenceError::InvalidParameter(
                    "No TripoSplat checkpoint path for Python backend".to_string(),
                )
            })?;
        let decoder = mc.decoder_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter(
                "No TripoSplat gaussian decoder path (triposplat_vae_decoder)".to_string(),
            )
        })?;
        let dinov3 = mc.clip_vision_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter("No DINOv3 clip-vision path".to_string())
        })?;
        let vae_encoder = mc.vae_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter("No FLUX2 VAE encoder path".to_string())
        })?;
        let rmbg = mc.rmbg_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter("No background-removal (BiRefNet) path".to_string())
        })?;

        let input_image = params.input_image.as_ref().ok_or_else(|| {
            InferenceError::InvalidParameter("No input image for 3D generation".to_string())
        })?;
        let input_path = Self::write_temp_png(input_image, "py_3d_input")?;

        let format = if params.output_format == 1 { "splat" } else { "ply" };
        let output_path = match params.output_path.clone() {
            Some(p) => PathBuf::from(p),
            None => Self::temp_dir().join(format!("py_3d_{}.{}", params.seed, format)),
        };
        let prepared_path = output_path
            .with_extension("")
            .with_file_name(format!(
                "{}_preprocessed.webp",
                output_path
                    .with_extension("")
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            ));

        let args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--input".into(),
            input_path.to_string_lossy().to_string(),
            "--output".into(),
            output_path.to_string_lossy().to_string(),
            "--format".into(),
            format.into(),
            "--prepared-output".into(),
            prepared_path.to_string_lossy().to_string(),
            "--ckpt".into(),
            ckpt,
            "--decoder".into(),
            decoder,
            "--dinov3".into(),
            dinov3,
            "--vae-encoder".into(),
            vae_encoder,
            "--rmbg".into(),
            rmbg,
            "--seed".into(),
            params.seed.to_string(),
            "--steps".into(),
            params.steps.to_string(),
            "--guidance-scale".into(),
            params.guidance_scale.to_string(),
            "--num-gaussians".into(),
            params.num_gaussians.to_string(),
            "--erode-radius".into(),
            params.erode_radius.to_string(),
            "--device".into(),
            self.config.device.clone(),
            "--dtype".into(),
            self.config.dtype.clone(),
        ];

        tracing::info!(
            "Python fallback TripoSplat 3D generation: {} {}",
            self.interpreter,
            args.join(" ")
        );

        let output = Command::new(&self.interpreter)
            .args(&args)
            .output()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}",
                self.interpreter, e
            )))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "Python triposplat_generate.py exited with status {}: {}",
                output.status,
                stderr
                    .lines()
                    .rev()
                    .take(10)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            )));
        }

        if !output_path.exists() {
            return Err(InferenceError::GenerationFailed(
                "Python TripoSplat fallback produced no output file".to_string(),
            ));
        }

        // The script's last stdout line is a JSON result object.
        let stdout = String::from_utf8_lossy(&output.stdout);
        let last_line = stdout.lines().rev().find(|l| l.trim_start().starts_with('{'));
        let num_gaussians = last_line
            .and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .and_then(|v| v.get("num_gaussians").and_then(|n| n.as_u64()))
            .unwrap_or(0) as usize;

        Ok(Gaussian3DOutput {
            xyz: Vec::new(),
            features_dc: Vec::new(),
            opacity: Vec::new(),
            scaling: Vec::new(),
            rotation: Vec::new(),
            num_gaussians,
            output_file: Some(output_path.to_string_lossy().to_string()),
        })
    }

    /// Run a fallback script and parse its last stdout JSON object.
    fn run_json_script(&self, label: &str, args: &[String]) -> InferenceResult<serde_json::Value> {
        tracing::info!("Python fallback {label}: {} {}", self.interpreter, args.join(" "));
        let output = Command::new(&self.interpreter)
            .args(args)
            .output()
            .map_err(|e| InferenceError::BackendNotAvailable(format!(
                "Failed to execute Python fallback '{}': {}", self.interpreter, e
            )))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(InferenceError::GenerationFailed(format!(
                "Python {label} exited with status {}: {}",
                output.status,
                stderr.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev()
                    .collect::<Vec<_>>().join("\n")
            )));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout
            .lines()
            .rev()
            .find(|l| l.trim_start().starts_with('{'))
            .ok_or_else(|| InferenceError::GenerationFailed(
                format!("Python {label} produced no JSON result line")
            ))?;
        serde_json::from_str(line).map_err(|e| InferenceError::GenerationFailed(
            format!("Python {label} returned invalid JSON: {e}")
        ))
    }

    /// Run the MiniMax-H3 script (t2va/fl2va/ref2va -> mp4 with stereo audio).
    pub fn generate_h3_blocking(&self, params: &H3Params) -> InferenceResult<SdVideo> {
        let model_path = params.model_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter("H3Params.model_path is required for the Python H3 fallback".to_string())
        })?;
        let script = self.script_path("h3_generate.py")?;

        // The released Python pipeline supports the omni-av tasks; audio-only
        // modes (SFX/Audio) have no dedicated entry point here.
        let (workflow, keyframe_paths, reference_paths) = match params.mode {
            H3Mode::T2VA => ("t2va", Vec::new(), Vec::new()),
            H3Mode::I2VA | H3Mode::MR2VA | H3Mode::Ref2VA => {
                let variant = params.variant.as_deref().unwrap_or("");
                if variant == "ref2va" || (variant.is_empty() && matches!(params.mode, H3Mode::Ref2VA)) {
                    if params.reference_video.is_some() || params.audio_guide.is_some() {
                        return Err(InferenceError::InvalidParameter(
                            "Decoded reference_video/audio_guide inputs are not supported by the \
                             Python H3 path; pass reference_video_paths/reference_audio_paths"
                                .to_string(),
                        ));
                    }
                    let mut refs = Vec::new();
                    for img in &params.reference_images {
                        refs.push((Self::write_temp_png(img, "py_h3_ref")?, "@image".to_string()));
                    }
                    // Keep original media paths: h3_generate.py passes them to
                    // VideoReference.from_file / AudioReference.from_file.
                    for path in &params.reference_video_paths {
                        refs.push((PathBuf::from(path), "@video".to_string()));
                    }
                    for path in &params.reference_audio_paths {
                        refs.push((PathBuf::from(path), "@audio".to_string()));
                    }
                    ("ref2va", Vec::new(), refs)
                } else {
                    // I2VA -> first-keyframe (fl2va), optionally with last keyframe
                    let Some(first) = params.reference_images.first() else {
                        return Err(InferenceError::InvalidParameter(
                            "I2VA requires at least one reference image".to_string()
                        ));
                    };
                    let path = Self::write_temp_png(first, "py_h3_first")?;
                    let mut kf = vec![("--first-frame".to_string(), path.to_string_lossy().to_string())];
                    if let Some(last) = &params.last_frame {
                        let lpath = Self::write_temp_png(last, "py_h3_last")?;
                        kf.push(("--last-frame".to_string(), lpath.to_string_lossy().to_string()));
                    }
                    ("fl2va", kf, Vec::new())
                }
            }
            H3Mode::SFX | H3Mode::Audio => {
                return Err(InferenceError::UnsupportedOperation(
                    "The Python H3 fallback supports joint audio-video tasks (t2va/i2va/ref2va), \
                     not SFX/audio-only modes".to_string()
                ));
            }
        };

        let output_path = Self::temp_dir().join(format!("py_h3_{}.mp4", params.seed));
        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--model".into(), model_path,
            "--workflow".into(), workflow.into(),
            "--prompt".into(), params.prompt.clone(),
            "--output".into(), output_path.to_string_lossy().to_string(),
            "--num-frames".into(), params.num_frames.to_string(),
            "--steps".into(), params.num_inference_steps.to_string(),
            "--seed".into(), params.seed.to_string(),
            "--device".into(), self.config.device.clone(),
            "--dtype".into(), self.config.dtype.clone(),
        ];
        if params.width > 0 && params.height > 0 {
            args.push("--width".into());
            args.push(params.width.to_string());
            args.push("--height".into());
            args.push(params.height.to_string());
        }
        for (flag, value) in keyframe_paths {
            args.push(flag);
            args.push(value);
        }
        for (path, suffix) in reference_paths {
            args.push("--reference".into());
            args.push(format!("{}{}", path.to_string_lossy(), suffix));
        }
        if params.offload {
            args.push("--offload".into());
        }
        if params.split_gpu {
            // Multi-GPU split: transformer / text_encoder / VAE on separate
            // cards, every cross-card tensor routed through host memory (no P2P).
            args.push("--split-gpu".into());
        }
        if let Some(ref lora) = params.lora_path {
            if !lora.trim().is_empty() && std::path::Path::new(lora).exists() {
                args.push("--lora".into());
                args.push(lora.clone());
            }
        }

        let json = self.run_json_script("h3_generate.py", &args)?;
        let reported = json.get("output").and_then(|v| v.as_str()).map(PathBuf::from);
        let mp4 = match reported {
            Some(p) if p.exists() => p,
            _ if output_path.exists() => output_path,
            _ => return Err(InferenceError::GenerationFailed(
                "Python h3_generate.py produced no output mp4".to_string()
            )),
        };

        let fps = json.get("fps").and_then(|v| v.as_i64()).unwrap_or(params.fps as i64) as i32;
        let mut video = SdVideo::decode_with_ffmpeg(&mp4, fps).map_err(|e| {
            InferenceError::GenerationFailed(format!("failed to decode H3 mp4 frames: {e}"))
        })?;

        // The mp4 already carries the generated stereo track; demux it once so
        // downstream AUDIO consumers (SaveAudio, SaveVideoWithAudio) can use it.
        if let Some(ffmpeg) = SdVideo::resolve_full_or_any_ffmpeg() {
            let wav_path = Self::temp_dir().join(format!("py_h3_{}.wav", params.seed));
            let ff = Command::new(ffmpeg)
                .arg("-y").arg("-i").arg(&mp4)
                .arg("-vn").arg("-acodec").arg("pcm_s16le")
                .arg("-ar").arg("32000").arg("-ac").arg("2")
                .arg(&wav_path)
                .output();
            if let Ok(out) = ff {
                if out.status.success() {
                    if let Ok(bytes) = std::fs::read(&wav_path) {
                        if let Ok(audio) = SdAudio::from_wav_bytes(&bytes) {
                            video.audio = Some(audio);
                        }
                    }
                } else {
                    tracing::warn!("H3 audio demux failed; video frames are still available");
                }
            }
        } else {
            tracing::warn!("ffmpeg unavailable; H3 SdVideo carries no decoded audio track");
        }
        Ok(video)
    }

    /// Run the H3-Context-IR script (hosted MiniMax API, or local template).
    pub fn context_ir_blocking(&self, params: &ContextIrParams) -> InferenceResult<H3Context> {
        let script = self.script_path("h3_context_ir.py")?;
        let mut args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--text".into(),
            params.user_prompt.clone().unwrap_or_default(),
        ];
        if params.parse_bgm {
            args.push("--parse-bgm".into());
        }
        if !params.parse_sfx {
            args.push("--no-parse-sfx".into());
        }
        // Local template mode ignores media; the hosted API receives a text note
        // for attachments. Passing the files themselves requires a hosted upload
        // URL the platform does not currently expose here.
        let v = self.run_json_script("h3_context_ir.py", &args)?;
        let as_str = |key: &str| v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string();
        Ok(H3Context {
            subject: as_str("subject"),
            environment: as_str("environment"),
            style: as_str("style"),
            camera_motion: as_str("camera_motion"),
            sound_effects: v.get("sound_effects")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
            bgm: v.get("bgm").and_then(|x| x.as_str()).map(str::to_string),
            negative_prompt: v.get("negative_prompt").and_then(|x| x.as_str()).map(str::to_string),
        })
    }

    /// Run the MiniMax-Music3 script (lyrics + structured caption -> WAV).
    pub fn generate_music3_blocking(&self, params: &Music3Params) -> InferenceResult<Music3Output> {
        let model_path = params.model_path.clone().ok_or_else(|| {
            InferenceError::InvalidParameter("Music3Params.model_path is required".to_string())
        })?;
        let script = self.script_path("music3_generate.py")?;
        let output_path = match params.output_path.clone() {
            Some(p) => PathBuf::from(p),
            None => Self::temp_dir().join(format!("py_music3_{}.wav", params.seed)),
        };
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let args: Vec<String> = vec![
            script.to_string_lossy().to_string(),
            "--model".into(), model_path,
            "--lyrics".into(), params.lyrics.clone(),
            "--prompt".into(), params.prompt.clone(),
            "--output".into(), output_path.to_string_lossy().to_string(),
            "--audio-duration".into(), params.audio_duration.to_string(),
            "--seed".into(), params.seed.to_string(),
            "--max-new-tokens".into(), params.resolved_max_new_tokens().to_string(),
            "--device".into(), self.config.device.clone(),
            "--dtype".into(), self.config.dtype.clone(),
        ];

        let json = self.run_json_script("music3_generate.py", &args)?;
        let final_path = json.get("output").and_then(|v| v.as_str())
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .unwrap_or(output_path);
        if !final_path.exists() {
            return Err(InferenceError::GenerationFailed(
                "Python music3_generate.py produced no output wav".to_string()
            ));
        }
        let bytes = std::fs::read(&final_path).map_err(|e| {
            InferenceError::ImageDecodeError(format!("failed to read Music3 wav: {e}"))
        })?;
        let audio = SdAudio::from_wav_bytes(&bytes)?;
        Ok(Music3Output {
            output_file: final_path.to_string_lossy().to_string(),
            sample_rate: json.get("sample_rate").and_then(|v| v.as_u64())
                .unwrap_or(audio.sample_rate as u64) as u32,
            channels: json.get("channels").and_then(|v| v.as_u64())
                .unwrap_or(audio.channels as u64) as u32,
            duration_sec: json.get("duration_sec").and_then(|v| v.as_f64())
                .unwrap_or_else(|| audio.duration_sec() as f64),
            seed: json.get("seed").and_then(|v| v.as_i64()).unwrap_or(params.seed),
            audio,
        })
    }

    /// Whether `path` is a MiniMax-H3 modular model repository.
    pub fn is_minimax_h3_dir(path: &str) -> bool {
        Self::read_modular_class(path).map(|c| c.contains("MiniMaxH3")).unwrap_or(false)
    }

    /// Whether `path` is a MiniMax-Music3 modular model repository.
    pub fn is_music3_dir(path: &str) -> bool {
        Self::read_modular_class(path).map(|c| c.contains("Music3")).unwrap_or(false)
    }

    fn read_modular_class(path: &str) -> Option<String> {
        if path.is_empty() {
            return None;
        }
        let p = Path::new(path);
        if !p.is_dir() {
            return None;
        }
        for file in ["modular_model_index.json", "model_index.json", "config.json"] {
            if let Ok(text) = std::fs::read_to_string(p.join(file)) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(c) = v.get("_class_name").and_then(|x| x.as_str()) {
                        return Some(c.to_string());
                    }
                    if let Some(a) = v.get("architectures").and_then(|x| x.as_array()) {
                        if let Some(c) = a.first().and_then(|x| x.as_str()) {
                            return Some(c.to_string());
                        }
                    }
                }
            }
        }
        None
    }
}

impl InferenceBackend for PythonBackend {
    fn supports_image_generation(&self) -> bool {
        self.script_path("img_generate.py").map(|p| p.exists()).unwrap_or(false)
    }

    fn supports_video_generation(&self) -> bool {
        false
    }

    fn supports_3d_generation(&self) -> bool {
        self.script_path("triposplat_generate.py")
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    fn supports_audio_video_generation(&self) -> bool {
        self.script_path("h3_generate.py").map(|p| p.exists()).unwrap_or(false)
    }

    fn supports_context_ir(&self) -> bool {
        self.script_path("h3_context_ir.py").map(|p| p.exists()).unwrap_or(false)
    }

    fn supports_music3(&self) -> bool {
        self.script_path("music3_generate.py").map(|p| p.exists()).unwrap_or(false)
    }

    fn supports_bernini_video(&self) -> bool {
        self.script_path("bernini_generate.py")
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    fn generate_image(&self, params: ImageGenParams) -> InferenceResult<Vec<SdImage>> {
        self.generate_image_blocking(&params)
    }

    fn remove_background(&self, image: SdImage, model: &str) -> InferenceResult<Vec<SdImage>> {
        self.remove_background_blocking(&image, model)
    }

    fn refmod_extract(
        &self,
        image_paths: &[String],
        vae_dir: &str,
        name: &str,
        mode: &str,
        resolution: i64,
        pool: i64,
        identity: i64,
        concept_type: &str,
        description: &str,
    ) -> InferenceResult<String> {
        self.refmod_extract_blocking(image_paths, vae_dir, name, mode, resolution,
                                     pool, identity, concept_type, description)
    }

    fn refmod_decode(&self, mod_path: &str, vae_dir: &str) -> InferenceResult<SdImage> {
        self.refmod_decode_blocking(mod_path, vae_dir)
    }

    fn generate_3d_gaussian(
        &self,
        params: Gaussian3DParams,
    ) -> InferenceResult<Gaussian3DOutput> {
        self.generate_3d_gaussian_blocking(&params)
    }

    fn generate_bernini_video(
        &self,
        params: BerniniVideoParams,
    ) -> InferenceResult<BerniniVideoOutput> {
        if !self.supports_bernini_video() {
            return Err(InferenceError::BackendNotAvailable(
                "Bernini-R video generation requires bernini_generate.py (not found in script dir)".to_string(),
            ));
        }
        self.generate_bernini_video_blocking(&params)
    }

    fn generate_av(&self, params: H3Params) -> InferenceResult<SdVideo> {
        self.generate_h3_blocking(&params)
    }

    fn context_ir(&self, params: ContextIrParams) -> InferenceResult<H3Context> {
        self.context_ir_blocking(&params)
    }

    fn generate_music3(&self, params: Music3Params) -> InferenceResult<Music3Output> {
        self.generate_music3_blocking(&params)
    }

    fn generate_video(&self, _params: VideoGenParams) -> InferenceResult<SdVideo> {
        Err(InferenceError::UnsupportedOperation(
            "Video generation is not supported by the Python fallback backend".to_string(),
        ))
    }

    fn upscale(&self, _image: SdImage, _params: UpscaleParams) -> InferenceResult<SdImage> {
        Err(InferenceError::UnsupportedOperation(
            "Upscale is not supported by the Python fallback backend".to_string(),
        ))
    }
}

/// Composite backend: CLI/FFI first, Python HF fallback when the model is in
/// HF/diffusers format or the primary backend fails.
pub struct FallbackBackend {
    primary: Arc<dyn InferenceBackend>,
    python: PythonBackend,
}

impl std::fmt::Debug for FallbackBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FallbackBackend")
            .field("python", &self.python)
            .finish()
    }
}

impl FallbackBackend {
    pub fn new(primary: Arc<dyn InferenceBackend>, python: PythonBackend) -> Self {
        Self { primary, python }
    }

    /// Families whose HF/diffusers pipeline directory also ships a
    /// standalone component layout that sd.cpp can load directly:
    /// `<dir>/transformer/*.safetensors(.index.json)` + `<dir>/vae/...`.
    const SDCPP_PIPELINE_FAMILIES: &'static [&'static str] = &[
        "qwen_image_2.1",
        "qwen_image_edit",
        "boogu_image",
        "boogu_image_edit",
    ];

    fn models_base_dir() -> PathBuf {
        let base =
            std::env::var("COMFY_MODELS_DIR").unwrap_or_else(|_| "models".to_string());
        let p = Path::new(&base);
        if p.is_relative() {
            std::env::current_dir().unwrap_or_default().join(p)
        } else {
            p.to_path_buf()
        }
    }

    /// Locate a pipeline directory even if the loader produced a
    /// `<base>/checkpoints/<name>` style path while the directory actually
    /// lives at the models root.
    fn resolve_pipeline_dir(raw: &str) -> Option<PathBuf> {
        let p = Path::new(raw);
        let candidates = if p.is_dir() {
            vec![p.to_path_buf()]
        } else {
            let name = p.file_name()?;
            let base = Self::models_base_dir();
            vec![base.join(name), base.join("checkpoints").join(name)]
        };
        candidates
            .into_iter()
            .find(|c| c.is_dir() && c.join("model_index.json").exists())
    }

    fn first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
        paths.iter().find(|p| p.is_file()).cloned()
    }

    /// Best-effort search for the Qwen3-VL LLM encoder used by
    /// Qwen Image 2.1 / Boogu: prefer a flattened (Comfy-Org style)
    /// safetensors/GGUF file over the raw HF sharded directory.
    fn find_qwen3vl_encoder(with_vision: bool) -> Option<String> {
        let te_dir = Self::models_base_dir().join("text_encoders");
        let entries = std::fs::read_dir(&te_dir).ok()?;
        let mut files: Vec<String> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| {
                let n = n.to_lowercase();
                n.contains("qwen3vl") && (n.ends_with(".safetensors") || n.ends_with(".gguf"))
            })
            .collect();
        files.sort();
        let pick = if with_vision {
            // Extracted visual-only weights (keys unprefixed to `visual.*`,
            // matching sd.cpp's llm_vision loader).
            files
                .iter()
                .find(|n| n.contains("visual"))
                .cloned()
        } else {
            // Full encoder, excluding the vision-only extract.
            files
                .iter()
                .find(|n| !n.contains("visual"))
                .cloned()
        };
        pick.map(|n| te_dir.join(n).to_string_lossy().to_string())
    }

    /// Rewrite an sd.cpp-supported HF pipeline directory into standalone
    /// component paths (transformer shard index + pipeline-local VAE +
    /// Qwen3-VL LLM) so it runs on the primary backend instead of Python.
    fn rewrite_pipeline_for_sdcpp(params: ImageGenParams) -> ImageGenParams {
        let Some(raw) = params.model_config.model_path.clone() else {
            return params;
        };
        if Path::new(&raw).is_file() {
            return params;
        }
        let Some(dir) = Self::resolve_pipeline_dir(&raw) else {
            return params;
        };
        let Some(family) = crate::sdcpp_support::match_identifier(&dir.to_string_lossy()) else {
            return params;
        };
        if !Self::SDCPP_PIPELINE_FAMILIES.contains(&family.id.as_str()) {
            return params;
        }
        // sd.cpp cannot run QwenImageEditPlusPipeline (Edit-2511): its
        // transformer takes extra inputs and it wants a Qwen2.5-VL encoder
        // (this rewrite only knows Qwen3-VL). Keep those dirs on the Python
        // diffusers backend untouched.
        if let Ok(index) = std::fs::read_to_string(dir.join("model_index.json")) {
            if index.contains("EditPlus") {
                tracing::info!(
                    "pipeline dir '{}' is an Edit-Plus pipeline; leaving it \
                     on the Python diffusers backend",
                    dir.display()
                );
                return params;
            }
        }

        let diffusion = Self::first_existing(&[
            dir.join("transformer").join("diffusion_pytorch_model.safetensors.index.json"),
            dir.join("transformer").join("model.safetensors.index.json"),
            dir.join("transformer").join("diffusion_pytorch_model.safetensors"),
            dir.join("transformer").join("model.safetensors"),
        ]);
        let Some(diffusion) = diffusion else {
            tracing::warn!(
                "Pipeline dir '{}' matched family {} but contains no standalone \
                 transformer shard index; keeping original routing",
                dir.display(),
                family.id
            );
            return params;
        };

        let vae = Self::first_existing(&[
            dir.join("vae").join("diffusion_pytorch_model.safetensors"),
            dir.join("vae").join("model.safetensors"),
        ])
        .or_else(|| {
            std::fs::read_dir(dir.join("vae")).ok().and_then(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .find(|p| {
                        p.extension()
                            .map(|x| x == "safetensors")
                            .unwrap_or(false)
                    })
            })
        });

        let mut params = params;
        params.model_config.model_path = None;
        params.model_config.diffusion_model_path = Some(diffusion.to_string_lossy().to_string());
        if let Some(vae) = vae {
            // The component VAE shipped inside the pipeline directory is the
            // authoritative match (e.g. Qwen Image 2.1 VAE is NOT
            // interchangeable with the earlier Qwen Image VAE).
            params.model_config.vae_path = Some(vae.to_string_lossy().to_string());
        }
        if params.model_config.llm_path.is_none() {
            if let Some(llm) = Self::find_qwen3vl_encoder(false) {
                tracing::info!("Pipeline '{}': auto-selected LLM encoder '{}'", dir.display(), llm);
                params.model_config.llm_path = Some(llm);
            }
        }
        if params.model_config.llm_vision_path.is_none() && !params.ref_images.is_empty() {
            if let Some(vision) = Self::find_qwen3vl_encoder(true) {
                tracing::info!(
                    "Pipeline '{}': reference images present, auto-selected vision weights '{}'",
                    dir.display(),
                    vision
                );
                params.model_config.llm_vision_path = Some(vision);
            }
        }

        tracing::info!(
            "Pipeline dir '{}' matched sd.cpp family {} ({}); rewritten to native component paths",
            dir.display(),
            family.id,
            family.name
        );
        params
    }

    /// Bernini-R ships a custom (non-diffusers) pipeline layout that neither
    /// sd.cpp nor img_generate.py understand; it needs bernini_generate.py.
    fn supports_bernini(&self) -> bool {
        self.python
            .script_path("bernini_generate.py")
            .map(|p| p.exists())
            .unwrap_or(false)
    }

    fn route_to_python(params: &ImageGenParams) -> bool {
        match PythonBackend::pick_model_path(params) {
            Some(p) if is_diffusers_pipeline_dir(&p) => true,
            Some(p) => {
                // Weight files go to the primary (sd.cpp) backend. Log the
                // matched family so unsupported models are easy to spot.
                match crate::sdcpp_support::match_identifier(&p) {
                    Some(family) => tracing::info!(
                        "Model '{}' matched stable-diffusion.cpp supported family: {} ({:?})",
                        p, family.name, family.kind
                    ),
                    None => tracing::info!(
                        "Model '{}' is not in the known stable-diffusion.cpp support list; \
                         primary backend will be tried first anyway",
                        p
                    ),
                }
                false
            }
            None => false,
        }
    }
}

impl InferenceBackend for FallbackBackend {
    fn supports_image_generation(&self) -> bool {
        self.primary.supports_image_generation()
            || self.python.supports_image_generation()
            || self.supports_bernini()
    }

    fn supports_video_generation(&self) -> bool {
        self.primary.supports_video_generation()
    }

    fn supports_3d_generation(&self) -> bool {
        self.primary.supports_3d_generation() || self.python.supports_3d_generation()
    }

    fn supports_audio_video_generation(&self) -> bool {
        self.primary.supports_audio_video_generation()
            || self.python.supports_audio_video_generation()
    }

    fn supports_context_ir(&self) -> bool {
        self.primary.supports_context_ir() || self.python.supports_context_ir()
    }

    fn supports_music3(&self) -> bool {
        self.primary.supports_music3() || self.python.supports_music3()
    }

    fn supports_bernini_video(&self) -> bool {
        // Reuse the existing inherent gate so trait-object and internal
        // callers always observe the same answer.
        self.supports_bernini()
    }

    fn generate_image(&self, params: ImageGenParams) -> InferenceResult<Vec<SdImage>> {
        let params = Self::rewrite_pipeline_for_sdcpp(params);
        if let Some(path) = PythonBackend::pick_model_path(&params) {
            if PythonBackend::is_bernini_model_dir(&path) {
                if !self.supports_bernini() {
                    return Err(InferenceError::BackendNotAvailable(
                        "Bernini-R model selected but bernini_generate.py is unavailable".to_string(),
                    ));
                }
                tracing::info!(
                    "Bernini-R model directory detected; routing directly to Python bernini_generate.py"
                );
                return self.python.generate_bernini_blocking(&params);
            }
        }
        if Self::route_to_python(&params) {
            tracing::info!("Model is a HF/diffusers pipeline directory, routing directly to Python fallback");
            return self.python.generate_image(params);
        }

        match self.primary.generate_image(params.clone()) {
            Ok(images) => Ok(images),
            Err(primary_err) => {
                if !self.python.supports_image_generation() {
                    return Err(primary_err);
                }
                tracing::warn!(
                    "Primary image backend failed ({}); retrying with Python HF fallback",
                    primary_err
                );
                match self.python.generate_image(params) {
                    Ok(images) => Ok(images),
                    Err(py_err) => Err(InferenceError::GenerationFailed(format!(
                        "Primary backend error: {} | Python fallback error: {}",
                        primary_err, py_err
                    ))),
                }
            }
        }
    }

    fn generate_video(&self, params: VideoGenParams) -> InferenceResult<SdVideo> {
        self.primary.generate_video(params)
    }

    fn remove_background(&self, image: SdImage, model: &str) -> InferenceResult<Vec<SdImage>> {
        // Background removal runs exclusively through the rembg Python fallback.
        self.python.remove_background(image, model)
    }

    fn refmod_extract(
        &self,
        image_paths: &[String],
        vae_dir: &str,
        name: &str,
        mode: &str,
        resolution: i64,
        pool: i64,
        identity: i64,
        concept_type: &str,
        description: &str,
    ) -> InferenceResult<String> {
        self.python.refmod_extract(image_paths, vae_dir, name, mode, resolution,
                                   pool, identity, concept_type, description)
    }

    fn refmod_decode(&self, mod_path: &str, vae_dir: &str) -> InferenceResult<SdImage> {
        self.python.refmod_decode(mod_path, vae_dir)
    }

    fn upscale(&self, image: SdImage, params: UpscaleParams) -> InferenceResult<SdImage> {
        self.primary.upscale(image, params)
    }

    fn generate_3d_gaussian(
        &self,
        params: crate::params::Gaussian3DParams,
    ) -> InferenceResult<crate::params::Gaussian3DOutput> {
        // sd.cpp has no TripoSplat support; if the primary backend cannot do
        // 3D, route straight to the Python TripoSplat fallback.
        if !self.primary.supports_3d_generation() {
            if !self.python.supports_3d_generation() {
                return Err(InferenceError::BackendNotAvailable(
                    "3D Gaussian generation is unavailable (no primary backend, \
                     no Python triposplat_generate.py)"
                        .to_string(),
                ));
            }
            tracing::info!(
                "Primary backend does not support 3D Gaussian generation; \
                 routing to Python TripoSplat fallback"
            );
            return self.python.generate_3d_gaussian(params);
        }

        match self.primary.generate_3d_gaussian(params.clone()) {
            Ok(out) => Ok(out),
            Err(primary_err) => {
                if !self.python.supports_3d_generation() {
                    return Err(primary_err);
                }
                tracing::warn!(
                    "Primary 3D backend failed ({}); retrying with Python TripoSplat fallback",
                    primary_err
                );
                match self.python.generate_3d_gaussian(params) {
                    Ok(out) => Ok(out),
                    Err(py_err) => Err(InferenceError::GenerationFailed(format!(
                        "Primary backend error: {} | Python TripoSplat fallback error: {}",
                        primary_err, py_err
                    ))),
                }
            }
        }
    }

    fn generate_bernini_video(
        &self,
        params: crate::params::BerniniVideoParams,
    ) -> InferenceResult<crate::params::BerniniVideoOutput> {
        // Bernini-R video is Python-only (sd.cpp has no Bernini support).
        // Capability gating runs first; the model-directory shape check lives
        // in generate_bernini_video_blocking (shared with PythonBackend) so
        // the rule is enforced on every code path.
        if !self.supports_bernini() {
            return Err(InferenceError::BackendNotAvailable(
                "Bernini-R video generation requires bernini_generate.py (not found in script dir)".to_string(),
            ));
        }
        tracing::info!(
            "Bernini-R video task ({} frames, source: {}) routing to Python bernini_generate.py",
            params.num_frames,
            params.input_video_path.as_deref().unwrap_or("none (t2v)")
        );
        self.python.generate_bernini_video_blocking(&params)
    }

    fn generate_av(&self, params: crate::params::H3Params) -> InferenceResult<SdVideo> {
        // MiniMax-H3 modular repositories only run through the Python
        // (diffusers modular pipeline / hosted SGLang) path; sd.cpp cannot
        // load them yet.
        let is_h3 = params
            .model_path
            .as_deref()
            .map(PythonBackend::is_minimax_h3_dir)
            .unwrap_or(false);
        if is_h3 {
            if !self.python.supports_audio_video_generation() {
                return Err(InferenceError::BackendNotAvailable(
                    "MiniMax-H3 selected but h3_generate.py is unavailable".to_string(),
                ));
            }
            return self.python.generate_h3_blocking(&params);
        }
        self.primary.generate_av(params)
    }

    fn context_ir(
        &self,
        params: crate::params::ContextIrParams,
    ) -> InferenceResult<crate::params::H3Context> {
        // Context-IR is served by the hosted MiniMax API / local template
        // script; the primary backend has no implementation.
        if self.python.supports_context_ir() {
            return self.python.context_ir_blocking(&params);
        }
        self.primary.context_ir(params)
    }

    fn generate_music3(
        &self,
        params: crate::params::Music3Params,
    ) -> InferenceResult<crate::params::Music3Output> {
        let is_music3 = params
            .model_path
            .as_deref()
            .map(PythonBackend::is_music3_dir)
            .unwrap_or(false);
        if is_music3 || !self.primary.supports_music3() {
            if !self.python.supports_music3() {
                return Err(InferenceError::BackendNotAvailable(
                    "MiniMax-Music3 selected but music3_generate.py is unavailable".to_string(),
                ));
            }
            return self.python.generate_music3_blocking(&params);
        }
        self.primary.generate_music3(params)
    }

    fn decode_video_latent(
        &self,
        latent: &serde_json::Value,
        params: &VideoGenParams,
    ) -> InferenceResult<SdVideo> {
        self.primary.decode_video_latent(latent, params)
    }
}

#[cfg(test)]
mod bernini_video_tests {
    use super::*;
    use crate::params::ModelConfig;

    const DEFAULT_MODEL: &str = "/home/acproject/usb/comfyui/models/Bernini-R-1.3B-Diffusers";

    fn backend() -> Option<PythonBackend> {
        let model = std::env::var("COMFY_BERNINI_TEST_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        if !Path::new(&model).exists() {
            eprintln!("skipping: Bernini model directory not found: {model}");
            return None;
        }
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        Some(PythonBackend::new(PythonInferConfig::default(), Some(&workspace)))
    }

    /// GPU smoke: Rust command assembly -> bernini_generate.py t2v -> mp4.
    #[test]
    #[ignore = "requires CUDA GPU, the 27GB Bernini-R weights and venv-cu128"]
    fn bernini_t2v_smoke() {
        let Some(backend) = backend() else { return };
        let model = std::env::var("COMFY_BERNINI_TEST_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        let out = temp_dir_path().join("rust_bernini_t2v_smoke.mp4");
        let params = BerniniVideoParams::new(
            ModelConfig::new().with_model(model),
            "A cute corgi running across a sunny grass field, cinematic.",
        )
        .with_output_path(out.to_string_lossy().to_string())
        .with_num_frames(33)
        .with_fps(16)
        .with_dimensions(512, 320)
        .with_max_image_size(512)
        .with_steps(20)
        .with_seed(42);

        let result = backend.generate_bernini_video_blocking(&params).expect("t2v ok");
        assert!(Path::new(&result.output_file).exists(), "mp4 missing");
        assert_eq!(result.task, "t2v");
        assert_eq!(result.guidance_mode, "t2v_apg");
        assert_eq!(result.num_frames, 33);
        assert!(result.output_file.ends_with(".mp4"));
    }

    /// GPU smoke: v2v editing through the Rust -> Python CLI path.
    #[test]
    #[ignore = "requires CUDA GPU, the 27GB Bernini-R weights and venv-cu128"]
    fn bernini_v2v_smoke() {
        let Some(backend) = backend() else { return };
        let model = std::env::var("COMFY_BERNINI_TEST_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../py/flash_attn_v100/Bernini/assets/testcases/v2v/source_case1.mp4");
        if !source.exists() {
            eprintln!("skipping: v2v source missing: {}", source.display());
            return;
        }
        let out = temp_dir_path().join("rust_bernini_v2v_smoke.mp4");
        let params = BerniniVideoParams::new(
            ModelConfig::new().with_model(model),
            "Add a small snowman on the right side of the snowy path.",
        )
        .with_input_video(source.to_string_lossy().to_string())
        .with_output_path(out.to_string_lossy().to_string())
        .with_num_frames(9)
        .with_fps(16)
        .with_max_image_size(320)
        .with_steps(10)
        .with_seed(42);

        let result = backend.generate_bernini_video_blocking(&params).expect("v2v ok");
        assert!(Path::new(&result.output_file).exists(), "mp4 missing");
        assert_eq!(result.task, "v2v");
        assert_eq!(result.guidance_mode, "v2v_apg");
        assert_eq!(result.num_frames, 9);
    }

    fn temp_dir_path() -> PathBuf {
        let dir = std::env::temp_dir().join("comfyui-rust");
        std::fs::create_dir_all(&dir).ok();
        dir
    }

    fn test_backend() -> PythonBackend {
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        PythonBackend::new(PythonInferConfig::default(), Some(&workspace))
    }

    /// Scenario 1: a missing model path is reported before any other check.
    #[test]
    fn bernini_video_rejects_nonexistent_model_path() {
        let backend = test_backend();
        let params = BerniniVideoParams::new(
            ModelConfig::new().with_model("/no/such/path/Bernini-R-1.3B-Diffusers".to_string()),
            "a cat",
        );
        let err = backend.generate_bernini_video_blocking(&params).unwrap_err();
        match err {
            InferenceError::InvalidParameter(msg) => {
                assert!(
                    msg.contains("does not exist"),
                    "expected 'does not exist', got: {msg}"
                );
            }
            other => panic!("expected InvalidParameter, got {other:?}"),
        }
    }

    /// Scenario 1 (priority): path-not-exist wins over the Bernini shape rule
    /// even when the name looks like a Bernini directory.
    #[test]
    fn bernini_video_missing_path_outranks_shape_check() {
        let backend = test_backend();
        let params = BerniniVideoParams::new(
            ModelConfig::new().with_model("/tmp/definitely/missing/Bernini-R".to_string()),
            "a cat",
        );
        let err = backend.generate_bernini_video_blocking(&params).unwrap_err();
        match err {
            InferenceError::InvalidParameter(msg) => {
                assert!(
                    msg.contains("does not exist"),
                    "missing path should report 'does not exist' first, got: {msg}"
                );
                assert!(
                    !msg.contains("not a Bernini-R model directory"),
                    "shape rule must not run before existence check, got: {msg}"
                );
            }
            other => panic!("expected InvalidParameter, got {other:?}"),
        }
    }

    /// Scenario 2: an existing directory that is not a Bernini-R layout fails
    /// the shape check fast, without spawning Python.
    #[test]
    fn bernini_video_rejects_non_bernini_dir() {
        let backend = test_backend();
        // /tmp exists but its name does not contain "bernini".
        let params = BerniniVideoParams::new(
            ModelConfig::new().with_model(std::env::temp_dir().to_string_lossy().to_string()),
            "a cat",
        );
        let err = backend.generate_bernini_video_blocking(&params).unwrap_err();
        match err {
            InferenceError::InvalidParameter(msg) => {
                assert!(
                    msg.contains("not a Bernini-R model directory"),
                    "expected shape rejection, got: {msg}"
                );
            }
            other => panic!("expected InvalidParameter, got {other:?}"),
        }
    }

    /// Scenario 3: the shape rule itself accepts a real self-contained
    /// Bernini-R directory. End-to-end generation is covered by the GPU
    /// smoke tests above; here we only assert the directory passes the gate.
    #[test]
    fn is_bernini_model_dir_accepts_real_bernini_layout() {
        let model = std::env::var("COMFY_BERNINI_TEST_MODEL")
            .unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        if !Path::new(&model).exists() {
            eprintln!("skipping: Bernini model directory not found: {model}");
            return;
        }
        assert!(
            PythonBackend::is_bernini_model_dir(&model),
            "real Bernini dir should pass is_bernini_model_dir: {model}"
        );
    }

    /// is_bernini_model_dir negatives: empty / nonexistent / wrong name.
    #[test]
    fn is_bernini_model_dir_rejects_non_bernini() {
        assert!(!PythonBackend::is_bernini_model_dir(""));
        assert!(!PythonBackend::is_bernini_model_dir("/no/such/bernini"));
        // Real dir but name lacks "bernini".
        assert!(!PythonBackend::is_bernini_model_dir(
            &std::env::temp_dir().to_string_lossy()
        ));
    }
}

#[cfg(test)]
mod minimax_tests {
    use super::*;

    const DEFAULT_H3_MODEL: &str = "/home/acproject/usb/comfyui/models/MiniMax-H3";
    const DEFAULT_MUSIC3_MODEL: &str = "/home/acproject/usb/comfyui/models/MiniMax-Music3";

    fn fallback_backend() -> Option<PythonBackend> {
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let backend = PythonBackend::new(PythonInferConfig::default(), Some(&workspace));
        let dir = backend.script_path("h3_context_ir.py").ok()?;
        if !dir.exists() {
            eprintln!("skipping: comfy_fallback scripts not found");
            return None;
        }
        Some(backend)
    }

    fn h3_model() -> Option<String> {
        let m = std::env::var("COMFY_H3_TEST_MODEL").unwrap_or_else(|_| DEFAULT_H3_MODEL.to_string());
        Path::new(&m).exists().then_some(m)
    }

    fn music3_model() -> Option<String> {
        let m = std::env::var("COMFY_MUSIC3_TEST_MODEL")
            .unwrap_or_else(|_| DEFAULT_MUSIC3_MODEL.to_string());
        Path::new(&m).exists().then_some(m)
    }

    #[test]
    fn detects_minimax_modular_dirs() {
        assert!(PythonBackend::is_minimax_h3_dir(DEFAULT_H3_MODEL) || !Path::new(DEFAULT_H3_MODEL).exists());
        assert!(PythonBackend::is_music3_dir(DEFAULT_MUSIC3_MODEL) || !Path::new(DEFAULT_MUSIC3_MODEL).exists());
        assert!(!PythonBackend::is_minimax_h3_dir(""));
        assert!(!PythonBackend::is_music3_dir("/nonexistent/path"));
    }

    /// Fast, GPU-free path: Context-IR local-template fallback through the
    /// Rust -> Python command boundary (runs offline unless MINIMAX_API_KEY set).
    #[test]
    fn context_ir_local_template_through_backend() {
        let Some(backend) = fallback_backend() else { return };
        let params = ContextIrParams::from_text(
            "A corgi running on the beach at sunset, slow tracking shot, cinematic",
        )
        .with_bgm(true);
        let ctx = backend.context_ir_blocking(&params).expect("context_ir ok");
        assert!(!ctx.subject.is_empty(), "subject should be populated");
        let prompt = ctx.build_positive_prompt();
        assert!(prompt.contains("corgi"));
    }

    /// GPU smoke: H3 t2va -> mp4 with stereo audio.
    #[test]
    #[ignore = "requires CUDA GPU, the 26GB MiniMax-H3 weights and venv-cu128"]
    fn minimax_h3_t2va_smoke() {
        let Some(backend) = fallback_backend() else { return };
        let Some(model) = h3_model() else {
            eprintln!("skipping: MiniMax-H3 model directory not found");
            return;
        };
        let params = H3Params::new(
            "A red panda eating a bamboo leaf in a misty bamboo forest, cinematic.",
        )
        .with_model_path(model)
        .with_steps(10)
        .with_num_frames(123)
        .with_seed(42);
        let video = backend.generate_h3_blocking(&params).expect("h3 t2va ok");
        assert!(!video.frames.is_empty(), "decoded frames expected");
        assert!(video.audio.is_some(), "stereo audio track expected");
    }

    /// GPU smoke: Music3 lyrics+caption -> 32kHz stereo wav.
    #[test]
    #[ignore = "requires CUDA GPU, the 10GB MiniMax-Music3 weights and venv-cu128"]
    fn minimax_music3_smoke() {
        let Some(backend) = fallback_backend() else { return };
        let Some(model) = music3_model() else {
            eprintln!("skipping: MiniMax-Music3 model directory not found");
            return;
        };
        let out = std::env::temp_dir()
            .join("comfyui-rust")
            .join("rust_music3_smoke.wav");
        let params = Music3Params::new(
            "Instrumental lo-fi hip hop, warm electric piano, laid-back drums, 75 bpm",
        )
        .with_model_path(model)
        .with_duration(5.0)
        .with_seed(0)
        .with_output_path(out.to_string_lossy().to_string());
        let result = backend.generate_music3_blocking(&params).expect("music3 ok");
        assert!(Path::new(&result.output_file).exists(), "wav missing");
        assert_eq!(result.sample_rate, 32000);
        assert!(result.duration_sec >= 3.0);
    }
}

#[cfg(test)]
#[cfg(unix)]
mod venv_tests {
    use super::*;
    use std::path::PathBuf;

    /// The repo venv (healed or intact) must pass the usability probe.
    #[test]
    fn ensure_venv_python_accepts_repo_venv() {
        let venv_py = PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../py/flash_attn_v100/venv-cu128/bin/python"
        ));
        if !venv_py.exists() {
            eprintln!("skipping: repo venv-cu128 not found");
            return;
        }
        assert!(ensure_venv_python(&venv_py));
    }

    /// A venv whose `bin/python3 -> /usr/bin/python3` link was broken by a
    /// system python upgrade must be self-healed to the versioned interpreter
    /// matching `lib/python3.<minor>`.
    #[test]
    fn heals_broken_venv_python_link() {
        // Skip unless the system python3 was upgraded past 3.12 (otherwise
        // the fabricated link below is not actually broken).
        let sys3 = std::fs::canonicalize("/usr/bin/python3").unwrap();
        let sys312 = std::fs::canonicalize("/usr/bin/python3.12")
            .expect("test requires /usr/bin/python3.12");
        if sys3 == sys312 {
            eprintln!("skipping: system python3 still resolves to 3.12");
            return;
        }

        let root = std::env::temp_dir().join(format!("comfy-venv-heal-{}", std::process::id()));
        let bin = root.join("bin");
        let site = root.join("lib").join("python3.12").join("site-packages");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&site).unwrap();
        std::fs::write(
            root.join("pyvenv.cfg"),
            "home = /usr/bin\ninclude-system-site-packages = false\nversion = 3.12.0\n",
        )
        .unwrap();
        std::os::unix::fs::symlink("python3", bin.join("python")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/python3", bin.join("python3")).unwrap();

        let venv_py = bin.join("python");
        assert!(ensure_venv_python(&venv_py), "self-heal should succeed");

        // bin/python3 must now point at the versioned interpreter ...
        let target = std::fs::read_link(bin.join("python3")).unwrap();
        assert_eq!(target, PathBuf::from("/usr/bin/python3.12"));
        // ... and the healed interpreter must resolve into the fabricated venv.
        assert!(venv_prefix_ok(&venv_py));

        let _ = std::fs::remove_dir_all(&root);
    }
}
