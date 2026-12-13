# CC Switch Qoder

<p align="center">
  <strong>将 Qoder 双区多账号反代网关以 Sidecar 方式原生集成进 CC Switch 的一站式桌面端</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Base-CC%20Switch%20v4.0.53-orange" alt="Base CC Switch" />
  <img src="https://img.shields.io/badge/Gateway-Qoder2API--Hub-blue" alt="Qoder2API-Hub" />
  <img src="https://img.shields.io/badge/Platform-Windows%20Portable-0078D6" alt="Windows Portable" />
  <img src="https://img.shields.io/badge/License-MIT-green" alt="MIT License" />
</p>

> 本项目是基于 [farion1231/cc-switch](https://github.com/farion1231/cc-switch)（MIT）与 [shuishuipingan/qoder2api-hub](https://github.com/shuishuipingan/qoder2api-hub)（MIT）打造的**非官方独立整合发行版**。无需手动部署 Python 环境、无需单独维护本地反代进程，也无需反复复制粘贴 API Key，打开桌面端即可一站式管理 Qoder 账号池并一键下发到 14 款主流 AI 编程工具。

---

## 核心特性

- **零依赖托管 Sidecar**
  - 随 CC Switch 启动自动拉起内置 `qoder_proxy.py`（Windows 无黑框），应用退出或重启时自动回收子进程树。
  - Windows 便携包内嵌官方精简版 Python 3.13 运行时，开箱即用，无需本机预装 Python（源码构建亦支持回退系统 Python）。
  - 数据目录隔离存储于 CC Switch 配置目录下的 `qoder-hub/`，自动继承全局出站代理（也支持单独覆写）。

- **深度融合的内嵌看板**
  - 左侧导航新增 **Qoder Hub** 专属入口，实时显示服务运行状态与监听端口。
  - 通过受控 `postMessage` 桥接实现**自动免密登录**、**实时同步 CC Switch 浅色/深色主题与橙色视觉体系**，以及 **OAuth 授权链接自动跳转系统默认浏览器**。
  - 内嵌模式下自动隐藏原网关中与 CC Switch 职责重叠的「智能体配置」页签，所有客户端配置文件统一交由 CC Switch 管理。

- **14 款 AI 编程应用一键同步 + 自动联动**
  - 点击右上角「同步到供应商」，按各应用原生配置格式一键创建/更新 `Qoder Hub (内置网关)` 供应商卡片，多模型客户端自动从 `/v1/models` 拉取全量模型。
  - 同步操作不会强行覆盖你当前正在使用的供应商。
  - 修改监听端口、默认模型或重置 API Key 后，自动联动刷新所有已同步的应用配置。
  - 同步弹窗内置外部客户端接入地址（OpenAI / Anthropic Base URL 与 API Key）一键复制，方便接入 Cursor、Cline、Cherry Studio、Chatbox 等任意兼容客户端。

- **防误覆写保护**
  - 便携包内置 `portable.ini`，自动关闭上游原版安装包自更新流程，避免误点更新后被覆盖回原版 CC Switch。

---

## 整体架构

```mermaid
flowchart LR
    UI["CC Switch 桌面端<br/>(Tauri 2 + React)"] -->|IPC 命令| Sidecar["Rust Sidecar 管理器<br/>(生命周期 / 配置 / 同步)"]
    Sidecar -->|托管子进程| Gateway["内置 Qoder2API-Hub<br/>(127.0.0.1:8790)"]
    UI -->|iframe + postMessage 桥接| Gateway
    Sidecar -->|一键写入供应商配置| Apps["CC Switch 托管的 14 款应用<br/>(Claude Code / Codex / OpenCode 等)"]
    Gateway -->|OpenAI / Anthropic 兼容 API| Apps
    Gateway -->|OpenAI / Anthropic 兼容 API| External["外部兼容客户端<br/>(Cursor / Cline / Cherry Studio 等)"]
```

---

## 支持一键同步的 14 款应用

| 类别 | 支持的应用 |
| :--- | :--- |
| **Claude 系列** | `Claude Code`、`Claude Desktop`（Anthropic 模型映射模式） |
| **主流 CLI / Agent** | `Codex CLI`、`OpenCode`、`DeepSeek Harness (DSH)`、`GitHub Copilot CLI`、`Grok Build` |
| **扩展编程代理** | `Kimi Code`、`MiniMax Code`、`ZCode`、`Pi`、`Oh My Pi`、`OpenClaw`、`Hermes Agent` |

---

## 快速上手（Windows 便携版）

1. 前往本仓库 [Releases](https://github.com/GamePlayer-404/cc-switch-qoder/releases) 下载最新的 `CC-Switch-Qoder-*-Windows-Portable.zip` 并解压至任意非系统目录。
2. 双击运行 `cc-switch.exe`（需 Windows 10/11 已安装 WebView2 Runtime）。
3. 点击左侧边栏 **Qoder Hub**（后台自动拉起网关并免密进入看板），在「账号」页通过 **扫描本地凭证**、**OAuth 登录** 或 **导入 PAT** 添加账号。
4. 点击右上角 **同步到供应商**，勾选目标应用并同步，随后在对应应用页面切换到 `Qoder Hub (内置网关)` 即可开始使用。

> **关于 Qoder 专有组件（`umid`）的说明**
> 本仓库源码及 Releases 便携包**不包含** Qoder 官方闭源二进制（`runtime-info.exe` / `sgsdk.dll`），也不包含任何预设账号或个人数据。日常模型推理与国内版基础功能开箱可用；如需国际版原生机器身份桥，请使用本机合法安装的官方 Qoder 桌面端，或自行将其 `resources/umid/` 目录复制到便携包运行目录的 `qoder-hub/umid/` 下。

---

## 从源码构建

### 环境要求
- Node.js 20+、`pnpm`
- Rust 1.95+（详见 `rust-toolchain.toml`）
- Windows 下支持 MSVC 或 MinGW-w64 GNU 工具链

### 构建步骤

```powershell
# 1. 安装前端依赖
pnpm install --frozen-lockfile

# 2. （可选，仅构建免 Python 的 Windows 便携包时需要）下载官方便携版 Python 3.13
.\scripts\prepare-portable-python.ps1

# 3. 类型检查与构建 Release 可执行文件
pnpm run typecheck
pnpm tauri build --no-bundle
```

### 跟进 Qoder2API-Hub 上游更新

无需重新编译 Rust 主程序，运行内置同步脚本即可拉取最新上游网关代码并自动重打内嵌桥接与主题补丁：

```powershell
.\scripts\sync-qoder-hub.ps1

# 若需同时热更新已解压的运行目录：
.\scripts\sync-qoder-hub.ps1 -TargetDir "你的便携版目录\qoder-hub"
```

---

## 核心定制文件一览

- `src-tauri/src/services/qoder_hub.rs`：Sidecar 进程生命周期、配置/日志管理与 14 应用供应商同步引擎
- `src-tauri/src/commands/qoder_hub.rs`：暴露给前端的 Tauri IPC 命令
- `src/components/qoder-hub/QoderHubPage.tsx`：Qoder Hub 内嵌看板、设置/日志弹窗与一键同步界面
- `src-tauri/resources/qoder-hub/`：内嵌 Qoder2API-Hub 源码及 CC Switch 主题/免密桥接适配
- `scripts/sync-qoder-hub.ps1`、`scripts/prepare-portable-python.ps1`：上游网关同步与便携 Python 准备脚本

---

## 致谢与开源协议

本项目基于以下优秀开源项目整合构建，严格保留双方原始 MIT 协议与版权声明：

- 主程序上游：[farion1231/cc-switch](https://github.com/farion1231/cc-switch) — [MIT License](LICENSE)
- 反代网关上游：[shuishuipingan/qoder2api-hub](https://github.com/shuishuipingan/qoder2api-hub) — [MIT License](src-tauri/resources/qoder-hub/LICENSE)

## 免责声明

本项目为非官方个人自托管整合工具，仅供技术学习与个人环境使用，**不提供任何账号、算力额度或第三方闭源组件**。使用者需自行遵守 Qoder 及各 AI 服务商的服务条款，请勿用于商业转售或任何违规用途。
