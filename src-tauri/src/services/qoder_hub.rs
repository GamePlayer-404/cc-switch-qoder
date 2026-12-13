//! Managed Sidecar lifecycle and provider sync for the embedded Qoder2API-Hub gateway.
//!
//! Launches the bundled `qoder_proxy.py` using the embedded portable Python runtime
//! (falling back to system Python if unavailable), persists accounts/usage under
//! `<cc-switch-config-dir>/qoder-hub/`, bridges panel authentication automatically,
//! and syncs managed providers into CC Switch's SQLite store.

use crate::app_config::AppType;
use crate::config::{atomic_write_private, get_app_config_dir};
use crate::provider::{ClaudeDesktopMode, ClaudeDesktopModelRoute, Provider, ProviderMeta};
use crate::services::ProviderService;
use crate::store::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

pub const DEFAULT_QODER_HUB_PORT: u16 = 8790;
pub const DEFAULT_QODER_HUB_MODEL: &str = "Qwen3.8-Max";
pub const MANAGED_PROVIDER_ID: &str = "qoder-hub-local";
pub const MANAGED_PROVIDER_NAME: &str = "Qoder Hub (内置网关)";
pub const SUPPORTED_SYNC_APPS: &[&str] = &[
    "claude",
    "claude-desktop",
    "codex",
    "opencode",
    "dsh",
    "pi",
    "omp",
    "openclaw",
    "hermes",
    "kimi",
    "mcode",
    "grokbuild",
    "copilot",
    "zcode",
];
const MAX_LOG_SIZE_BYTES: u64 = 5 * 1024 * 1024;
const STARTUP_WAIT_TIMEOUT: Duration = Duration::from_secs(18);
const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(150);

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QoderHubConfig {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub lan: bool,
    #[serde(default = "generate_panel_password")]
    pub panel_password: String,
    #[serde(default = "generate_api_key")]
    pub api_key: String,
    #[serde(default = "default_model")]
    pub default_model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
}

fn default_enabled() -> bool {
    true
}

fn default_port() -> u16 {
    DEFAULT_QODER_HUB_PORT
}

fn default_model() -> String {
    DEFAULT_QODER_HUB_MODEL.to_string()
}

fn generate_panel_password() -> String {
    format!("ccsw-{}", uuid::Uuid::new_v4().simple())
}

fn generate_api_key() -> String {
    format!("qd-{}", uuid::Uuid::new_v4().simple())
}

