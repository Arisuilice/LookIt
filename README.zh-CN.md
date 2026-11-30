<div align="center">
  <img src="src-tauri/icons/128x128.png" alt="LookIt 图标" width="88" height="88" />
  <h1>LookIt</h1>
  <p><strong>克制、精准的桌面端 AI Agent 任务与订阅额度灵动岛</strong></p>
  <p>
    <a href="README.md">English</a> · <strong>简体中文</strong>
  </p>
  <p>
    <img src="https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/Rust-2021-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust" />
    <img src="https://img.shields.io/badge/React-19-61DAFB?style=flat-square&logo=react&logoColor=black" alt="React 19" />
    <img src="https://img.shields.io/badge/TypeScript-5.7-3178C6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript" />
    <img src="https://img.shields.io/badge/Platform-Windows-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
  </p>
</div>

---

**LookIt** 是一款以 Windows 优先（架构具备跨平台扩展能力）的 PC 桌面端**灵动岛（Dynamic Island）**，基于 **Tauri v2 (Rust)**、**React 19**、**TypeScript**、**Tailwind CSS v4** 与 **Motion** 构建。

它常驻于屏幕顶部，以克制、低干扰的 Material Design 3 质感界面，聚合多 AI 编程工具协作时的两类核心状态：

1. **订阅额度与生命周期账本** — 统一追踪各 AI 工具的多窗口剩余额度（5 小时滑动窗口、日/周/月额度）、等宽实时刷新倒计时、订阅到期/续费提醒、重置卡/加速包库存与使用记录，以及额度回满通知。
2. **运行中 Agent 任务聚合** — 汇总本地运行中的 AI Agent 会话状态、当前步骤、耗时、工作区路径，并在任务需要人工确认（`needs_approval`）或执行失败（`failed`）时主动高亮提示。

---

## 核心特性

### 三态渐进式灵动岛
- **常驻胶囊态（`248×36` / `276×36` px）** — 仅展示最关键的信息：左侧显示运行中任务数（存在待确认任务时切换为琥珀色提示），右侧显示最紧张额度的微环形进度与最近刷新倒计时。
- **悬浮轻预览与实时提醒（`364×58` px）** — 鼠标悬浮 180 ms 触发轻态预览（防误触，避免划向浏览器标签栏时频繁弹出）；当任务进入待确认、刚完成或额度窗口回满时，自动弹出 3.2 秒轻量提醒。
- **完整面板态（最大 `448×540` px）** — 点击胶囊或按全局快捷键 `Alt + L` 展开，内置 **总览 / 任务 / 额度** 分段标签与面板内 **设置** 视图，支持深色/浅色主题、**隐私模式**（隐藏任务标题、工作区与套餐细节）以及窗口 **置顶固定（Pin）**。

### 原生 Windows 桌面体验
- **不抢占焦点** — 通过 `WS_EX_TOOLWINDOW` 与 `WS_EX_NOACTIVATE` 样式，避免出现在任务栏与 Alt-Tab 列表中，查看灵动岛时不打断 IDE 或终端输入；仅在聚焦设置/编辑输入框时按需临时解锁键盘输入。
- **精准穿透点击** — 前端通过 `ResizeObserver` 将灵动岛实际边界同步至 Rust 后台光标命中检测循环（`set_ignore_cursor_events`），胶囊外的透明区域完全穿透，不遮挡下方浏览器标签页或窗口标题栏点击。
- **灵活定位与控制** — 支持多显示器选择、顶部左/中/右锚点与垂直偏移（`0–200 px`）、**全屏自动隐藏**、系统托盘菜单与全局快捷键 `Alt + L`。

### 本地优先、只读检测与 SQLite 持久化
- **本地 SQLite 账本** — 额度配置、手动校准、重置卡记录、任务与偏好设置均持久化于本地 `lookit.db`。手动配置的额度周期到期后自动滚动刷新。
- **隐私安全只读适配器** — 仅读取本地会话元数据与白名单订阅字段，不外传凭据、密钥或提示词内容，并拒绝符号链接与 Windows Junction。Windows 下通过目录变更通知即时唤醒适配器，配合 12 秒全量对账扫描。

---

## 支持的 AI Agent 工具

