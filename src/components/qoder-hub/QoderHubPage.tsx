import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  Check,
  Copy,
  ExternalLink,
  FileText,
  FolderOpen,
  Play,
  Radio,
  RefreshCw,
  RotateCw,
  Settings2,
  Square,
  Zap,
} from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { useTheme } from "@/components/theme-provider";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  qoderHubApi,
  type QoderHubPanelSession,
  type QoderHubStatus,
} from "@/lib/api/qoderHub";
import { settingsApi } from "@/lib/api/settings";
import { useSettingsQuery } from "@/lib/query/settings";
import type { VisibleApps } from "@/types";
import { extractErrorMessage } from "@/utils/errorUtils";

const SYNC_TARGET_APPS = [
  { id: "claude", label: "Claude Code", protocol: "Anthropic" },
  { id: "codex", label: "Codex CLI", protocol: "Responses" },
  { id: "opencode", label: "OpenCode", protocol: "OpenAI" },
  { id: "claude-desktop", label: "Claude Desktop", protocol: "Anthropic 映射" },
  { id: "dsh", label: "DeepSeek Harness (DSH)", protocol: "OpenAI" },
  { id: "pi", label: "Pi", protocol: "OpenAI" },
  { id: "omp", label: "Oh My Pi", protocol: "OpenAI" },
  { id: "openclaw", label: "OpenClaw", protocol: "OpenAI" },
  { id: "hermes", label: "Hermes Agent", protocol: "OpenAI" },
  { id: "kimi", label: "Kimi Code", protocol: "OpenAI" },
  { id: "mcode", label: "MiniMax Code", protocol: "OpenAI" },
  { id: "grokbuild", label: "Grok Build", protocol: "Responses" },
  { id: "copilot", label: "GitHub Copilot CLI", protocol: "OpenAI BYOK" },
  { id: "zcode", label: "ZCode", protocol: "Anthropic" },
] as const;

type SyncTargetId = (typeof SYNC_TARGET_APPS)[number]["id"];

const SYNC_APP_LABELS: Record<string, string> = Object.fromEntries(
  SYNC_TARGET_APPS.map((item) => [item.id, item.label]),
);