impl Default for QoderHubConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            port: default_port(),
            lan: false,
            panel_password: generate_panel_password(),
            api_key: generate_api_key(),
            default_model: default_model(),
            proxy_url: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QoderHubConfigPatch {
    pub enabled: Option<bool>,
    pub port: Option<u16>,
    pub lan: Option<bool>,
    pub default_model: Option<String>,
    /// `Some("")` clears the override; `None` leaves it unchanged.
    pub proxy_url: Option<String>,
    pub regenerate_api_key: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QoderHubStatus {
    pub running: bool,
    pub managed_by_app: bool,
    pub pid: Option<u32>,
    pub enabled: bool,
    pub port: u16,
    pub lan: bool,
    pub base_url: String,
    pub anthropic_base_url: String,
    pub dashboard_url: String,
    pub api_key: String,
    pub default_model: String,
    pub proxy_url: Option<String>,
    pub effective_proxy_url: Option<String>,
    pub python_path: Option<String>,
    pub hub_dir: Option<String>,
    pub data_dir: String,
    pub log_path: String,
    pub last_error: Option<String>,
    pub account_count: Option<usize>,
    pub enabled_account_count: Option<usize>,
    pub synced_apps: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QoderHubPanelSession {
    pub dashboard_url: String,
    pub panel_token: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QoderHubSyncResult {
    pub synced_apps: Vec<String>,
    pub failed_apps: Vec<String>,
    pub model_count: usize,
    pub default_model: String,
}

struct RuntimeState {
    child: Option<Child>,
    running_port: Option<u16>,
    last_error: Option<String>,
    cached_panel_token: Option<String>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            child: None,
            running_port: None,
            last_error: None,
            cached_panel_token: None,
        }
    }
}

pub struct QoderHubManager {
    data_dir: PathBuf,
    runtime: Mutex<RuntimeState>,
    http: reqwest::Client,
}

impl QoderHubManager {
    pub fn new(app_config_dir: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            data_dir: app_config_dir.join("qoder-hub"),
            runtime: Mutex::new(RuntimeState::default()),
            http,
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn config_path(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    fn accounts_dir(&self) -> PathBuf {
        self.data_dir.join("accounts")
    }

    fn usage_dir(&self) -> PathBuf {
        self.data_dir.join("usage")
    }

    fn log_path(&self) -> PathBuf {
        self.data_dir.join("qoder-hub.log")
    }

    pub fn load_or_init_config(&self) -> Result<QoderHubConfig, String> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("创建 Qoder Hub 数据目录失败: {e}"))?;
        let path = self.config_path();
        if path.exists() {
            let raw = fs::read_to_string(&path)
                .map_err(|e| format!("读取 Qoder Hub 配置失败: {e}"))?;
            let mut cfg: QoderHubConfig = serde_json::from_str(&raw)
                .map_err(|e| format!("解析 Qoder Hub 配置失败: {e}"))?;
            let mut dirty = false;
            if cfg.port == 0 {
                cfg.port = DEFAULT_QODER_HUB_PORT;
                dirty = true;
            }
            if cfg.panel_password.trim().len() < 12 {
                cfg.panel_password = generate_panel_password();
                dirty = true;
            }
            if cfg.api_key.trim().is_empty() {
                cfg.api_key = generate_api_key();
                dirty = true;
            }
            if cfg.default_model.trim().is_empty() {
                cfg.default_model = DEFAULT_QODER_HUB_MODEL.to_string();
                dirty = true;
            }
            if dirty {
                self.save_config(&cfg)?;
            }
            Ok(cfg)
        } else {
            let cfg = QoderHubConfig::default();
            self.save_config(&cfg)?;
            Ok(cfg)
        }
    }

    fn save_config(&self, cfg: &QoderHubConfig) -> Result<(), String> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("创建 Qoder Hub 数据目录失败: {e}"))?;
        let data = serde_json::to_string_pretty(cfg)
            .map_err(|e| format!("序列化 Qoder Hub 配置失败: {e}"))?;
        atomic_write_private(&self.config_path(), data.as_bytes())
            .map_err(|e| format!("写入 Qoder Hub 配置失败: {e}"))
    }

    /// Locate the bundled `qoder-hub` directory containing `qoder_proxy.py`.
    pub fn resolve_hub_dir(app_handle: &AppHandle) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(res_dir) = app_handle.path().resource_dir() {
            candidates.push(res_dir.join("qoder-hub"));
            candidates.push(res_dir.join("resources").join("qoder-hub"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                candidates.push(exe_dir.join("qoder-hub"));
                candidates.push(exe_dir.join("resources").join("qoder-hub"));
            }
        }
        // Development fallback when running `pnpm tauri dev`
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        candidates.push(manifest_dir.join("resources").join("qoder-hub"));

        candidates
            .into_iter()
            .find(|dir| dir.join("qoder_proxy.py").is_file())
    }

    /// Locate the portable Python bundled inside `qoder-hub/python`, or fall back to system Python.
    pub fn resolve_python_path(hub_dir: &Path) -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            let bundled = hub_dir.join("python").join("python.exe");
            if bundled.is_file() {
                return Some(bundled);
            }
            if let Some(found) = find_on_path(&["python.exe", "python3.exe"]) {
                return Some(found);
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let bundled = hub_dir.join("python").join("bin").join("python3");
            if bundled.is_file() {
                return Some(bundled);
            }
            if let Some(found) = find_on_path(&["python3", "python"]) {
                return Some(found);
            }
        }
        None
    }

    fn effective_proxy_url(cfg: &QoderHubConfig, app_handle: &AppHandle) -> Option<String> {
        if let Some(ref custom) = cfg.proxy_url {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        app_handle
            .try_state::<AppState>()
            .and_then(|state| state.db.get_global_proxy_url().ok().flatten())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    async fn ping_port(&self, port: u16) -> bool {
        let url = format!("http://127.0.0.1:{port}/ping");
        match self.http.get(&url).timeout(Duration::from_millis(900)).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .text()
                .await
                .map(|body| body.trim().eq_ignore_ascii_case("pong"))
                .unwrap_or(false),
            _ => false,
        }
    }

    fn reap_dead_child(state: &mut RuntimeState) -> Option<i32> {
        if let Some(child) = state.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let code = status.code().unwrap_or(-1);
                    state.child = None;
                    state.running_port = None;
                    state.cached_panel_token = None;
                    return Some(code);
                }
                Ok(None) => {}
                Err(_) => {
                    state.child = None;
                    state.running_port = None;
                    state.cached_panel_token = None;
                }
            }
        }
        None
    }

    pub async fn start(&self, app_handle: &AppHandle) -> Result<QoderHubStatus, String> {
        let cfg = self.load_or_init_config()?;
        let hub_dir = Self::resolve_hub_dir(app_handle)
            .ok_or_else(|| "未找到内置 Qoder Hub 资源目录（qoder_proxy.py 缺失）".to_string())?;
        let python = Self::resolve_python_path(&hub_dir)
            .ok_or_else(|| "未找到可用的 Python 运行时（内置便携版与系统 PATH 均缺失）".to_string())?;

        let proxy_url = Self::effective_proxy_url(&cfg, app_handle);
        let accounts_dir = self.accounts_dir();
        let usage_dir = self.usage_dir();
        let log_path = self.log_path();
        fs::create_dir_all(&accounts_dir)
            .map_err(|e| format!("创建 Qoder Hub accounts 目录失败: {e}"))?;
        fs::create_dir_all(&usage_dir)
            .map_err(|e| format!("创建 Qoder Hub usage 目录失败: {e}"))?;

        {
            let mut rt = self.runtime.lock().await;
            Self::reap_dead_child(&mut rt);

            if rt.child.is_some() && rt.running_port == Some(cfg.port) {
                if self.ping_port(cfg.port).await {
                    drop(rt);
                    return self.status(app_handle).await;
                }
            }

            // If we hold an old child on another port or unresponsive, stop it first.
            if let Some(mut old) = rt.child.take() {
                kill_child_process(&mut old);
                let _ = old.wait();
                rt.running_port = None;
                rt.cached_panel_token = None;
            }

            // If an external Qoder Hub instance is already answering on this port, do not spawn a duplicate.
            if self.ping_port(cfg.port).await {
                rt.running_port = Some(cfg.port);
                rt.last_error = None;
                drop(rt);
                log::info!(
                    "[QoderHub] Port {} already responding to /ping; attaching to existing instance",
                    cfg.port
                );
                return self.status(app_handle).await;
            }

            // Truncate oversized log file on fresh start.
            if let Ok(meta) = fs::metadata(&log_path) {
                if meta.len() > MAX_LOG_SIZE_BYTES {
                    let _ = fs::write(&log_path, b"");
                }
            }

            let stdout_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
                .map_err(|e| format!("打开 Qoder Hub 日志文件失败: {e}"))?;
            let stderr_file = stdout_file
                .try_clone()
                .map_err(|e| format!("复制日志文件句柄失败: {e}"))?;

            let script_path = hub_dir.join("qoder_proxy.py");
            let mut cmd = Command::new(&python);
            cmd.current_dir(&hub_dir)
                .arg("-B")
                .arg("-u")
                .arg(&script_path)
                .arg("--host")
                .arg(if cfg.lan { "0.0.0.0" } else { "127.0.0.1" })
                .arg("--port")
                .arg(cfg.port.to_string())
                .arg("--accounts-dir")
                .arg(&accounts_dir)
                .arg("--usage-dir")
                .arg(&usage_dir)
                .arg("--panel-password")
                .arg(&cfg.panel_password)
                .arg("--api-key")
                .arg(&cfg.api_key)
                .env("PYTHONUTF8", "1")
                .env("PYTHONIOENCODING", "utf-8")
                .env("QD_UPDATE_DISABLE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::from(stdout_file))
                .stderr(Stdio::from(stderr_file));

            if cfg.lan {
                cmd.arg("--lan");
            }
            if let Some(ref proxy) = proxy_url {
                cmd.env("HTTPS_PROXY", proxy).env("HTTP_PROXY", proxy);
            }

            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            log::info!(
                "[QoderHub] Spawning sidecar on {}:{} using {}",
                if cfg.lan { "0.0.0.0" } else { "127.0.0.1" },
                cfg.port,
                python.display()
            );

            let child = cmd.spawn().map_err(|e| {
                let msg = format!("启动 Qoder Hub 进程失败: {e}");
                rt.last_error = Some(msg.clone());
                msg
            })?;

            rt.child = Some(child);
            rt.running_port = Some(cfg.port);
            rt.last_error = None;
            rt.cached_panel_token = None;

            // Wait until /ping responds or child crashes.
            let deadline = Instant::now() + STARTUP_WAIT_TIMEOUT;
            loop {
                if let Some(code) = Self::reap_dead_child(&mut rt) {
                    let tail = self.read_logs(20).unwrap_or_default();
                    let msg = if tail.trim().is_empty() {
                        format!("Qoder Hub 启动后异常退出 (exit={code})")
                    } else {
                        format!("Qoder Hub 启动失败 (exit={code}):\n{tail}")
                    };
                    rt.last_error = Some(msg.clone());
                    return Err(msg);
                }

                if self.ping_port(cfg.port).await {
                    log::info!("[QoderHub] Sidecar is ready on port {}", cfg.port);
                    break;
                }

                if Instant::now() >= deadline {
                    let tail = self.read_logs(20).unwrap_or_default();
                    if let Some(mut stalled) = rt.child.take() {
                        kill_child_process(&mut stalled);
                        let _ = stalled.wait();
                    }
                    rt.running_port = None;
                    let msg = format!(
                        "等待 Qoder Hub 就绪超时（端口 {}）。最近日志：\n{}",
                        cfg.port, tail
                    );
                    rt.last_error = Some(msg.clone());
                    return Err(msg);
                }

                tokio::time::sleep(STARTUP_POLL_INTERVAL).await;
            }
        }

        self.status(app_handle).await
    }

    pub async fn stop(&self) {
        let mut rt = self.runtime.lock().await;
        if let Some(mut child) = rt.child.take() {
            log::info!("[QoderHub] Stopping sidecar process (pid={})", child.id());
            kill_child_process(&mut child);
            let _ = child.wait();
        }
        rt.running_port = None;
        rt.cached_panel_token = None;
    }

    /// Synchronous best-effort stop for restart/exit hooks where async is not available.
    pub fn stop_sync(&self) {
        if let Ok(mut rt) = self.runtime.try_lock() {
            if let Some(mut child) = rt.child.take() {
                log::info!(
                    "[QoderHub] Stopping sidecar synchronously (pid={})",
                    child.id()
                );
                kill_child_process(&mut child);
                let _ = child.wait();
            }
            rt.running_port = None;
            rt.cached_panel_token = None;
        }
    }

    pub async fn restart(&self, app_handle: &AppHandle) -> Result<QoderHubStatus, String> {
        self.stop().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        self.start(app_handle).await
    }

    pub async fn update_config(
        &self,
        app_handle: &AppHandle,
        patch: QoderHubConfigPatch,
    ) -> Result<QoderHubStatus, String> {
        let mut cfg = self.load_or_init_config()?;
        let mut needs_restart = false;
        let mut needs_resync = false;

        if let Some(enabled) = patch.enabled {
            cfg.enabled = enabled;
        }
        if let Some(port) = patch.port {
            if port < 1024 {
                return Err("端口号必须在 1024–65535 之间".to_string());
            }
            if cfg.port != port {
                cfg.port = port;
                needs_restart = true;
                needs_resync = true;
            }
        }
        if let Some(lan) = patch.lan {
            if cfg.lan != lan {
                cfg.lan = lan;
                needs_restart = true;
            }
        }
        if let Some(model) = patch.default_model {
            let trimmed = model.trim();
            if !trimmed.is_empty() && cfg.default_model != trimmed {
                cfg.default_model = trimmed.to_string();
                needs_resync = true;
            }
        }
        if let Some(proxy_url) = patch.proxy_url {
            let normalized = {
                let t = proxy_url.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            };
            if cfg.proxy_url != normalized {
                cfg.proxy_url = normalized;
                needs_restart = true;
            }
        }
        if patch.regenerate_api_key.unwrap_or(false) {
            cfg.api_key = generate_api_key();
            needs_restart = true;
            needs_resync = true;
        }

        self.save_config(&cfg)?;

        let was_running = {
            let mut rt = self.runtime.lock().await;
            Self::reap_dead_child(&mut rt);
            rt.child.is_some()
        };

        if needs_restart && was_running {
            self.restart(app_handle).await?;
        }

        if needs_resync {
            if let Some(app_state) = app_handle.try_state::<AppState>() {
                let existing = Self::find_synced_apps(app_state.inner()).await;
                if !existing.is_empty() {
                    if let Err(err) = self
                        .sync_providers(app_handle, app_state.inner(), existing, None)
                        .await
                    {
                        log::warn!("[QoderHub] 配置变更后自动同步已关联供应商失败: {err}");
                    }
                }
            }
        }

        self.status(app_handle).await
    }

    pub async fn get_panel_session(
        &self,
        app_handle: &AppHandle,
        auto_start: bool,
    ) -> Result<QoderHubPanelSession, String> {
        let cfg = self.load_or_init_config()?;
        let is_up = self.ping_port(cfg.port).await;
        if !is_up {
            if auto_start {
                self.start(app_handle).await?;
            } else {
                return Err("Qoder Hub 网关当前未运行".to_string());
            }
        }

        let token = self.login_panel(cfg.port, &cfg.panel_password).await?;
        {
            let mut rt = self.runtime.lock().await;
            rt.cached_panel_token = Some(token.clone());
        }

        Ok(QoderHubPanelSession {
            dashboard_url: format!("http://127.0.0.1:{}/", cfg.port),
            panel_token: token,
            port: cfg.port,
        })
    }

    async fn login_panel(&self, port: u16, password: &str) -> Result<String, String> {
        let url = format!("http://127.0.0.1:{port}/panel/login");
        let resp = self
            .http
            .post(&url)
            .json(&json!({ "password": password }))
            .send()
            .await
            .map_err(|e| format!("连接 Qoder Hub 登录接口失败: {e}"))?;

        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("解析 Qoder Hub 登录响应失败: {e}"))?;

        if !status.is_success() {
            let msg = body
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("panel login rejected");
            return Err(format!("Qoder Hub 面板自动鉴权失败 ({status}): {msg}"));
        }

        body.get("token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .ok_or_else(|| "Qoder Hub 登录响应缺少 token".to_string())
    }

    async fn fetch_account_counts(&self, port: u16, password: &str) -> Option<(usize, usize)> {
        let cached = { self.runtime.lock().await.cached_panel_token.clone() };
        let token = match cached {
            Some(t) => t,
            None => match self.login_panel(port, password).await {
                Ok(t) => {
                    self.runtime.lock().await.cached_panel_token = Some(t.clone());
                    t
                }
                Err(_) => return None,
            },
        };

        let url = format!("http://127.0.0.1:{port}/accounts");
        let resp = self
            .http
            .get(&url)
            .header("X-Panel-Token", &token)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?;

        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            self.runtime.lock().await.cached_panel_token = None;
            return None;
        }
        if !resp.status().is_success() {
            return None;
        }

        let body: Value = resp.json().await.ok()?;
        let list = body
            .get("accounts")
            .and_then(|v| v.as_array())
            .or_else(|| body.as_array())?;
        let total = list.len();
        let enabled = list
            .iter()
            .filter(|a| a.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false))
            .count();
        Some((total, enabled))
    }

    async fn fetch_models(&self, port: u16, api_key: &str) -> Vec<String> {
        let url = format!("http://127.0.0.1:{port}/v1/models");
        let mut req = self.http.get(&url).timeout(Duration::from_secs(4));
        if !api_key.is_empty() {
            req = req.header("Authorization", format!("Bearer {api_key}"));
        }
        let Ok(resp) = req.send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(body) = resp.json::<Value>().await else {
            return Vec::new();
        };
        body.get("data")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.get("id").and_then(|v| v.as_str()).map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn status(&self, app_handle: &AppHandle) -> Result<QoderHubStatus, String> {
        let cfg = self.load_or_init_config()?;
        let hub_dir = Self::resolve_hub_dir(app_handle);
        let python_path = hub_dir.as_deref().and_then(Self::resolve_python_path);
        let effective_proxy_url = Self::effective_proxy_url(&cfg, app_handle);

        let (managed_by_app, pid, last_error) = {
            let mut rt = self.runtime.lock().await;
            Self::reap_dead_child(&mut rt);
            (
                rt.child.is_some(),
                rt.child.as_ref().map(|c| c.id()),
                rt.last_error.clone(),
            )
        };

        let running = self.ping_port(cfg.port).await;
        let (account_count, enabled_account_count) = if running {
            match self.fetch_account_counts(cfg.port, &cfg.panel_password).await {
                Some((t, e)) => (Some(t), Some(e)),
                None => (None, None),
            }
        } else {
            (None, None)
        };
        let synced_apps = if let Some(app_state) = app_handle.try_state::<AppState>() {
            Self::find_synced_apps(app_state.inner()).await
        } else {
            Vec::new()
        };

        Ok(QoderHubStatus {
            running,
            managed_by_app,
            pid,
            enabled: cfg.enabled,
            port: cfg.port,
            lan: cfg.lan,
            base_url: format!("http://127.0.0.1:{}/v1", cfg.port),
            anthropic_base_url: format!("http://127.0.0.1:{}", cfg.port),
            dashboard_url: format!("http://127.0.0.1:{}/", cfg.port),
            api_key: cfg.api_key,
            default_model: cfg.default_model,
            proxy_url: cfg.proxy_url,
            effective_proxy_url,
            python_path: python_path.map(|p| p.display().to_string()),
            hub_dir: hub_dir.map(|p| p.display().to_string()),
            data_dir: self.data_dir.display().to_string(),
            log_path: self.log_path().display().to_string(),
            last_error,
            account_count,
            enabled_account_count,
            synced_apps,
        })
    }

    async fn find_synced_apps(state: &AppState) -> Vec<String> {
        let state_clone = state.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut found = Vec::new();
            for &app_id in SUPPORTED_SYNC_APPS {
                let Some(app_type) = parse_sync_app_type(app_id) else {
                    continue;
                };
                if let Ok(list) = ProviderService::list(&state_clone, app_type) {
                    if list.contains_key(MANAGED_PROVIDER_ID) {
                        found.push(app_id.to_string());
                    }
                }
            }
            found
        })
        .await
        .unwrap_or_default()
    }

    pub fn read_logs(&self, max_lines: usize) -> Result<String, String> {
        let path = self.log_path();
        if !path.exists() {
            return Ok(String::new());
        }
        let mut file =
            fs::File::open(&path).map_err(|e| format!("读取 Qoder Hub 日志失败: {e}"))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let read_window: u64 = 64 * 1024;
        if len > read_window {
            let _ = file.seek(SeekFrom::End(-(read_window as i64)));
        }
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| format!("读取 Qoder Hub 日志失败: {e}"))?;
        let text = String::from_utf8_lossy(&buf);
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(max_lines.max(1));
        Ok(lines[start..].join("\n"))
    }

    /// Upsert managed `Qoder Hub` providers into CC Switch's SQLite database for the chosen apps.
    pub async fn sync_providers(
        &self,
        app_handle: &AppHandle,
        state: &AppState,
        apps: Vec<String>,
        model_override: Option<String>,
    ) -> Result<QoderHubSyncResult, String> {
        let mut cfg = self.load_or_init_config()?;
        if let Some(m) = model_override {
            let trimmed = m.trim();
            if !trimmed.is_empty() && trimmed != cfg.default_model {
                cfg.default_model = trimmed.to_string();
                let _ = self.save_config(&cfg);
            }
        }

        let port = cfg.port;
        let api_key = cfg.api_key.clone();
        let default_model = cfg.default_model.clone();
        let models = if self.ping_port(port).await {
            self.fetch_models(port, &api_key).await
        } else {
            Vec::new()
        };

        let target_apps = if apps.is_empty() {
            vec![
                "claude".to_string(),
                "codex".to_string(),
                "opencode".to_string(),
            ]
        } else {
            apps
        };

        let state_clone = state.clone();
        let models_for_sync = models.clone();
        let default_model_clone = default_model.clone();
        let (synced, failed) = tauri::async_runtime::spawn_blocking(move || {
            let mut synced_apps = Vec::new();
            let mut failed_apps = Vec::new();
            for app_name in target_apps {
                let Some((app_type, mut provider)) = build_managed_provider_for_app(
                    &app_name,
                    port,
                    &api_key,
                    &default_model_clone,
                    &models_for_sync,
                ) else {
                    continue;
                };

                let existing = match ProviderService::list(&state_clone, app_type.clone()) {
                    Ok(list) => list,
                    Err(e) => {
                        failed_apps.push(format!("{app_name}: 读取列表失败 ({e})"));
                        continue;
                    }
                };
                if let Some(prev) = existing.get(MANAGED_PROVIDER_ID) {
                    provider.created_at = prev.created_at;
                    provider.sort_index = prev.sort_index;
                    provider.in_failover_queue = prev.in_failover_queue;
                    if provider.meta.is_none() {
                        provider.meta = prev.meta.clone();
                    }
                    match ProviderService::update(
                        &state_clone,
                        app_type,
                        Some(MANAGED_PROVIDER_ID),
                        provider,
                    ) {
                        Ok(_) => synced_apps.push(app_name),
                        Err(e) => failed_apps.push(format!("{app_name}: 更新失败 ({e})")),
                    }
                } else {
                    provider.created_at = Some(chrono::Utc::now().timestamp_millis());
                    match ProviderService::add_without_switching(&state_clone, app_type, provider) {
                        Ok(_) => synced_apps.push(app_name),
                        Err(e) => failed_apps.push(format!("{app_name}: 添加失败 ({e})")),
                    }
                }
            }
            if synced_apps.is_empty() && !failed_apps.is_empty() {
                return Err(failed_apps.join("；"));
            }
            Ok::<(Vec<String>, Vec<String>), String>((synced_apps, failed_apps))
        })
        .await
        .map_err(|e| format!("同步供应商任务失败: {e}"))??;

        crate::tray::schedule_tray_refresh(app_handle);

        Ok(QoderHubSyncResult {
            synced_apps: synced,
            failed_apps: failed,
            model_count: models.len(),
            default_model,
        })
    }
}

