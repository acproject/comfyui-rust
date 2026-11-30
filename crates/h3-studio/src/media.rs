//! In-app media playback primitives for the reference-material viewer.
//!
//! Design constraints (see investigation): egui 0.31 has no native video/audio
//! widget, and the build environment lacks complete ffmpeg *dev headers*
//! (so ffmpeg-sys / ffmpeg-the-third fail to compile). We therefore use:
//!   - `symphonia` (pure Rust) to decode audio to PCM,
//!   - `cpal` (pure Rust, links the present system ALSA) to play it,
//!   - the `ffmpeg` / `ffprobe` **binaries** (subprocess) to probe + decode
//!     video frames to a raw RGBA pipe, paced in real time with `-re`.
//! No ffmpeg crate is linked at build time; only the binary is required at
//! runtime (which the generation backend also depends on). If ffmpeg is
//! unavailable, the viewer falls back to opening the file in the OS player.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// ffmpeg / ffprobe binary discovery
// ---------------------------------------------------------------------------
//
// We cannot `which` the binary: on this machine `/usr/local/bin/ffmpeg`
// exists but fails to load (`libx264.so.164` missing), while `/usr/bin/ffmpeg`
// (the distro build) works. So candidates are *capability-verified* — the
// same strategy `comfy-inference` uses (`FULL_FFMPEG_CANDIDATES`).

static FFMPEG_PATH: OnceLock<Option<String>> = OnceLock::new();
static FFPROBE_PATH: OnceLock<Option<String>> = OnceLock::new();

/// Distro build first; a stripped `/usr/local/bin` build can exist yet fail.
const FFMPEG_CANDIDATES: &[&str] = &["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/bin/ffmpeg"];
const FFPROBE_CANDIDATES: &[&str] =
    &["/usr/bin/ffprobe", "/usr/local/bin/ffprobe", "/bin/ffprobe"];

fn binary_runs(path: &str, probe: &[&str]) -> bool {
    Command::new(path)
        .args(probe)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// True when the build advertises the `rawvideo` demuxer — our proxy for
/// "runs AND can pipe decoded frames".
fn ffmpeg_reports_rawvideo(path: &str) -> bool {
    Command::new(path)
        .arg("-demuxers")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("rawvideo"))
        .unwrap_or(false)
}

/// Resolve a working ffmpeg (runs + reports `rawvideo`), else a PATH one.
pub fn ffmpeg_path() -> Option<&'static str> {
    let resolved = FFMPEG_PATH.get_or_init(|| {
        for c in FFMPEG_CANDIDATES {
            if ffmpeg_reports_rawvideo(c) {
                return Some((*c).to_string());
            }
        }
        if ffmpeg_reports_rawvideo("ffmpeg") {
            return Some("ffmpeg".to_string());
        }
        None
    });
    resolved.as_deref()
}

/// Resolve a working ffprobe (`-version` must succeed), else a PATH one.
pub fn ffprobe_path() -> Option<&'static str> {
    let resolved = FFPROBE_PATH.get_or_init(|| {
        for c in FFPROBE_CANDIDATES {
            if binary_runs(c, &["-version"]) {
                return Some((*c).to_string());
            }
        }
        if binary_runs("ffprobe", &["-version"]) {
            return Some("ffprobe".to_string());
        }
        None
    });
    resolved.as_deref()
}

/// Convenience: is a capable ffmpeg available?
pub fn has_ffmpeg() -> bool {
    ffmpeg_path().is_some()
}

// ---------------------------------------------------------------------------
// Media kind detection
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Unknown,
}

pub fn kind_from_name(name: &str) -> MediaKind {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" => MediaKind::Image,
        "mp4" | "webm" | "mov" | "avi" | "mkv" | "m4v" | "mpg" | "mpeg" | "wmv" | "flv" => {
            MediaKind::Video
        }
        "wav" | "mp3" | "flac" | "ogg" | "oga" | "aac" | "m4a" | "wma" | "aiff" | "opus" => {
            MediaKind::Audio
        }
        _ => MediaKind::Unknown,
    }
}

/// Which server endpoint a viewer item is fetched from.
#[derive(Clone, Debug)]
pub enum ViewerSource {
    /// An input-image filename (`/view_input?filename=...`).
    Input(String),
    /// An asset's server-relative path (`/view_asset?path=...`).
    Asset(String),
    /// A generated output filename (`/view?filename=...`).
    Output(String),
}

