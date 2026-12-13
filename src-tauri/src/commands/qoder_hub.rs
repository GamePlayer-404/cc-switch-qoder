//! Tauri commands for the embedded Qoder2API-Hub Sidecar service.

use crate::services::qoder_hub::{
    QoderHubConfigPatch, QoderHubManager, QoderHubPanelSession, QoderHubStatus, QoderHubSyncResult,
};
use crate::store::AppState;
use std::sync::Arc;
use tauri::{AppHandle, State};

pub struct QoderHubState(pub Arc<QoderHubManager>);

#[tauri::command]
pub async fn qoder_hub_get_status(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
) -> Result<QoderHubStatus, String> {
    hub.0.status(&app_handle).await
}

#[tauri::command]
pub async fn qoder_hub_start(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
) -> Result<QoderHubStatus, String> {
    hub.0.start(&app_handle).await
}

#[tauri::command]
pub async fn qoder_hub_stop(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
) -> Result<QoderHubStatus, String> {
    hub.0.stop().await;
    hub.0.status(&app_handle).await
}

#[tauri::command]
pub async fn qoder_hub_restart(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
) -> Result<QoderHubStatus, String> {
    hub.0.restart(&app_handle).await
}

#[tauri::command]
pub async fn qoder_hub_update_config(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
    patch: QoderHubConfigPatch,
) -> Result<QoderHubStatus, String> {
    hub.0.update_config(&app_handle, patch).await
}

#[tauri::command]
pub async fn qoder_hub_get_panel_session(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
    #[allow(non_snake_case)] autoStart: Option<bool>,
) -> Result<QoderHubPanelSession, String> {
    hub.0
        .get_panel_session(&app_handle, autoStart.unwrap_or(false))
        .await
}

#[tauri::command]
pub async fn qoder_hub_sync_providers(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
    state: State<'_, AppState>,
    apps: Option<Vec<String>>,
    #[allow(non_snake_case)] defaultModel: Option<String>,
) -> Result<QoderHubSyncResult, String> {
    hub.0
        .sync_providers(
            &app_handle,
            state.inner(),
            apps.unwrap_or_default(),
            defaultModel,
        )
        .await
}

#[tauri::command]
pub async fn qoder_hub_get_logs(
    hub: State<'_, QoderHubState>,
    #[allow(non_snake_case)] maxLines: Option<usize>,
) -> Result<String, String> {
    let mgr = hub.0.clone();
    let lines = maxLines.unwrap_or(200);
    tauri::async_runtime::spawn_blocking(move || mgr.read_logs(lines))
        .await
        .map_err(|e| format!("读取 Qoder Hub 日志任务失败: {e}"))?
}

#[tauri::command]
pub async fn qoder_hub_open_data_dir(
    app_handle: AppHandle,
    hub: State<'_, QoderHubState>,
) -> Result<(), String> {
    let dir = hub.0.data_dir().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
    crate::host_open::open_path(&app_handle, &dir)
        .map_err(|e| format!("打开数据目录失败: {e}"))
}