impl Default for QoderHubManager {
    fn default() -> Self {
        Self::new(get_app_config_dir())
    }
}

fn parse_sync_app_type(app_id: &str) -> Option<AppType> {
    match app_id {
        "claude" => Some(AppType::Claude),
        "claude-desktop" => Some(AppType::ClaudeDesktop),
        "codex" => Some(AppType::Codex),
        "opencode" => Some(AppType::OpenCode),
        "dsh" => Some(AppType::Dsh),
        "pi" => Some(AppType::Pi),
        "omp" => Some(AppType::Omp),
        "openclaw" => Some(AppType::OpenClaw),
        "hermes" => Some(AppType::Hermes),
        "kimi" => Some(AppType::Kimi),
        "mcode" => Some(AppType::Mcode),
        "grokbuild" => Some(AppType::GrokBuild),
        "copilot" => Some(AppType::Copilot),
        "zcode" => Some(AppType::ZCode),
        _ => None,
    }
}

fn effective_model_list(default_model: &str, live_models: &[String]) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for m in live_models {
        let trimmed = m.trim();
        if !trimmed.is_empty() && !list.iter().any(|x| x == trimmed) {
            list.push(trimmed.to_string());
        }
    }
    if list.is_empty() {
        list.push(default_model.to_string());
    }
    list
}