/// Result of building a player off the UI thread (keeps the render loop
/// responsive while symphonia/ffprobe do their work).
pub enum PlayerInit {
    Audio(AudioPlayer),
    Video(VideoPlayer),
    None,
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}_{}", std::process::id(), nanos)
}

/// A temp path that preserves the source extension (ffmpeg probes by extension).
pub fn temp_path_for(name: &str) -> PathBuf {
    let ext = name.rsplit('.').next().unwrap_or("bin");
    std::env::temp_dir().join(format!("h3viewer_{}.{}", unique_suffix(), ext))
}

/// Open a file in the OS default player (fallback when in-app playback fails).
pub fn open_path_externally(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd").args(["/c", "start", "", path]).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(path).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // xdg-open respects the user's default media app.
        Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

fn parse_fraction(s: &str) -> f64 {
    let s = s.trim();
    if let Some((a, b)) = s.split_once('/') {
        let num: f64 = a.parse().unwrap_or(0.0);
        let den: f64 = b.parse().unwrap_or(1.0);
        if den.abs() < f64::EPSILON {
            return 0.0;
        }
        return num / den;
    }
    s.parse().unwrap_or(30.0)
}

// ---------------------------------------------------------------------------
// Audio: symphonia decode → cpal playback
// ---------------------------------------------------------------------------

struct PcmAudio {
    samples: Vec<f32>,
    sample_rate: u32,
    channels: u16,
}

fn decode_audio(bytes: &[u8]) -> Result<PcmAudio, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let cursor = std::io::Cursor::new(bytes.to_vec());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "no audio track".to_string())?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or_else(|| "no sample rate".to_string())?;
    let channels = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .ok_or_else(|| "no channel count".to_string())?;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;

    let mut samples: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break, // EOF or decode end
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let cap = decoded.capacity() as u64;
                let mut sb = SampleBuffer::<f32>::new(cap, spec);
                sb.copy_interleaved_ref(decoded);
                samples.extend_from_slice(sb.samples());
            }
            Err(_) => break,
        }
    }
    if samples.is_empty() {
        return Err("decoded audio is empty".to_string());
    }
    Ok(PcmAudio { samples, sample_rate, channels })
}

/// Convert any channel count to interleaved stereo (duplicate mono, drop extras).
fn to_stereo(input: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels as usize;
    if ch == 0 {
        return Vec::new();
    }
    if ch == 2 {
        return input.to_vec();
    }
    let frames = input.len() / ch;
    let mut out = Vec::with_capacity(frames * 2);
    for f in 0..frames {
        let l = input[f * ch];
        let r = if ch > 1 { input[f * ch + 1] } else { l };
        out.push(l);
        out.push(r);
    }
    out
}

/// Trivial linear resampler for interleaved stereo.
fn resample_linear(input: &[f32], in_rate: u32, out_rate: u32) -> Vec<f32> {
    if out_rate == 0 || in_rate == out_rate {
        return input.to_vec();
    }
    let in_frames = input.len() / 2;
    let out_frames =
        ((in_frames as u64) * (out_rate as u64) / (in_rate as u64).max(1)) as usize;
    let mut out = Vec::with_capacity(out_frames * 2);
    for i in 0..out_frames {
        let src = i as f64 * in_rate as f64 / out_rate as f64;
        let i0 = src.floor() as usize;
        let i1 = (i0 + 1).min(in_frames.saturating_sub(1));
        let frac = (src - i0 as f64) as f32;
        for c in 0..2 {
            let a = input.get(i0 * 2 + c).copied().unwrap_or(0.0);
            let b = input.get(i1 * 2 + c).copied().unwrap_or(a);
            out.push(a + (b - a) * frac);
        }
    }
    out
}

struct Shared {
    samples: Arc<Vec<f32>>, // interleaved stereo @ device_rate
    pos: Arc<AtomicU64>,    // frame cursor
    playing: Arc<AtomicBool>,
    total: u64,
    device_ch: usize,
}

