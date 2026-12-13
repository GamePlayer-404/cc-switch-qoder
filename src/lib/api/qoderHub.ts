import { invoke } from "@tauri-apps/api/core";

export interface QoderHubStatus {
  running: boolean;
  managedByApp: boolean;
  pid: number | null;
  enabled: boolean;
  port: number;
  lan: boolean;
  baseUrl: string;
  anthropicBaseUrl: string;
  dashboardUrl: string;
  apiKey: string;
  defaultModel: string;
  proxyUrl: string | null;
  effectiveProxyUrl: string | null;
  pythonPath: string | null;
  hubDir: string | null;
  dataDir: string;
  logPath: string;
  lastError: string | null;
  accountCount: number | null;
  enabledAccountCount: number | null;
  syncedApps: string[];
}

export interface QoderHubConfigPatch {
  enabled?: boolean;
  port?: number;
  lan?: boolean;
  defaultModel?: string;
  proxyUrl?: string;
  regenerateApiKey?: boolean;
}

export interface QoderHubPanelSession {
  dashboardUrl: string;
  panelToken: string;
  port: number;
}

export interface QoderHubSyncResult {
  syncedApps: string[];
  failedApps: string[];
  modelCount: number;
  defaultModel: string;
}

export const qoderHubApi = {
  getStatus: () => invoke<QoderHubStatus>("qoder_hub_get_status"),
  start: () => invoke<QoderHubStatus>("qoder_hub_start"),
  stop: () => invoke<QoderHubStatus>("qoder_hub_stop"),
  restart: () => invoke<QoderHubStatus>("qoder_hub_restart"),
  updateConfig: (patch: QoderHubConfigPatch) =>
    invoke<QoderHubStatus>("qoder_hub_update_config", { patch }),
  getPanelSession: (autoStart = false) =>
    invoke<QoderHubPanelSession>("qoder_hub_get_panel_session", { autoStart }),
  syncProviders: (apps?: string[], defaultModel?: string) =>
    invoke<QoderHubSyncResult>("qoder_hub_sync_providers", {
      apps,
      defaultModel,
    }),
  getLogs: (maxLines = 200) =>
    invoke<string>("qoder_hub_get_logs", { maxLines }),
  openDataDir: () => invoke<void>("qoder_hub_open_data_dir"),
};