fn build_managed_provider_for_app(
    app_id: &str,
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Option<(AppType, Provider)> {
    let app_type = parse_sync_app_type(app_id)?;
    let (settings_config, custom_meta) = match app_type {
        AppType::Claude => (build_claude_settings(port, api_key, default_model), None),
        AppType::ClaudeDesktop => (
            build_claude_desktop_settings(port, api_key),
            Some(build_claude_desktop_meta(default_model)),
        ),
        AppType::Codex => (build_codex_settings(port, api_key, default_model), None),
        AppType::GrokBuild => (build_grokbuild_settings(port, api_key, default_model), None),
        AppType::OpenCode => (
            build_opencode_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Dsh => (
            build_dsh_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Pi => (
            build_pi_settings(port, api_key, default_model, live_models, true),
            None,
        ),
        AppType::Omp => (
            build_pi_settings(port, api_key, default_model, live_models, false),
            None,
        ),
        AppType::OpenClaw => (
            build_openclaw_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Hermes => (
            build_hermes_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Kimi => (
            build_kimi_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Mcode => (
            build_mcode_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::Copilot => (
            build_copilot_settings(port, api_key, default_model, live_models),
            None,
        ),
        AppType::ZCode => (
            build_zcode_settings(port, api_key, default_model, live_models),
            None,
        ),
        _ => return None,
    };

    let mut provider = Provider::with_id(
        MANAGED_PROVIDER_ID.to_string(),
        MANAGED_PROVIDER_NAME.to_string(),
        settings_config,
        Some(format!("http://127.0.0.1:{port}/")),
    );
    provider.category = Some("aggregator".to_string());
    provider.icon = Some("qoder".to_string());
    provider.icon_color = Some("#10B981".to_string());
    provider.notes = Some(format!(
        "由 CC Switch 内置 Qoder Hub 托管（127.0.0.1:{port}）"
    ));
    if let Some(meta) = custom_meta {
        provider.meta = Some(meta);
    }
    Some((app_type, provider))
}

fn build_claude_settings(port: u16, api_key: &str, default_model: &str) -> Value {
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
            "ANTHROPIC_AUTH_TOKEN": api_key,
            "ANTHROPIC_MODEL": default_model,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": default_model,
            "ANTHROPIC_DEFAULT_SONNET_MODEL": default_model,
            "ANTHROPIC_DEFAULT_OPUS_MODEL": default_model
        }
    })
}

fn build_claude_desktop_settings(port: u16, api_key: &str) -> Value {
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": format!("http://127.0.0.1:{port}"),
            "ANTHROPIC_AUTH_TOKEN": api_key
        }
    })
}

fn build_claude_desktop_meta(default_model: &str) -> ProviderMeta {
    let mut routes = HashMap::new();
    for route_id in ["claude-sonnet-5", "claude-opus-5", "claude-haiku-4-5"] {
        routes.insert(
            route_id.to_string(),
            ClaudeDesktopModelRoute {
                model: default_model.to_string(),
                label_override: Some(default_model.to_string()),
                supports_1m: Some(false),
            },
        );
    }
    ProviderMeta {
        api_format: Some("anthropic".to_string()),
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        claude_desktop_model_routes: routes,
        ..ProviderMeta::default()
    }
}

fn build_codex_settings(port: u16, api_key: &str, default_model: &str) -> Value {
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let config_toml = format!(
        "model_provider = \"qoder_hub\"\nmodel = {}\nmodel_reasoning_effort = \"high\"\n\n[model_providers.qoder_hub]\nname = {}\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
        serde_json::to_string(default_model).unwrap_or_else(|_| "\"Qwen3.8-Max\"".to_string()),
        serde_json::to_string(MANAGED_PROVIDER_NAME).unwrap_or_else(|_| "\"Qoder Hub\"".to_string()),
        serde_json::to_string(&base_url).unwrap_or_else(|_| "\"http://127.0.0.1:8790/v1\"".to_string()),
    );
    json!({
        "auth": {
            "OPENAI_API_KEY": api_key
        },
        "config": config_toml
    })
}

fn build_grokbuild_settings(port: u16, api_key: &str, default_model: &str) -> Value {
    let base_url = format!("http://127.0.0.1:{port}/v1");
    let config_toml = format!(
        "model_provider = \"custom\"\nmodel = {}\n\n[model_providers.custom]\nname = {}\nbase_url = {}\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
        serde_json::to_string(default_model).unwrap_or_else(|_| "\"Qwen3.8-Max\"".to_string()),
        serde_json::to_string(MANAGED_PROVIDER_NAME).unwrap_or_else(|_| "\"Qoder Hub\"".to_string()),
        serde_json::to_string(&base_url).unwrap_or_else(|_| "\"http://127.0.0.1:8790/v1\"".to_string()),
    );
    json!({
        "auth": {
            "OPENAI_API_KEY": api_key
        },
        "config": config_toml
    })
}

fn build_opencode_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let mut models_map = serde_json::Map::new();
    for id in effective_model_list(default_model, live_models) {
        models_map.insert(id.clone(), json!({ "name": id }));
    }
    json!({
        "npm": "@ai-sdk/openai-compatible",
        "name": MANAGED_PROVIDER_NAME,
        "options": {
            "baseURL": format!("http://127.0.0.1:{port}/v1"),
            "apiKey": api_key
        },
        "models": Value::Object(models_map)
    })
}