fn write_frames(sh: &Shared, data: &mut [f32]) {
    if !sh.playing.load(Ordering::Relaxed) {
        for s in data.iter_mut() {
            *s = 0.0;
        }
        return;
    }
    let ch = sh.device_ch.max(1);
    let n = data.len() / ch;
    let mut cur = sh.pos.load(Ordering::Relaxed);
    let total = sh.total;
    for f in 0..n {
        if cur >= total {
            for c in 0..ch {
                data[f * ch + c] = 0.0;
            }
            continue;
        }
        for c in 0..ch {
            data[f * ch + c] = if c < 2 {
                sh.samples[(cur as usize) * 2 + c]
            } else {
                0.0
            };
        }
        cur += 1;
    }
    sh.pos.store(cur.min(total), Ordering::Relaxed);
    if cur >= total {
        sh.playing.store(false, Ordering::Relaxed);
    }
}

pub struct AudioPlayer {
    _stream: cpal::Stream,
    samples: Arc<Vec<f32>>,
    pos: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    device_rate: u32,
    total_frames: u64,
}

impl AudioPlayer {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::{SampleFormat, StreamConfig};

        let pcm = decode_audio(bytes)?;
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default audio output device".to_string())?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("audio config: {e:?}"))?;
        let device_rate = supported.sample_rate().0;
        let device_ch = supported.channels() as usize;
        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.into();

        let stereo = to_stereo(&pcm.samples, pcm.channels);
        let resampled = resample_linear(&stereo, pcm.sample_rate, device_rate);
        let total_frames = (resampled.len() / 2) as u64;
        let samples = Arc::new(resampled);
        let pos = Arc::new(AtomicU64::new(0));
        let playing = Arc::new(AtomicBool::new(false));

        let sh = Shared {
            samples: samples.clone(),
            pos: pos.clone(),
            playing: playing.clone(),
            total: total_frames,
            device_ch,
        };

        let err = |e: cpal::StreamError| eprintln!("[h3 audio] {}", e);
        let stream = match sample_format {
            SampleFormat::F32 => {
                let s = sh.clone();
                device.build_output_stream(
                    &config,
                    move |d: &mut [f32], _| write_frames(&s, d),
                    err,
                    None,
                )
            }
            SampleFormat::I16 => {
                let s = sh.clone();
                device.build_output_stream(
                    &config,
                    move |d: &mut [i16], _| {
                        let mut tmp = vec![0.0f32; d.len()];
                        write_frames(&s, &mut tmp);
                        for (o, &v) in d.iter_mut().zip(tmp.iter()) {
                            *o = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                        }
                    },
                    err,
                    None,
                )
            }
            SampleFormat::U16 => {
                let s = sh.clone();
                device.build_output_stream(
                    &config,
                    move |d: &mut [u16], _| {
                        let mut tmp = vec![0.0f32; d.len()];
                        write_frames(&s, &mut tmp);
                        for (o, &v) in d.iter_mut().zip(tmp.iter()) {
                            *o = ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * 65535.0) as u16;
                        }
                    },
                    err,
                    None,
                )
            }
            other => return Err(format!("unsupported sample format: {:?}", other)),
        }
        .map_err(|e| format!("build audio stream: {e:?}"))?;
        stream.play().map_err(|e| format!("play stream: {e:?}"))?;

        Ok(AudioPlayer {
            _stream: stream,
            samples,
            pos,
            playing,
            device_rate,
            total_frames,
        })
    }

    pub fn play(&self) {
        // Loop back to start if already at the end.
        if self.pos.load(Ordering::Relaxed) >= self.total_frames {
            self.pos.store(0, Ordering::Relaxed);
        }
        self.playing.store(true, Ordering::Relaxed);
    }
    pub fn pause(&self) {
        self.playing.store(false, Ordering::Relaxed);
    }
    pub fn toggle(&self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
    pub fn position(&self) -> f64 {
        self.pos.load(Ordering::Relaxed) as f64 / self.device_rate as f64
    }
    pub fn duration(&self) -> f64 {
        self.total_frames as f64 / self.device_rate as f64
    }
    pub fn seek(&self, t: f64) {
        let frame = (t.clamp(0.0, self.duration()) * self.device_rate as f64) as u64;
        self.pos.store(frame.min(self.total_frames), Ordering::Relaxed);
    }
    /// Stereo interleaved samples (at device rate) — used for the waveform.
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
}

