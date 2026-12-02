//! Blocking HTTP client for the comfyui-rust server.
//!
//! Every method returns `Result<_, String>` so the UI can degrade gracefully
//! when the server is offline.

use reqwest::blocking::multipart::{Form, Part};
use reqwest::blocking::Client;
use std::time::Duration;

#[derive(Clone)]
pub struct ComfyClient {
    base: String,
    pub http: Client,
}

impl ComfyClient {
    pub fn new(base: &str) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());
        ComfyClient { base: base.trim_end_matches('/').to_string(), http }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    fn get_json(&self, path: &str) -> Result<serde_json::Value, String> {
        self.get_json_timeout(path, Duration::from_secs(30))
    }

    fn get_json_timeout(&self, path: &str, timeout: Duration) -> Result<serde_json::Value, String> {
        let resp = self
            .http
            .get(self.url(path))
            .timeout(timeout)
            .send()
            .map_err(|e| e.to_string())?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("GET {} → HTTP {}", path, status));
        }
        resp.json().map_err(|e| e.to_string())
    }

    fn post_json(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value, String> {
        let resp = self.http.post(self.url(path)).json(&body).send().map_err(|e| e.to_string())?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(format!("POST {} → HTTP {} {}", path, status, text));
        }
        let text = resp.text().map_err(|e| e.to_string())?;
        if text.trim().is_empty() {
            return Ok(serde_json::json!({"ok": true}));
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    pub fn ping(&self) -> bool {
        self.http.get(self.url("/config")).timeout(Duration::from_secs(3)).send().map(|r| r.status().is_success()).unwrap_or(false)
    }

    pub fn submit_prompt(&self, workflow: serde_json::Value, client_id: &str, project_id: Option<&str>) -> Result<serde_json::Value, String> {
        // Forward the active project in extra_data so the worker can tag any
        // generated output assets with it (enables filtering by project).
        let mut extra_data = serde_json::json!({"h3_studio": true});
        if let Some(pid) = project_id {
            extra_data["project_id"] = serde_json::Value::String(pid.to_string());
        }
        self.post_json("/prompt", serde_json::json!({
            "prompt": workflow,
            "extra_data": extra_data,
            "client_id": client_id,
        }))
    }

    pub fn queue(&self) -> Result<serde_json::Value, String> {
        self.get_json("/queue")
    }

    pub fn history(&self, prompt_id: &str) -> Result<serde_json::Value, String> {
        self.get_json(&format!("/history/{}", prompt_id))
    }

    pub fn history_recent(&self) -> Result<serde_json::Value, String> {
        // /history can hang when an entry embeds huge node outputs (e.g. the
        // H3 pipeline's `frames` array); fail fast so the poll thread isn't
        // blocked for the full 30s client timeout. The queue still shows
        // completed jobs via local WS tracking even if this returns an error.
        self.get_json_timeout("/history", Duration::from_secs(3))
    }

    /// Interrupt the prompt currently executing on the server — stops the
    /// running job (the server records it as interrupted / failed).
    pub fn interrupt(&self) -> Result<(), String> {
        let resp = self
            .http
            .post(self.url("/interrupt"))
            .send()
            .map_err(|e| e.to_string())?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("interrupt → HTTP {}", status));
        }
        Ok(())
    }

    /// Remove one or more prompt_ids from the pending queue — jobs that have
    /// been queued but have not started executing yet.
    pub fn delete_queue(&self, prompt_ids: &[String]) -> Result<(), String> {
        if prompt_ids.is_empty() {
            return Ok(());
        }
        self.post_json("/queue", serde_json::json!({ "delete": prompt_ids }))?;
        Ok(())
    }

    pub fn system_stats(&self) -> Result<serde_json::Value, String> {
        self.get_json("/system_stats")
    }

    pub fn list_assets(&self) -> Result<serde_json::Value, String> {
        self.get_json("/assets?limit=500")
    }

    pub fn delete_asset(&self, id: i64) -> Result<(), String> {
        let resp = self
            .http
            .delete(self.url(&format!("/assets/{}", id)))
            .send()
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("delete asset {} → HTTP {}", id, resp.status()));
        }
        Ok(())
    }

    pub fn list_input_images(&self) -> Result<serde_json::Value, String> {
        self.get_json("/input_images")
    }

    pub fn view_input_image(&self, filename: &str) -> Result<Vec<u8>, String> {
        let url = self.url(&format!("/view_input?filename={}", urlencoding(filename)));
        let resp = self.http.get(url).send().map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("view_input {} → {}", filename, resp.status()));
        }
        resp.bytes().map_err(|e| e.to_string()).map(|b| b.to_vec())
    }

    pub fn view_output_image(&self, filename: &str) -> Result<Vec<u8>, String> {
        let url = self.url(&format!("/view?filename={}", urlencoding(filename)));
        let resp = self.http.get(url).send().map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("view {} → {}", filename, resp.status()));
        }
        resp.bytes().map_err(|e| e.to_string()).map(|b| b.to_vec())
    }

    pub fn view_asset(&self, path: &str) -> Result<Vec<u8>, String> {
        let url = self.url(&format!("/view_asset?path={}", urlencoding(path)));
        let resp = self.http.get(url).send().map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("view_asset {} → {}", path, resp.status()));
        }
        resp.bytes().map_err(|e| e.to_string()).map(|b| b.to_vec())
    }

    pub fn upload_asset(&self, file_bytes: Vec<u8>, filename: &str, project_id: Option<&str>) -> Result<serde_json::Value, String> {
        let part = Part::bytes(file_bytes).file_name(filename.to_string());
        let mut form = Form::new().part("file", part);
        if let Some(pid) = project_id {
            form = form.text("project_id", pid.to_string());
        }
        let resp = self.http.post(self.url("/assets/upload")).multipart(form).send().map_err(|e| e.to_string())?;
        let status = resp.status();
        let text = resp.text().map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("upload → HTTP {} {}", status, text));
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    pub fn upload_input_image(&self, file_bytes: Vec<u8>, filename: &str) -> Result<serde_json::Value, String> {
        let part = Part::bytes(file_bytes).file_name(filename.to_string());
        let form = Form::new().part("image", part);
        let resp = self.http.post(self.url("/upload/input_image")).multipart(form).send().map_err(|e| e.to_string())?;
        let status = resp.status();
        let text = resp.text().map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("upload input image → HTTP {} {}", status, text));
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