fn build_dsh_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let mut models_map = serde_json::Map::new();
    for id in effective_model_list(default_model, live_models) {
        models_map.insert(
            id.clone(),
            json!({
                "name": id,
                "modalities": { "input": ["text"], "output": ["text"] },
                "limit": { "context": 200000, "output": 32768 }
            }),
        );
    }
    json!({
        "name": MANAGED_PROVIDER_NAME,
        "kind": "custom",
        "enabled": true,
        "api": "openai-completions",
        "options": {
            "baseURL": format!("http://127.0.0.1:{port}/v1"),
            "apiKey": api_key
        },
        "models": Value::Object(models_map)
    })
}

fn build_pi_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
    include_name: bool,
) -> Value {
    let models: Vec<Value> = effective_model_list(default_model, live_models)
        .into_iter()
        .map(|id| {
            json!({
                "id": id,
                "name": id,
                "reasoning": true,
                "input": ["text"],
                "contextWindow": 200000,
                "maxTokens": 32768
            })
        })
        .collect();
    let mut obj = serde_json::Map::new();
    if include_name {
        obj.insert("name".to_string(), json!(MANAGED_PROVIDER_NAME));
    }
    obj.insert("baseUrl".to_string(), json!(format!("http://127.0.0.1:{port}/v1")));
    obj.insert("api".to_string(), json!("openai-completions"));
    obj.insert("apiKey".to_string(), json!(api_key));
    obj.insert("models".to_string(), Value::Array(models));
    Value::Object(obj)
}