export function QoderHubPage() {
  const queryClient = useQueryClient();
  const { theme } = useTheme();
  const { data: appSettings } = useSettingsQuery();
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  const [busyAction, setBusyAction] = useState<
    "start" | "stop" | "restart" | "sync" | null
  >(null);
  const [session, setSession] = useState<QoderHubPanelSession | null>(null);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [iframeNonce, setIframeNonce] = useState(0);

  // Sync dialog
  const [syncDialogOpen, setSyncDialogOpen] = useState(false);
  const [selectedApps, setSelectedApps] = useState<string[]>([
    "claude",
    "codex",
    "opencode",
  ]);
  const [syncModel, setSyncModel] = useState("Qwen3.8-Max");

  // Settings & logs dialog
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [logsOpen, setLogsOpen] = useState(false);
  const [logsText, setLogsText] = useState("");
  const [logsLoading, setLogsLoading] = useState(false);
  const [copiedField, setCopiedField] = useState<string | null>(null);

  // Local settings form state
  const [formEnabled, setFormEnabled] = useState(true);
  const [formPort, setFormPort] = useState("8790");
  const [formLan, setFormLan] = useState(false);
  const [formDefaultModel, setFormDefaultModel] = useState("Qwen3.8-Max");
  const [formProxyUrl, setFormProxyUrl] = useState("");
  const [savingSettings, setSavingSettings] = useState(false);

  const {
    data: status,
    isLoading,
    refetch: refetchStatus,
  } = useQuery<QoderHubStatus>({
    queryKey: ["qoder-hub", "status"],
    queryFn: () => qoderHubApi.getStatus(),
    refetchInterval: 5000,
  });

  const pushBridgePayload = useCallback(
    (sess: QoderHubPanelSession | null) => {
      const target = iframeRef.current?.contentWindow;
      if (!target || !sess) return;
      try {
        const origin = new URL(sess.dashboardUrl).origin;
        target.postMessage(
          {
            type: "ccswitch-qoder-hub-bridge",
            token: sess.panelToken,
            theme,
          },
          origin,
        );
      } catch {
        // Ignore cross-origin timing races before iframe finishes initial load
      }
    },
    [theme],
  );

  // Obtain panel session whenever gateway is running
  const refreshSession = useCallback(async (autoStart = false) => {
    try {
      setSessionError(null);
      const next = await qoderHubApi.getPanelSession(autoStart);
      setSession(next);
      return next;
    } catch (error) {
      const msg = extractErrorMessage(error) || "无法连接内置 Qoder Hub 看板";
      setSessionError(msg);
      return null;
    }
  }, []);

  useEffect(() => {
    if (status?.running) {
      if (!session || session.port !== status.port) {
        void refreshSession(false);
      }
    } else if (status && !status.running) {
      setSession(null);
    }
  }, [status?.running, status?.port, session, refreshSession]);

  // Push theme updates into active iframe
  useEffect(() => {
    pushBridgePayload(session);
  }, [theme, session, pushBridgePayload]);

  // Listen for bridge messages from the embedded dashboard iframe
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (!iframeRef.current || event.source !== iframeRef.current.contentWindow) {
        return;
      }
      const data = event.data;
      if (!data || typeof data !== "object") return;
      if (data.type === "ccswitch-qoder-hub-ready") {
        pushBridgePayload(session);
      } else if (
        data.type === "ccswitch-open-external" &&
        typeof data.url === "string"
      ) {
        void settingsApi.openExternal(data.url).catch((error) => {
          toast.error("打开外部链接失败", {
            description: extractErrorMessage(error) || data.url,
          });
        });
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [session, pushBridgePayload]);

  const handleStart = async () => {
    setBusyAction("start");
    try {
      await qoderHubApi.start();
      await refetchStatus();
      const next = await refreshSession(false);
      if (next) setIframeNonce((n) => n + 1);
      toast.success("Qoder Hub 网关已启动");
    } catch (error) {
      toast.error("启动 Qoder Hub 失败", {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleStop = async () => {
    setBusyAction("stop");
    try {
      await qoderHubApi.stop();
      setSession(null);
      await refetchStatus();
      toast.success("Qoder Hub 网关已停止");
    } catch (error) {
      toast.error("停止 Qoder Hub 失败", {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setBusyAction(null);
    }
  };

  const handleRestart = async () => {
    setBusyAction("restart");
    try {
      await qoderHubApi.restart();
      await refetchStatus();
      const next = await refreshSession(false);
      if (next) setIframeNonce((n) => n + 1);
      toast.success("Qoder Hub 网关已重启");
    } catch (error) {
      toast.error("重启 Qoder Hub 失败", {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setBusyAction(null);
    }
  };

  const visibleAppsMap = (appSettings?.visibleApps ?? {}) as Partial<VisibleApps>;
  const isAppVisibleInSidebar = (id: SyncTargetId) =>
    visibleAppsMap[id as keyof VisibleApps] === true;

  const sortedSyncApps = [...SYNC_TARGET_APPS].sort((a, b) => {
    const aSynced = status?.syncedApps?.includes(a.id) ? 1 : 0;
    const bSynced = status?.syncedApps?.includes(b.id) ? 1 : 0;
    if (aSynced !== bSynced) return bSynced - aSynced;
    const aVis = isAppVisibleInSidebar(a.id) ? 1 : 0;
    const bVis = isAppVisibleInSidebar(b.id) ? 1 : 0;
    return bVis - aVis;
  });

  const openSyncDialog = () => {
    setSyncModel(status?.defaultModel || "Qwen3.8-Max");
    const defaultSet = new Set<string>(status?.syncedApps ?? []);
    for (const item of SYNC_TARGET_APPS) {
      if (isAppVisibleInSidebar(item.id)) {
        defaultSet.add(item.id);
      }
    }
    if (defaultSet.size === 0) {
      defaultSet.add("claude");
      defaultSet.add("codex");
      defaultSet.add("opencode");
    }
    setSelectedApps(Array.from(defaultSet));
    setSyncDialogOpen(true);
  };

  const handleSyncProviders = async () => {
    if (selectedApps.length === 0) {
      toast.error("请至少选择一个目标应用");
      return;
    }
    setBusyAction("sync");
    try {
      const res = await qoderHubApi.syncProviders(selectedApps, syncModel);
      for (const app of res.syncedApps) {
        await queryClient.invalidateQueries({ queryKey: ["providers", app] });
      }
      await refetchStatus();
      setSyncDialogOpen(false);
      const syncedLabels = res.syncedApps.map(
        (id) => SYNC_APP_LABELS[id] ?? id,
      );
      if (res.failedApps.length > 0) {
        toast.warning("部分应用同步完成", {
          description: `已同步：${syncedLabels.join("、")}；失败：${res.failedApps.join("；")}`,
        });
      } else {
        toast.success("已同步 Qoder Hub 到 CC Switch 供应商", {
          description: `已更新 ${syncedLabels.length} 个应用：${syncedLabels.join("、")}（默认模型：${res.defaultModel}）`,
        });
      }
    } catch (error) {
      toast.error("同步供应商失败", {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setBusyAction(null);
    }
  };

  const openSettingsDialog = () => {
    if (status) {
      setFormEnabled(status.enabled);
      setFormPort(String(status.port));
      setFormLan(status.lan);
      setFormDefaultModel(status.defaultModel);
      setFormProxyUrl(status.proxyUrl ?? "");
    }
    setSettingsOpen(true);
  };

  const handleSaveSettings = async (regenerateApiKey = false) => {
    const parsedPort = Number.parseInt(formPort.trim(), 10);
    if (!Number.isFinite(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      toast.error("端口号需为 1024–65535 之间的整数");
      return;
    }
    setSavingSettings(true);
    try {
      await qoderHubApi.updateConfig({
        enabled: formEnabled,
        port: parsedPort,
        lan: formLan,
        defaultModel: formDefaultModel.trim() || "Qwen3.8-Max",
        proxyUrl: formProxyUrl.trim(),
        regenerateApiKey,
      });
      await queryClient.invalidateQueries({ queryKey: ["providers"] });
      await refetchStatus();
      const next = await refreshSession(false);
      if (next) setIframeNonce((n) => n + 1);
      toast.success(
        regenerateApiKey
          ? "已重置 API Key 并同步刷新已关联供应商"
          : "设置已保存（已关联供应商已自动联动更新）",
      );
      if (!regenerateApiKey) {
        setSettingsOpen(false);
      }
    } catch (error) {
      toast.error("保存设置失败", {
        description: extractErrorMessage(error) || undefined,
      });
    } finally {
      setSavingSettings(false);
    }
  };

  const handleOpenLogs = async () => {
    setLogsOpen(true);
    setLogsLoading(true);
    try {
      const content = await qoderHubApi.getLogs(250);
      setLogsText(content || "（暂无日志输出）");
    } catch (error) {
      setLogsText(`读取日志失败：${extractErrorMessage(error)}`);
    } finally {
      setLogsLoading(false);
    }
  };

  const handleCopyText = async (field: string, value: string, label: string) => {
    if (!value) return;
    try {
      await navigator.clipboard.writeText(value);
      setCopiedField(field);
      setTimeout(
        () => setCopiedField((cur) => (cur === field ? null : cur)),
        1800,
      );
      toast.success(`已复制 ${label}`);
    } catch {
      toast.error("复制失败");
    }
  };

  const toggleSyncApp = (id: string) => {
    setSelectedApps((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    );
  };

  const isRunning = Boolean(status?.running);
  const busy = busyAction !== null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <AppPageHeader
        icon={<Radio className="h-5 w-5" strokeWidth={1.5} />}
        title="Qoder Hub"
        titleExtra={
          <div className="flex items-center gap-1.5 ps-1">
            <Badge
              variant="outline"
              className="h-5 gap-1.5 px-2 text-badge font-medium"
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  isRunning ? "bg-emerald-500" : "bg-fg-3/50"
                }`}
              />
              {isLoading
                ? "检测中"
                : isRunning
                  ? `运行中 :${status?.port ?? 8790}`
                  : "已停止"}
            </Badge>
            {isRunning && status?.accountCount != null && (
              <Badge
                variant="outline"
                className="h-5 px-2 text-badge font-normal text-fg-2"
              >
                账号 {status.enabledAccountCount ?? 0}/{status.accountCount}
              </Badge>
            )}
          </div>
        }
        actions={
          <>
            {isRunning ? (
              <>
                <HoverTip content="重启内置网关">
                  <Button
                    variant="quiet"
                    size="icon-compact"
                    disabled={busy}
                    onClick={() => void handleRestart()}
                    aria-label="重启 Qoder Hub"
                  >
                    <RotateCw
                      className={`h-4 w-4 ${busyAction === "restart" ? "animate-spin" : ""}`}
                    />
                  </Button>
                </HoverTip>
                <HoverTip content="停止内置网关">
                  <Button
                    variant="quiet"
                    size="icon-compact"
                    disabled={busy}
                    onClick={() => void handleStop()}
                    aria-label="停止 Qoder Hub"
                  >
                    <Square className="h-3.5 w-3.5" />
                  </Button>
                </HoverTip>
              </>
            ) : (
              <Button
                variant="neutral"
                size="compact"
                disabled={busy}
                onClick={() => void handleStart()}
              >
                <Play className="h-3.5 w-3.5" />
                {busyAction === "start" ? "启动中..." : "启动网关"}
              </Button>
            )}

            <HoverTip content="查看运行日志">
              <Button
                variant="quiet"
                size="icon-compact"
                onClick={() => void handleOpenLogs()}
                aria-label="查看日志"
              >
                <FileText className="h-4 w-4" />
              </Button>
            </HoverTip>

            <HoverTip content="Qoder Hub 设置">
              <Button
                variant="quiet"
                size="icon-compact"
                onClick={openSettingsDialog}
                aria-label="Qoder Hub 设置"
              >
                <Settings2 className="h-4 w-4" />
              </Button>
            </HoverTip>

            {isRunning && status?.dashboardUrl && (
              <HoverTip content="在系统浏览器中打开看板">
                <Button
                  variant="quiet"
                  size="icon-compact"
                  onClick={() =>
                    void settingsApi.openExternal(status.dashboardUrl)
                  }
                  aria-label="在浏览器中打开"
                >
                  <ExternalLink className="h-4 w-4" />
                </Button>
              </HoverTip>
            )}

            <Button
              variant="solid"
              size="compact"
              disabled={busy}
              onClick={openSyncDialog}
            >
              <Zap className="h-3.5 w-3.5" />
              同步到供应商
            </Button>
          </>
        }
      />

      <div id="main-content" className="relative flex min-h-0 flex-1 flex-col">
        {isRunning && session ? (
          <iframe
            key={`${session.dashboardUrl}#${iframeNonce}`}
            ref={iframeRef}
            src={session.dashboardUrl}
            title="Qoder2API-Hub Dashboard"
            onLoad={() => pushBridgePayload(session)}
            className="h-full w-full flex-1 border-0 bg-app"
          />
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center gap-4 px-6 text-center">
            <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-border bg-surface text-fg-2">
              <Radio className="h-6 w-6" strokeWidth={1.5} />
            </div>
            <div className="max-w-md space-y-1.5">
              <h2 className="text-base font-semibold text-fg-1">
                {isRunning
                  ? "正在连接 Qoder Hub 看板..."
                  : "内置 Qoder Hub 网关尚未运行"}
              </h2>
              <p className="text-body text-fg-2">
                {isRunning
                  ? sessionError || "正在完成自动鉴权桥接，请稍候。"
                  : "启动后可直接在此管理国内/国际双区 Qoder 多账号、OAuth 登录、每日签到与风控状态，并一键同步为 Claude Code / Codex / OpenCode 供应商。"}
              </p>
            </div>

            {(status?.lastError || sessionError) && (
              <pre className="max-h-40 w-full max-w-xl overflow-auto rounded-lg border border-danger/30 bg-danger/5 p-3 text-left text-xs text-danger whitespace-pre-wrap">
                {sessionError || status?.lastError}
              </pre>
            )}

            <div className="flex items-center gap-2">
              {!isRunning ? (
                <Button
                  variant="solid"
                  size="regular"
                  disabled={busy}
                  onClick={() => void handleStart()}
                >
                  <Play className="h-4 w-4" />
                  {busyAction === "start" ? "正在启动..." : "启动 Qoder Hub"}
                </Button>
              ) : (
                <Button
                  variant="solid"
                  size="regular"
                  onClick={() => void refreshSession(false)}
                >
                  <RefreshCw className="h-4 w-4" />
                  重试连接看板
                </Button>
              )}
              <Button
                variant="neutral"
                size="regular"
                onClick={() => void handleOpenLogs()}
              >
                <FileText className="h-4 w-4" />
                查看日志
              </Button>
            </div>
          </div>
        )}
      </div>

      {/* 一键同步到 CC Switch 供应商 */}
      <Dialog open={syncDialogOpen} onOpenChange={setSyncDialogOpen}>
        <DialogContent className="max-w-xl max-h-[85vh] overflow-hidden">
          <DialogHeader className="border-b border-border/60 pb-4">
            <DialogTitle>同步 Qoder Hub 到 CC Switch 供应商</DialogTitle>
            <DialogDescription className="leading-relaxed">
              所有客户端配置均由 CC Switch 统一管理。会在所选应用中创建或更新「Qoder Hub (内置网关)」卡片（不自动覆盖你当前正在使用的供应商）；后续修改端口或重置 Key 时会自动联动刷新已同步的卡片。
            </DialogDescription>
          </DialogHeader>

          <div className="min-h-0 flex-auto overflow-y-auto px-6 py-4 space-y-5">
            <div className="space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <Label>同步目标应用（已选 {selectedApps.length}/{SYNC_TARGET_APPS.length}）</Label>
                <div className="flex items-center gap-1.5">
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    onClick={() => {
                      const visible = SYNC_TARGET_APPS.filter((item) =>
                        isAppVisibleInSidebar(item.id),
                      ).map((item) => item.id);
                      setSelectedApps(
                        visible.length > 0
                          ? visible
                          : ["claude", "codex", "opencode"],
                      );
                    }}
                  >
                    仅侧栏已启用
                  </Button>
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    onClick={() =>
                      setSelectedApps(SYNC_TARGET_APPS.map((item) => item.id))
                    }
                  >
                    全选
                  </Button>
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    onClick={() => setSelectedApps([])}
                  >
                    清空
                  </Button>
                </div>
              </div>

              <div className="grid grid-cols-1 gap-2 rounded-lg border border-border/80 bg-app/60 p-3.5 sm:grid-cols-2">
                {sortedSyncApps.map((item) => {
                  const synced = status?.syncedApps?.includes(item.id) ?? false;
                  const visible = isAppVisibleInSidebar(item.id);
                  return (
                    <label
                      key={item.id}
                      className="flex cursor-pointer items-center justify-between gap-2 rounded-md border border-transparent px-2 py-1.5 text-body text-fg-1 transition-colors hover:border-border/70 hover:bg-surface/80"
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        <Checkbox
                          checked={selectedApps.includes(item.id)}
                          onCheckedChange={() => toggleSyncApp(item.id)}
                        />
                        <span className="min-w-0">
                          <span className="block truncate font-medium leading-tight">
                            {item.label}
                          </span>
                          <span className="block text-[11px] text-fg-3">
                            {item.protocol}
                            {visible ? " · 侧栏已显示" : ""}
                          </span>
                        </span>
                      </span>
                      {synced && (
                        <Badge
                          variant="outline"
                          className="h-5 shrink-0 border-emerald-500/40 bg-emerald-500/10 px-1.5 text-[10px] font-medium text-emerald-600 dark:text-emerald-400"
                        >
                          已同步
                        </Badge>
                      )}
                    </label>
                  );
                })}
              </div>
            </div>

            <div className="space-y-2">
              <Label htmlFor="qoder-hub-sync-model">默认模型名</Label>
              <Input
                id="qoder-hub-sync-model"
                value={syncModel}
                onChange={(e) => setSyncModel(e.target.value)}
                placeholder="例如 Qwen3.8-Max 或 Qwen3.8-Flash"
              />
              <p className="text-caption leading-relaxed text-fg-3">
                多模型应用（OpenCode / DSH / Pi / OpenClaw / Hermes / Kimi / Copilot 等）会自动拉取网关全部可用模型；单模型应用使用此默认模型。
              </p>
            </div>

            <div className="space-y-2 rounded-lg border border-border/80 bg-app/50 px-4 py-3">
              <div className="text-caption font-medium text-fg-1">
                其他外部客户端接入信息（Cherry Studio / Cursor / Cline / Chatbox 等）
              </div>
              <div className="grid gap-1.5 text-xs">
                {[
                  {
                    key: "openai-url",
                    label: "OpenAI Base URL",
                    value: status?.baseUrl ?? `http://127.0.0.1:${status?.port ?? 8790}/v1`,
                  },
                  {
                    key: "anthropic-url",
                    label: "Anthropic Base URL",
                    value: status?.anthropicBaseUrl ?? `http://127.0.0.1:${status?.port ?? 8790}`,
                  },
                  {
                    key: "sync-api-key",
                    label: "API Key",
                    value: status?.apiKey ?? "",
                  },
                ].map((row) => (
                  <div
                    key={row.key}
                    className="flex items-center justify-between gap-2 rounded bg-surface/80 px-2.5 py-1.5"
                  >
                    <span className="shrink-0 text-fg-3">{row.label}</span>
                    <code className="min-w-0 flex-1 truncate text-right font-mono text-[11px] text-fg-1">
                      {row.value || "-"}
                    </code>
                    <Button
                      type="button"
                      variant="quiet"
                      size="icon-compact"
                      className="h-6 w-6 shrink-0"
                      onClick={() =>
                        void handleCopyText(row.key, row.value, row.label)
                      }
                      aria-label={`复制 ${row.label}`}
                    >
                      {copiedField === row.key ? (
                        <Check className="h-3.5 w-3.5 text-emerald-500" />
                      ) : (
                        <Copy className="h-3.5 w-3.5" />
                      )}
                    </Button>
                  </div>
                ))}
              </div>
            </div>
          </div>

          <DialogFooter className="border-t border-border/60 pt-4">
            <Button
              variant="neutral"
              onClick={() => setSyncDialogOpen(false)}
              disabled={busyAction === "sync"}
            >
              取消
            </Button>
            <Button
              variant="solid"
              disabled={busyAction === "sync" || selectedApps.length === 0}
              onClick={() => void handleSyncProviders()}
            >
              {busyAction === "sync"
                ? "同步中..."
                : `同步选中的 ${selectedApps.length} 个应用`}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 设置对话框 */}
      <Dialog open={settingsOpen} onOpenChange={setSettingsOpen}>
        <DialogContent className="max-w-xl max-h-[85vh] overflow-hidden">
          <DialogHeader className="border-b border-border/60 pb-4">
            <DialogTitle>Qoder Hub 托管设置</DialogTitle>
            <DialogDescription className="leading-relaxed">
              调整端口、局域网共享或代理后，若网关正在运行将自动重启生效。
            </DialogDescription>
          </DialogHeader>

          <div className="min-h-0 flex-auto overflow-y-auto px-6 py-4 space-y-5">
            <div className="flex items-center justify-between gap-4 rounded-lg border border-border/80 bg-app/50 px-4 py-3">
              <div className="min-w-0 space-y-1">
                <Label className="block">随 CC Switch 启动自动运行</Label>
                <p className="text-caption leading-relaxed text-fg-3">
                  打开 CC Switch 时后台自动启动 Qoder Hub（含定时签到保活），退出时自动关闭。
                </p>
              </div>
              <Switch
                checked={formEnabled}
                onCheckedChange={setFormEnabled}
              />
            </div>

            <div className="grid grid-cols-2 gap-4">
              <div className="space-y-2">
                <Label htmlFor="qoder-hub-port">监听端口</Label>
                <Input
                  id="qoder-hub-port"
                  type="number"
                  min={1024}
                  max={65535}
                  value={formPort}
                  onChange={(e) => setFormPort(e.target.value)}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="qoder-hub-model">默认同步模型</Label>
                <Input
                  id="qoder-hub-model"
                  value={formDefaultModel}
                  onChange={(e) => setFormDefaultModel(e.target.value)}
                />
              </div>
            </div>

            <div className="flex items-center justify-between gap-4 rounded-lg border border-border/80 bg-app/50 px-4 py-3">
              <div className="min-w-0 space-y-1">
                <Label className="block">允许局域网访问（--lan）</Label>
                <p className="text-caption leading-relaxed text-fg-3">
                  开启后监听 0.0.0.0，局域网内其他设备可通过 API Key 调用。
                </p>
              </div>
              <Switch checked={formLan} onCheckedChange={setFormLan} />
            </div>

            <div className="space-y-2">
              <Label htmlFor="qoder-hub-proxy">
                出口代理（留空则继承 CC Switch 全局代理）
              </Label>
              <Input
                id="qoder-hub-proxy"
                value={formProxyUrl}
                onChange={(e) => setFormProxyUrl(e.target.value)}
                placeholder={
                  status?.effectiveProxyUrl
                    ? `当前继承：${status.effectiveProxyUrl}`
                    : "例如 http://127.0.0.1:7897（TUN 模式无需填写）"
                }
              />
            </div>

            <div className="space-y-2">
              <Label>内置网关 API Key</Label>
              <div className="flex items-center gap-2">
                <Input
                  readOnly
                  value={status?.apiKey ?? ""}
                  className="min-w-0 flex-1 font-mono text-xs"
                />
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  className="shrink-0"
                  onClick={() =>
                    void handleCopyText(
                      "settings-api-key",
                      status?.apiKey ?? "",
                      "内置网关 API Key",
                    )
                  }
                >
                  {copiedField === "settings-api-key" ? (
                    <Check className="h-3.5 w-3.5" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  {copiedField === "settings-api-key" ? "已复制" : "复制"}
                </Button>
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  className="shrink-0"
                  disabled={savingSettings}
                  onClick={() => void handleSaveSettings(true)}
                >
                  重置
                </Button>
              </div>
            </div>

            <div className="space-y-1.5 rounded-lg border border-border/80 bg-app/50 px-4 py-3 text-caption text-fg-2">
              <div className="flex items-center justify-between gap-2">
                <span className="font-medium text-fg-1">运行环境信息</span>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  onClick={() => void qoderHubApi.openDataDir()}
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  打开数据目录
                </Button>
              </div>
              <div
                className="truncate font-mono text-[11px] leading-relaxed"
                title={status?.pythonPath || ""}
              >
                Python: {status?.pythonPath || "未找到"}
              </div>
              <div
                className="truncate font-mono text-[11px] leading-relaxed"
                title={status?.dataDir || ""}
              >
                Data: {status?.dataDir || "-"}
              </div>
            </div>
          </div>

          <DialogFooter className="border-t border-border/60 pt-4">
            <Button
              variant="neutral"
              onClick={() => setSettingsOpen(false)}
              disabled={savingSettings}
            >
              取消
            </Button>
            <Button
              variant="solid"
              disabled={savingSettings}
              onClick={() => void handleSaveSettings(false)}
            >
              {savingSettings ? "保存中..." : "保存设置"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 日志对话框 */}
      <Dialog open={logsOpen} onOpenChange={setLogsOpen}>
        <DialogContent className="max-w-3xl max-h-[85vh] overflow-hidden">
          <DialogHeader className="border-b border-border/60 pb-4">
            <DialogTitle>Qoder Hub 运行日志</DialogTitle>
            <DialogDescription className="truncate font-mono text-xs">
              {status?.logPath}
            </DialogDescription>
          </DialogHeader>
          <div className="min-h-0 flex-auto overflow-hidden px-6 py-4">
            <pre className="max-h-[55vh] overflow-auto rounded-lg border border-border/80 bg-app/60 p-4 font-mono text-xs leading-relaxed text-fg-1 whitespace-pre-wrap break-all">
              {logsLoading ? "加载中..." : logsText}
            </pre>
          </div>
          <DialogFooter className="border-t border-border/60 pt-4">
            <Button
              variant="neutral"
              onClick={() => void qoderHubApi.openDataDir()}
            >
              <FolderOpen className="h-3.5 w-3.5" />
              打开目录
            </Button>
            <Button
              variant="neutral"
              disabled={logsLoading}
              onClick={() => void handleOpenLogs()}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              刷新
            </Button>
            <Button variant="solid" onClick={() => setLogsOpen(false)}>
              关闭
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
