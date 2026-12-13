<#
.SYNOPSIS
    Sync upstream shuishuipingan/qoder2api-hub runtime files into CC Switch Qoder Hub
    and re-apply the embedded CC Switch theme & bridge patches in dashboard.html.

.EXAMPLE
    .\scripts\sync-qoder-hub.ps1
    .\scripts\sync-qoder-hub.ps1 -TargetDir ".\release\CC-Switch-Qoder\qoder-hub"
#>
param(
    [string]$RepoUrl = "https://github.com/shuishuipingan/qoder2api-hub.git",
    [string]$TargetDir = "",
    [string]$TempRoot = ""
)

$ErrorActionPreference = "Stop"
if (-not $TempRoot) {
    $TempRoot = Join-Path ([System.IO.Path]::GetTempPath()) "cc-switch-qoder-sync"
}
$RepoRoot = Split-Path -Parent $PSScriptRoot
$DefaultTarget = Join-Path $RepoRoot "src-tauri\resources\qoder-hub"
$Targets = @($DefaultTarget)
if ($TargetDir) {
    $Targets += $TargetDir
}
$ReleaseTarget = Join-Path $RepoRoot "release\CC-Switch-Qoder\qoder-hub"
if ((Test-Path $ReleaseTarget) -and ($Targets -notcontains $ReleaseTarget)) {
    $Targets += $ReleaseTarget
}

New-Item -ItemType Directory -Force -Path $TempRoot | Out-Null
$SrcDir = Join-Path $TempRoot "qoder2api-hub"
if (Test-Path $SrcDir) {
    Remove-Item -Recurse -Force $SrcDir
}

Write-Host "[1/3] Cloning latest qoder2api-hub..."
git clone --depth 1 $RepoUrl $SrcDir
if ($LASTEXITCODE -ne 0) {
    throw "Failed to clone $RepoUrl (if you have a stale git proxy, try: git -c http.proxy= -c https.proxy= ...)"
}