fn build_openclaw_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let models: Vec<Value> = effective_model_list(default_model, live_models)
        .into_iter()
        .map(|id| {
            json!({
                "id": id,
                "name": id,
                "contextWindow": 200000,
                "maxTokens": 32768
            })
        })
        .collect();
    json!({
        "baseUrl": format!("http://127.0.0.1:{port}/v1"),
        "apiKey": api_key,
        "api": "openai-completions",
        "models": models
    })
}

fn build_hermes_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let models: Vec<Value> = effective_model_list(default_model, live_models)
        .into_iter()
        .map(|id| {
            json!({
                "id": id,
                "name": id,
                "context_length": 200000
            })
        })
        .collect();
    json!({
        "name": "qoder_hub",
        "base_url": format!("http://127.0.0.1:{port}/v1"),
        "api_key": api_key,
        "api_mode": "chat_completions",
        "models": models
    })
}

fn build_kimi_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let mut models_map = serde_json::Map::new();
    for id in effective_model_list(default_model, live_models) {
        models_map.insert(
            format!("{MANAGED_PROVIDER_ID}/{id}"),
            json!({
                "model": id,
                "display_name": id,
                "max_context_size": 200000,
                "capabilities": ["tool_use"]
            }),
        );
    }
    json!({
        "provider": {
            "type": "openai",
            "base_url": format!("http://127.0.0.1:{port}/v1"),
            "api_key": api_key
        },
        "models": Value::Object(models_map)
    })
}