| 工具 | 本地任务与会话检测 | 额度与订阅状态追踪 |
| :--- | :--- | :--- |
| **Claude / Claude Code** (`claude`) | 读取 `~/.claude/history.jsonl` 与 `~/.claude/projects` 活动；支持 Claude Code `Stop` Hook | 自动识别订阅方案（`Max 20x/5x`、`Pro`、`Team`、`Enterprise`、`API Key`、中转接口）；支持手动账本与遥测上报 |
| **Cursor** (`cursor`) | 监听 `~/.cursor/projects` 与 `%APPDATA%/Cursor/User/globalStorage` 中 Agent Worker 活动 | 只读查询 `state.vscdb` 识别会员等级与订阅状态；支持手动账本与遥测上报 |
| **ChatGPT / Codex** (`codex`) | 读取 `~/.codex/session_index.jsonl`、`history.jsonl` 与 rollout 轮次事件；支持 Codex `Stop` Hook | 自动解析本地限额窗口（5h/日/周）、套餐等级与订阅到期时间 |
| **Antigravity** (`antigravity`) | 读取桌面端/IDE/CLI 的 `conversation_summaries.db`（状态与步骤数）及 `~/.gemini/antigravity/brain` 元数据 | 支持通过官方 CLI 状态栏实时同步（`~/.lookit/antigravity-quota.json`）、导入 JSON 快照或粘贴桌面端额度 |
| **WorkBuddy** (`workbuddy`) | 读取 `~/.workbuddy/workbuddy.db` 中的会话状态、工作区与标题，并监控项目记录更新时间 | 支持手动校准与本地遥测上报 |
| **自定义工具** | 任意脚本、CLI 或 Agent 均可通过 `POST /v1/tasks/report` 上报 | 在界面中添加自定义订阅卡片，或通过 `POST /v1/quotas/update` 推送 |

---

## 本地遥测 HTTP API

LookIt 内置基于 `axum` 的本地 HTTP 服务，仅监听 `127.0.0.1:19820`，供 Agent Hook、MCP 工具或自定义脚本推送实时任务与额度更新。除 `/v1/health` 外，其余接口均需携带 `Bearer` 认证令牌（可在 **设置 → 本地认证令牌** 或 **任务 → Local Telemetry Hook** 中一键复制）。

| 请求方式与路径 | 鉴权 | 说明 |
| :--- | :---: | :--- |
| `GET /v1/health` | 无需 | 健康检查，返回 `{ "ok": true, "version": "0.1.0", "port": 19820 }` |
| `GET /v1/state` | Bearer | 获取当前 `quotas`、`tasks` 与 `settings` 快照（自动脱敏 `authToken`） |
| `POST /v1/tasks/report` | Bearer | 新增或更新任务状态（支持 `id`、`agentId`、`agentName`、`workspace`、`title`、`currentStep`、`status`、`step`、`totalSteps`、`progress`） |
| `POST /v1/quotas/update` | Bearer | 更新指定工具的额度窗口、到期日、重置卡、套餐与状态备注等字段 |

### 快速调用示例（PowerShell）

```powershell
Invoke-RestMethod -Method Post `
  -Uri 'http://127.0.0.1:19820/v1/tasks/report' `
  -Headers @{ Authorization = 'Bearer <你的认证令牌>' } `
  -ContentType 'application/json' `
  -Body '{"id":"build-1","agentId":"claude","title":"运行测试套件","currentStep":"正在执行 cargo test","status":"running","step":2,"totalSteps":3,"progress":0.66}'
```

**任务**标签页底部内置了可直接复制的 **PowerShell**、**Claude Code**（`.claude/settings.local.json`）与 **Codex**（`~/.codex/hooks.json`）接入示例，并提供一键发送测试任务按钮。

---

## Windows 下 Antigravity 额度同步

账号登录、套餐变更与额度查询均保留在 Google 官方客户端中，LookIt 提供三种合规接入方式：