$ThemeOverrideSnippet = @'
<style id="ccswitch-theme-override">
/* Match CC Switch v7 color palette (src/index.css) in both light and dark themes */
:root {
  --bg-secondary: #ffffff;
  --bg-primary: #f5f5f7;
  --bg-tertiary: #efeff2;
  --bg-quinary: #f5f5f7;
  --text-primary: #18181b;
  --text-secondary: #52525b;
  --text-tertiary: #65656e;
  --text-quaternary: #a1a1aa;
  --border-color: #e4e4e7;
  --border-hover: #cfcfd6;
  --primary-color: #f97316;
  --primary-active: #ea620a;
  --viz-success: #16a34a;
  --viz-failure: #dc2626;
  --amber-color: #d97706;
  --bg: #ffffff;
  --panel: #ffffff;
  --panel2: #f5f5f7;
  --panel3: #efeff2;
  --fg: #18181b;
  --dim: #52525b;
  --dim-light: #65656e;
  --line: #e4e4e7;
  --line-hover: #cfcfd6;
  --accent: #f97316;
  --accent-hover: #ea620a;
  --accent-text: #c2410c;
  --accent-soft: #fff1e6;
  --accent2: #16a34a;
  --accent2-soft: #e8f7ee;
  --warn: #d97706;
  --warn-soft: #fef3c7;
  --think: #7c3aed;
  --think-soft: #f2ecfe;
  --bad: #dc2626;
  --bad-soft: #fee2e2;
  --header-bg: rgba(255, 255, 255, 0.94);
  --grad-panel: none;
  --ring: 0 0 0 2px rgba(249, 115, 22, 0.35);
  --shadow-sm: 0 1px 2px rgba(16, 24, 40, 0.06);
  --shadow: 0 1px 2px rgba(16, 24, 40, 0.06);
  --shadow-card: 0 1px 2px rgba(16, 24, 40, 0.05);
  --shadow-md: 0 4px 12px rgba(16, 24, 40, 0.08), 0 1px 3px rgba(16, 24, 40, 0.06);
  color-scheme: light;
}
html[data-theme="dark"] {
  --bg-secondary: #1c1c1e;
  --bg-primary: #26262a;
  --bg-tertiary: #313136;
  --bg-quinary: #222226;
  --text-primary: #e4e4e7;
  --text-secondary: #ababb3;
  --text-tertiary: #9a9aa2;
  --text-quaternary: #6f6f77;
  --border-color: #3e3e46;
  --border-hover: #4a4a52;
  --primary-color: #ea580c;
  --primary-active: #fb923c;
  --viz-success: #4ade80;
  --viz-failure: #f87171;
  --amber-color: #fbbf24;
  --bg: #1c1c1e;
  --panel: #26262a;
  --panel2: #2e2e33;
  --panel3: #313136;
  --fg: #e4e4e7;
  --dim: #ababb3;
  --dim-light: #9a9aa2;
  --line: #3e3e46;
  --line-hover: #4a4a52;
  --accent: #ea580c;
  --accent-hover: #f06d1f;
  --accent-text: #fb923c;
  --accent-soft: rgba(249, 115, 21, 0.14);
  --accent2: #4ade80;
  --accent2-soft: rgba(74, 222, 128, 0.14);
  --warn: #fbbf24;
  --warn-soft: rgba(251, 191, 36, 0.14);
  --think: #b5a6e3;
  --think-soft: rgba(139, 116, 214, 0.14);
  --bad: #f87171;
  --bad-soft: rgba(248, 113, 113, 0.14);
  --header-bg: rgba(28, 28, 30, 0.94);
  --grad-panel: none;
  --ring: 0 0 0 2px rgba(216, 120, 58, 0.38);
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
  --shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.28);
  --shadow-md: 0 4px 12px rgba(0, 0, 0, 0.45);
  color-scheme: dark;
}
body, html[data-theme="dark"] body { background: var(--bg-secondary) !important; background-image: none !important; color: var(--text-primary) !important; }
body > header { background: var(--header-bg) !important; border-bottom: 1px solid var(--border-color) !important; }
.main-nav { background: var(--bg-primary) !important; border: 1px solid var(--border-color) !important; box-shadow: none !important; }
html[data-theme="dark"] .main-nav { background: #161618 !important; }
.main-nav-btn { color: var(--text-secondary) !important; }
.main-nav-btn:hover { background: var(--bg-tertiary) !important; color: var(--text-primary) !important; }
.main-nav-btn.active, html[data-theme="dark"] .main-nav-btn.active { background: var(--bg-secondary) !important; color: var(--text-primary) !important; box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12) !important; }
html[data-theme="dark"] .main-nav-btn.active { background: #313136 !important; color: #e4e4e7 !important; box-shadow: inset 0 0 0 1px #4a4a52 !important; }
.main-page > section, .card, .stat-panel, .stat-kpi, .insight-card, .cache-card, .realm-card, .cp-page .cp-panel, .cp-exit-section #cardGatewayCtrl, .cp-exit-section #schedulerBar { background: var(--panel) !important; background-image: none !important; border: 1px solid var(--border-color) !important; box-shadow: var(--shadow-card) !important; }
html[data-theme="dark"] .modal, html[data-theme="dark"] .modal-box, html[data-theme="dark"] .theme-dropdown, html[data-theme="dark"] dialog { background: #2e2e33 !important; border-color: #3e3e46 !important; }
.modal, .modal-box, .theme-dropdown, dialog { background: #ffffff !important; border-color: #e4e4e7 !important; }
button.primary, #pageGateway .cp-primaryAction, .range-btn.active, .realm-pill.active, .cp-exit-section .range-btn.active, #panelGate .cp-login-form > button, button:not(.sec):not(.danger):not(.range-btn):not(.theme-btn):not(.main-nav-btn):not(.cp-ghostAction):not(.cp-panelLink):not(.cp-quickLink):not(.cp-chart-bar):not(.page-nav-top):not(.key-action-btn):not(.toggle-realm-btn):not(.rt-icon-btn):not(.rt-add-member) { background: var(--accent) !important; border-color: transparent !important; color: #ffffff !important; }
button.primary:hover, #pageGateway .cp-primaryAction:hover, .range-btn.active:hover, .realm-pill.active:hover, #panelGate .cp-login-form > button:hover, button:not(.sec):not(.danger):not(.range-btn):not(.theme-btn):not(.main-nav-btn):not(.cp-ghostAction):not(.cp-panelLink):not(.cp-quickLink):not(.cp-chart-bar):not(.page-nav-top):not(.key-action-btn):not(.toggle-realm-btn):not(.rt-icon-btn):not(.rt-add-member):hover { background: var(--accent-hover) !important; border-color: transparent !important; color: #ffffff !important; }
button.sec, .key-action-btn, .theme-btn { background: var(--panel) !important; color: var(--text-primary) !important; border: 1px solid var(--border-hover) !important; }
button.sec:hover, .key-action-btn:hover, .theme-btn:hover { background: var(--bg-tertiary) !important; border-color: var(--border-hover) !important; }
button.danger { background: var(--bad) !important; border-color: transparent !important; color: #ffffff !important; }
a, .login-link { color: var(--accent-text) !important; }
html[data-theme="dark"] .badge.s { color: #fb923c !important; background: rgba(249, 115, 21, 0.14) !important; border-color: rgba(249, 115, 21, 0.32) !important; }
.page-nav-item.active { background: var(--accent-soft) !important; color: var(--accent-text) !important; border-color: var(--accent) !important; }
.realm-card.active { border-color: var(--accent) !important; box-shadow: 0 0 0 1px var(--accent) !important; }
input:focus, select:focus, textarea:focus { border-color: var(--accent) !important; box-shadow: var(--ring) !important; outline: none !important; }
:focus-visible { outline: 2px solid var(--accent) !important; outline-offset: 2px; }
</style>
'@

$BridgeSnippet = @'
<script>
/* CC Switch embedded bridge: auto-auth, theme sync, hide redundant Agents tab, and external OAuth link handoff */
(function(){
  if (!window.parent || window.parent === window) return;

  // Client configuration is owned by CC Switch — hide Qoder Hub's built-in "智能体配置" tab when embedded
  try {
    var style = document.createElement('style');
    style.textContent = '#btnNavAgents, #pageAgents, [onclick*="switchMainTab(\'agents\')"], [onclick*="switchMainTab(\\"agents\\")"] { display: none !important; }';
    (document.head || document.documentElement).appendChild(style);
    if (localStorage.getItem('qd-main-tab') === 'agents') {
      localStorage.setItem('qd-main-tab', 'gateway');
    }
  } catch(e) {}
  if (typeof switchMainTab === 'function') {
    var origSwitchMainTab = switchMainTab;
    switchMainTab = function(tab){
      if (tab === 'agents') tab = 'gateway';
      return origSwitchMainTab.call(this, tab);
    };
  }

  function isExternalHttpUrl(raw){
    try {
      var u = new URL(raw, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      var h = (u.hostname || '').toLowerCase();
      return h !== '127.0.0.1' && h !== 'localhost' && h !== '::1';
    } catch(e) {
      return false;
    }
  }

  var origOpen = window.open;
  window.open = function(url, target, features){
    if (typeof url === 'string' && isExternalHttpUrl(url)) {
      window.parent.postMessage({ type: 'ccswitch-open-external', url: url }, '*');
      return null;
    }
    return origOpen ? origOpen.apply(window, arguments) : null;
  };

  document.addEventListener('click', function(evt){
    var anchor = evt.target && evt.target.closest ? evt.target.closest('a[href]') : null;
    if (!anchor) return;
    var href = anchor.getAttribute('href') || '';
    if (isExternalHttpUrl(href)) {
      evt.preventDefault();
      window.parent.postMessage({ type: 'ccswitch-open-external', url: anchor.href }, '*');
    }
  }, true);

  var bridgeAuthedAt = 0;
  if (typeof panelNeedsLogin === 'function') {
    var origPanelNeedsLogin = panelNeedsLogin;
    panelNeedsLogin = function(){
      if (PANEL_TOKEN && PANEL_READY && (Date.now() - bridgeAuthedAt) < 8000) {
        if (typeof panelHideGate === 'function') panelHideGate();
        return;
      }
      window.parent.postMessage({ type: 'ccswitch-qoder-hub-ready' }, '*');
      return origPanelNeedsLogin.apply(this, arguments);
    };
  }

  window.addEventListener('message', function(evt){
    if (evt.source !== window.parent) return;
    var msg = evt.data;
    if (!msg || msg.type !== 'ccswitch-qoder-hub-bridge') return;
    if (msg.theme && typeof window.applyTheme === 'function') {
      window.applyTheme(msg.theme);
    }
    if (msg.token && typeof msg.token === 'string') {
      bridgeAuthedAt = Date.now();
      PANEL_TOKEN = msg.token;
      if (typeof persistPanelToken === 'function') {
        persistPanelToken(PANEL_TOKEN, false);
      }
      if (typeof panelHideGate === 'function') {
        panelHideGate();
      }
      if (typeof startDashboard === 'function') {
        startDashboard();
      }
    }
  });

  function notifyReady(){
    window.parent.postMessage({ type: 'ccswitch-qoder-hub-ready' }, '*');
  }
  notifyReady();
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', notifyReady);
  }
})();
</script>
'@

Write-Host "[2/3] Copying runtime files and applying bridge patch..."
foreach ($Dest in $Targets) {
    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Copy-Item (Join-Path $SrcDir "qoder_*.py") -Destination $Dest -Force
    foreach ($File in @("dashboard.html", "baseprompt.json", "qoder_catalog_cn.json", "qoder_catalog_intl.json", "VERSION", "LICENSE")) {
        $Path = Join-Path $SrcDir $File
        if (Test-Path $Path) {
            Copy-Item $Path -Destination $Dest -Force
        }
    }
    $I18nSrc = Join-Path $SrcDir "i18n"
    if (Test-Path $I18nSrc) {
        Copy-Item $I18nSrc -Destination (Join-Path $Dest "i18n") -Recurse -Force
    }

    $DashPath = Join-Path $Dest "dashboard.html"
    $Html = Get-Content -Path $DashPath -Raw -Encoding UTF8
    $Patched = $Html
    if ($Patched -notmatch "ccswitch-theme-override") {
        $Patched = $Patched -replace "</head>", ($ThemeOverrideSnippet + "`n</head>")
    }
    if ($Patched -notmatch "ccswitch-qoder-hub-bridge") {
        $Patched = $Patched -replace "</body>", ($BridgeSnippet + "`n`n</body>")
    }
    [System.IO.File]::WriteAllText($DashPath, $Patched, [System.Text.UTF8Encoding]::new($false))
    Write-Host "  Updated: $Dest"
}

Write-Host "[3/3] Cleaning temporary clone..."
Remove-Item -Recurse -Force $SrcDir -ErrorAction SilentlyContinue
Write-Host "Done! Restart Qoder Hub inside CC Switch to load the updated gateway."