fn build_mcode_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let mut models_map = serde_json::Map::new();
    for id in effective_model_list(default_model, live_models) {
        models_map.insert(
            id.clone(),
            json!({
                "name": id,
                "modalities": { "input": ["text"], "output": ["text"] },
                "limit": { "context": 200000, "output": 32768 }
            }),
        );
    }
    json!({
        "name": MANAGED_PROVIDER_NAME,
        "kind": "custom",
        "enabled": true,
        "api": "openai-completions",
        "options": {
            "baseURL": format!("http://127.0.0.1:{port}/v1"),
            "apiKey": api_key
        },
        "models": Value::Object(models_map)
    })
}

fn build_copilot_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let models: Vec<Value> = effective_model_list(default_model, live_models)
        .into_iter()
        .map(|id| {
            json!({
                "id": id,
                "name": id,
                "maxContextWindowTokens": 200000,
                "maxOutputTokens": 32768
            })
        })
        .collect();
    json!({
        "provider": {
            "type": "openai",
            "wireApi": "completions",
            "baseUrl": format!("http://127.0.0.1:{port}/v1"),
            "apiKey": api_key
        },
        "models": models
    })
}

fn build_zcode_settings(
    port: u16,
    api_key: &str,
    default_model: &str,
    live_models: &[String],
) -> Value {
    let mut models_map = serde_json::Map::new();
    for id in effective_model_list(default_model, live_models) {
        models_map.insert(id.clone(), json!({ "name": id }));
    }
    json!({
        "name": MANAGED_PROVIDER_NAME,
        "kind": "anthropic",
        "enabled": true,
        "source": "custom",
        "options": {
            "baseURL": format!("http://127.0.0.1:{port}"),
            "apiKey": api_key
        },
        "models": Value::Object(models_map)
    })
}