1. **官方 CLI 状态栏实时同步** — 使用 `pnpm build:installer` 构建的 Windows NSIS 安装包在检测到桌面端或 CLI 时，会提供默认未勾选的 **「接入 Antigravity 额度同步（可选）」** 选项；也可随时在灵动岛 **额度 → Antigravity** 卡片中开启或断开。LookIt 会保留你原有的自定义或停用状态栏设置，并将观测结果保存于 `~/.lookit/antigravity-quota.json`。
2. **单次导入 JSON 快照** — 在 PowerShell 中导出额度文件后，在卡片内选择 **导入额度 JSON**：
   ```powershell
   agy -p /usage --output-format json | Out-File -Encoding utf8 quota.json
   ```
3. **粘贴桌面端额度** — 从 Antigravity 设置页复制模型名称与剩余百分比，点击 **粘贴桌面额度** 并确认预览即可记录。

---

## 本地开发与构建

### 环境要求
- **操作系统**：Windows 10 / 11（推荐；前端与 Tauri 架构支持后续跨平台适配）
- **Node.js**：20+ 与 `pnpm`
- **Rust**：Stable 工具链（`rustup`、`cargo`）及 MSVC C++ 生成工具、WebView2 Runtime（参见 [Tauri v2 环境要求](https://v2.tauri.app/start/prerequisites/)）

### 启动开发

```bash
# 1. 克隆仓库
git clone https://github.com/Arisuilice/LookIt.git
cd LookIt

# 2. 安装前端依赖
pnpm install

# 3. 启动完整桌面端应用（支持热更新）
pnpm tauri dev
```

如果仅需在浏览器中预览前端界面（内存态数据，不包含原生窗口穿透与本地文件扫描）：

```bash
pnpm dev
```

### 测试与打包

```bash
# TypeScript 类型检查与 Vite 生产构建
pnpm typecheck
pnpm build

# 运行 Rust 后端单元与集成测试（SQLite、额度周期滚动、HTTP 遥测、适配器）
cargo test --manifest-path src-tauri/Cargo.toml

# 仅构建桌面端可执行文件（不打包安装程序）
pnpm build:desktop

# 构建 Windows NSIS 安装程序
pnpm build:installer
```

---

## 目录结构

```text
LookIt/
├── docs/
│   └── DESIGN_SPEC.md                  # 架构设计、MD3 视觉 Token 与交互规范
├── src/                                # React 19 + TypeScript + Tailwind v4 + Motion
│   ├── components/
│   │   ├── IslandShell.tsx             # 三态灵动岛容器与实时提醒调度
│   │   ├── CompactPill.tsx             # 常驻胶囊态
│   │   ├── PeekBar.tsx                 # 悬浮轻预览与额度回满提醒
│   │   ├── ExpandedPanel.tsx           # 完整展开面板
│   │   ├── SegmentedTabs.tsx           # 总览 / 任务 / 额度 分段切换
│   │   ├── tabs/                       # OverviewTab、TasksTab、QuotasTab、SettingsView
│   │   └── common/                     # ProviderIcon、QuotaRing、QuotaBar、CopyButton
│   ├── hooks/                          # 窗口命中区域同步与 1 秒倒计时节拍
│   ├── lib/                            # Tauri IPC 封装、额度计算、Antigravity 解析
│   ├── store/useLookItStore.ts         # Zustand 状态管理
│   └── styles/                         # MD3 深浅色主题 Token 与全局样式
└── src-tauri/                          # Tauri v2 Rust 后端
    ├── tauri.conf.json                 # 窗口与打包配置
    ├── tauri.windows.conf.json         # Windows NSIS 配置
    ├── windows/installer-hooks.nsh     # 安装包可选 Antigravity CLI 钩子
    └── src/
        ├── lib.rs                      # Tauri 初始化、IPC 命令、托盘与 Alt+L 快捷键
        ├── models.rs                   # 额度、任务、设置模型与周期滚动逻辑
        ├── db.rs                       # SQLite 持久化层
        ├── telemetry_server.rs         # 本地 axum HTTP 服务（127.0.0.1:19820）
        ├── window_win.rs               # Win32 点击穿透、不抢焦点与全屏自动隐藏
        └── adapters/                   # 只读本地适配器（Claude、Cursor、Codex、Antigravity、WorkBuddy）
```

---

## 设计文档

完整的视觉 Token、交互动效、窗口工程细节与数据协议说明，请参阅 [`docs/DESIGN_SPEC.md`](docs/DESIGN_SPEC.md)。