// Shared impls needed by the closures above.
impl Clone for Shared {
    fn clone(&self) -> Self {
        Shared {
            samples: self.samples.clone(),
            pos: self.pos.clone(),
            playing: self.playing.clone(),
            total: self.total,
            device_ch: self.device_ch,
        }
    }
}

// ---------------------------------------------------------------------------
// Video: ffprobe + ffmpeg -re rawvideo pipe → RGBA frames; audio via AudioPlayer
// ---------------------------------------------------------------------------

pub struct RgbaFrame {
    pub idx: u64,
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

pub struct VideoPlayer {
    width: usize,
    height: usize,
    pub fps: f64,
    pub duration: f64,

    latest: Arc<Mutex<Option<(u64, Vec<u8>)>>>,
    child: Option<Child>,
    kill: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Set by the decode thread if ffmpeg exits before producing any frame
    /// (broken binary, unsupported codec, …). Drained by the viewer so it can
    /// surface the reason instead of hanging on "Loading…".
    decode_err: Arc<Mutex<Option<String>>>,

    playing: bool,
    play_started: Option<Instant>,
    base_pos: f64,

    audio: Option<AudioPlayer>,
    temp_media: Option<PathBuf>,
    temp_wav: Option<PathBuf>,
}

struct ProbeInfo {
    width: usize,
    height: usize,
    fps: f64,
    duration: f64,
    has_audio: bool,
}

fn probe(path: &std::path::Path) -> Result<ProbeInfo, String> {
    let ffprobe = ffprobe_path().ok_or_else(|| "ffprobe not found".to_string())?;
    let out = Command::new(ffprobe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_streams",
            "-show_format",
            "-i",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    if !out.status.success() {
        return Err("ffprobe failed".to_string());
    }
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe parse: {e}"))?;
    let streams = v.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let mut video: Option<&serde_json::Value> = None;
    let mut has_audio = false;
    for s in &streams {
        match s.get("codec_type").and_then(|t| t.as_str()) {
            Some("video") if video.is_none() => video = Some(s),
            Some("audio") => has_audio = true,
            _ => {}
        }
    }
    let video = video.ok_or_else(|| "no video stream".to_string())?;
    let width = video
        .get("width")
        .and_then(|x| x.as_u64())
        .ok_or_else(|| "no width".to_string())? as usize;
    let height = video
        .get("height")
        .and_then(|x| x.as_u64())
        .ok_or_else(|| "no height".to_string())? as usize;
    let fps = parse_fraction(
        video
            .get("r_frame_rate")
            .and_then(|x| x.as_str())
            .unwrap_or("30/1"),
    );
    let duration = v
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    Ok(ProbeInfo { width, height, fps, duration, has_audio })
}

impl VideoPlayer {
    pub fn from_bytes(bytes: &[u8], name: &str) -> Result<Self, String> {
        let media = temp_path_for(name);
        std::fs::write(&media, bytes).map_err(|e| e.to_string())?;
        let info = probe(&media)?;

        let mut temp_wav = None;
        let mut audio = None;
        if info.has_audio {
            if let Some(ff) = ffmpeg_path() {
                let wav = std::env::temp_dir().join(format!("h3viewer_audio_{}.wav", unique_suffix()));
                let status = Command::new(ff)
                    .args(["-y", "-nostdin", "-vn", "-ac", "2", "-ar", "44100", "-i"])
                    .arg(&media)
                    .arg(&wav)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                if status.map(|s| s.success()).unwrap_or(false) {
                    if let Ok(wav_bytes) = std::fs::read(&wav) {
                        if let Ok(player) = AudioPlayer::from_bytes(&wav_bytes) {
                            audio = Some(player);
                            temp_wav = Some(wav);
                        }
                    }
                }
            }
        }

        Ok(VideoPlayer {
            width: info.width,
            height: info.height,
            fps: info.fps,
            duration: info.duration,
            latest: Arc::new(Mutex::new(None)),
            child: None,
            kill: Arc::new(AtomicBool::new(false)),
            thread: None,
            decode_err: Arc::new(Mutex::new(None)),
            playing: false,
            play_started: None,
            base_pos: 0.0,
            audio,
            temp_media: Some(media),
            temp_wav,
        })
    }

    fn stop_decode(&mut self) {
        self.kill.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.kill.store(false, Ordering::Relaxed);
    }

    fn start_decode(&mut self, from: f64) {
        let media = match self.temp_media.clone() {
            Some(p) => p,
            None => return,
        };
        let ffmpeg = match ffmpeg_path() {
            Some(p) => p,
            None => {
                self.set_decode_err("ffmpeg not found");
                return;
            }
        };
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-nostdin", "-ss"])
            .arg(format!("{}", from))
            .arg("-re")
            .arg("-i")
            .arg(&media)
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-an", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.set_decode_err(format!("ffmpeg spawn failed: {}", e));
                return;
            }
        };
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                self.set_decode_err("ffmpeg stdout unavailable");
                return;
            }
        };
        // Drain stderr off-thread so a chatty ffmpeg cannot block on a full pipe.
        let stderr = child.stderr.take();
        let err_handle = stderr.map(|mut e| {
            std::thread::spawn(move || {
                let mut s = String::new();
                let _ = e.read_to_string(&mut s);
                s
            })
        });
        self.child = Some(child);
        let frame_size = self.width * self.height * 4;
        let latest = self.latest.clone();
        let kill = self.kill.clone();
        let decode_err = self.decode_err.clone();
        self.thread = Some(std::thread::spawn(move || {
            let mut reader = stdout;
            let mut buf = vec![0u8; frame_size];
            let mut idx = 0u64;
            while !kill.load(Ordering::Relaxed) {
                if reader.read_exact(&mut buf).is_ok() {
                    let mut g = latest.lock().unwrap();
                    *g = Some((idx, buf.clone()));
                    idx += 1;
                } else {
                    break;
                }
            }
            // If ffmpeg exited before emitting a single frame, surface why.
            if idx == 0 && !kill.load(Ordering::Relaxed) {
                let msg = err_handle
                    .and_then(|h| h.join().ok())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| {
                        s.lines()
                            .rev()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or(&s)
                            .trim()
                            .to_string()
                    })
                    .unwrap_or_else(|| "ffmpeg produced no frames".to_string());
                if let Ok(mut g) = decode_err.lock() {
                    *g = Some(msg);
                }
            }
        }));
    }

    pub fn play(&mut self) {
        if self.playing {
            return;
        }
        if self.base_pos >= self.duration && self.duration > 0.0 {
            self.base_pos = 0.0;
        }
        if self.base_pos < 0.0 {
            self.base_pos = 0.0;
        }
        self.start_decode(self.base_pos);
        if let Some(a) = &self.audio {
            a.seek(self.base_pos);
            a.play();
        }
        self.play_started = Some(Instant::now());
        self.playing = true;
    }

    pub fn pause(&mut self) {
        if !self.playing {
            return;
        }
        self.base_pos = self.position();
        self.stop_decode();
        if let Some(a) = &self.audio {
            a.pause();
        }
        self.playing = false;
        self.play_started = None;
    }

    pub fn toggle(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn position(&self) -> f64 {
        if self.playing {
            if let Some(t) = self.play_started {
                return (self.base_pos + t.elapsed().as_secs_f64()).min(self.duration);
            }
        }
        self.base_pos
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn seek(&mut self, t: f64) {
        let was_playing = self.playing;
        if was_playing {
            self.pause();
        }
        self.base_pos = t.clamp(0.0, self.duration);
        if let Some(a) = &self.audio {
            a.seek(self.base_pos);
        }
        if was_playing {
            self.play();
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }
    pub fn height(&self) -> usize {
        self.height
    }

    /// Take any pending decode error (e.g. broken ffmpeg binary). One-shot.
    pub fn take_decode_error(&self) -> Option<String> {
        self.decode_err.lock().ok().and_then(|mut g| g.take())
    }

    fn set_decode_err(&self, msg: impl Into<String>) {
        if let Ok(mut g) = self.decode_err.lock() {
            *g = Some(msg.into());
        }
    }

    /// Latest decoded frame (cloned), if a new one is available.
    pub fn latest_frame(&self) -> Option<RgbaFrame> {
        let g = self.latest.lock().ok()?;
        let (idx, data) = g.as_ref()?;
        Some(RgbaFrame {
            idx: *idx,
            data: data.clone(),
            width: self.width,
            height: self.height,
        })
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop_decode();
        if let Some(a) = self.audio.take() {
            drop(a);
        }
        if let Some(p) = self.temp_media.take() {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = self.temp_wav.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}