fn find_on_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn kill_child_process(child: &mut Child) {
    use std::os::windows::process::CommandExt;

    let status = Command::new("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !matches!(status, Ok(s) if s.success()) {
        let _ = child.kill();
    }
}

#[cfg(not(target_os = "windows"))]
fn kill_child_process(child: &mut Child) {
    let _ = child.kill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_initializes_with_valid_secrets_and_persists() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mgr = QoderHubManager::new(dir.path().to_path_buf());
        let cfg1 = mgr.load_or_init_config().expect("init config");
        assert!(cfg1.enabled);
        assert_eq!(cfg1.port, DEFAULT_QODER_HUB_PORT);
        assert!(cfg1.panel_password.len() >= 16);
        assert!(cfg1.api_key.starts_with("qd-"));

        let cfg2 = mgr.load_or_init_config().expect("reload config");
        assert_eq!(cfg1.panel_password, cfg2.panel_password);
        assert_eq!(cfg1.api_key, cfg2.api_key);
    }

    #[test]
    fn provider_payload_builders_match_expected_protocols() {
        let claude = build_claude_settings(8790, "qd-test", "Qwen3.8-Max");
        assert_eq!(
            claude.pointer("/env/ANTHROPIC_BASE_URL").and_then(|v| v.as_str()),
            Some("http://127.0.0.1:8790")
        );
        assert_eq!(
            claude.pointer("/env/ANTHROPIC_AUTH_TOKEN").and_then(|v| v.as_str()),
            Some("qd-test")
        );

        let codex = build_codex_settings(8790, "qd-test", "Qwen3.8-Max");
        assert_eq!(
            codex.pointer("/auth/OPENAI_API_KEY").and_then(|v| v.as_str()),
            Some("qd-test")
        );
        let toml_str = codex.get("config").and_then(|v| v.as_str()).unwrap();
        assert!(toml_str.contains("base_url = \"http://127.0.0.1:8790/v1\""));
        assert!(toml_str.contains("wire_api = \"responses\""));

        let oc = build_opencode_settings(
            8790,
            "qd-test",
            "Qwen3.8-Max",
            &["Qwen3.8-Max".into(), "DeepSeek-Flash".into()],
        );
        assert_eq!(
            oc.pointer("/options/baseURL").and_then(|v| v.as_str()),
            Some("http://127.0.0.1:8790/v1")
        );
        assert!(oc.pointer("/models/DeepSeek-Flash").is_some());
    }

    #[test]
    fn read_logs_returns_last_n_lines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mgr = QoderHubManager::new(dir.path().to_path_buf());
        fs::create_dir_all(mgr.data_dir()).unwrap();
        fs::write(mgr.log_path(), "line1\nline2\nline3\nline4\n").unwrap();
        assert_eq!(mgr.read_logs(2).unwrap(), "line3\nline4");
    }
}
