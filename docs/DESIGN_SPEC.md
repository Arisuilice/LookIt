# LookIt — Architecture & Design Specification

## 1. Overview

**LookIt** is a Windows-first (cross-platform-ready) PC desktop **Dynamic Island** (灵动岛) built with **Tauri v2 (Rust) + React 19 + TypeScript + Tailwind CSS v4 + Motion (Framer Motion)**.

It provides a calm, high-precision ambient bar anchored at the top-center of the screen with two core capabilities:
1. **Subscription Agent Quota & Lifecycle Tracking**: Unified view of remaining quota across rolling/fixed windows (e.g., 5h window, daily, weekly, monthly fast requests), exact refresh countdowns, subscription expiration/renewal dates, and **reset cards / boost packs** (重置卡/加速包) tracking & usage.
2. **Running Agent Task Progress Aggregation**: Unified live progress of running AI agents (current step, progress ratio, elapsed time, and high-priority `needs_approval` / `failed` attention alerts).

### First-Class Supported Agent Tools (Phase 1–4)
1. **Claude / Claude Code** (`claude`) — e.g., Claude Max / Pro (5h rolling window + weekly cap, reset cards / extra usage, `~/.claude` local session/history detection + Claude Code Hooks).
2. **Cursor** (`cursor`) — e.g., Cursor Pro / Ultra (monthly fast requests / pooled credits, reset/top-up packs, `%APPDATA%/Cursor/User/globalStorage` & `~/.cursor` local activity detection).
3. **ChatGPT / Codex** (`codex`) — e.g., ChatGPT Pro / Plus & Codex CLI (5h / weekly Codex quota, `~/.codex` local session/history detection + Codex hooks).
4. **Antigravity** (`antigravity`) — e.g., Antigravity AI subscription (model quota windows, reset/refresh schedule, `~/.gemini/antigravity/brain` & `conversations` local activity detection).
5. **WorkBuddy** (`workbuddy`) — local session status, workspace and title, with a manual or telemetry-fed quota ledger.
6. Plus extensible **Custom Provider** support for any additional subscription agent.

---

## 2. Visual Design System (Material Design 3 × Modern Agent Aesthetic)

Design philosophy: **"Calm Ambient Precision"** — combining **MD3 Dark-First Tonal Surface Hierarchy** with the understated precision of Claude, Cursor, Linear, and Antigravity.

### 2.1 Color Tokens (MD3 Tonal Surfaces)
Avoid harsh borders, heavy neon glows, or cluttered dashboard grids. Separate hierarchy strictly by tonal elevation and subtle 1px hairlines.

**Dark Theme (Default):**
- `--md-surface-lowest`: `#0D0F13` (Island outer shell, ~94% opacity + crisp 1px inner border `rgba(255,255,255,0.08)`)
- `--md-surface-low`: `#12151B` (Panel inner backdrop / recessed wells)
- `--md-surface-container`: `#171B23` (Quota & task cards)
- `--md-surface-container-high`: `#1F242F` (Hover states, active segmented tab, input fields)
- `--md-surface-container-highest`: `#282E3B` (Pressed / elevated chips)
- `--md-on-surface`: `#E8ECF4` (Primary text)
- `--md-on-surface-variant`: `#9AA4B6` (Secondary labels & metadata)
- `--md-outline-variant`: `rgba(255, 255, 255, 0.08)` (Hairline dividers)
- `--md-primary`: `#A8C7FA` / `--md-primary-container`: `#1C3354` (Brand accent, running accent)
- `--md-secondary`: `#D0BCFF` / `--md-secondary-container`: `#32284A` (Reset cards / boost badges)
- `--md-tertiary`: `#7BD9A8` / `--md-tertiary-container`: `#163628` (Healthy quota, completed)
- `--md-warning`: `#F4C26B` / `--md-warning-container`: `#3D2E14` (Low quota <25%, expiring ≤7d, needs approval)
- `--md-error`: `#F28B82` / `--md-error-container`: `#451C1B` (Exhausted, expired, task failed)

**Light Theme (Optional toggle in Settings):**
- Proper MD3 Light tonal counterparts (`#F8FAFD` shell, `#EFF3F8` container, `#E3E9F2` container-high, `#181C24` on-surface, dark primary `#1A56B8`).

### 2.2 Typography & Numeric Discipline
- Sans UI stack: `'Inter', 'Segoe UI Variable', 'HarmonyOS Sans SC', 'Microsoft YaHei UI', system-ui, sans-serif`
- Mono / Numeric stack: `'JetBrains Mono', 'Cascadia Mono', ui-monospace, monospace`
- **Mandatory**: Every percentage, countdown timer, step counter (`3/7`), and reset card count MUST use `font-variant-numeric: tabular-nums`.
- Strict 3-tier scale inside the island:
  - Title Medium: `14px` / weight `600` / tracking `-0.01em`
  - Body Medium: `12.5px` / weight `500`
  - Label Small: `11px` / weight `500` / muted `--md-on-surface-variant`

### 2.3 Progressive Disclosure: Three-State Dynamic Island

Use MD3 **Emphasized Decelerate** motion (`cubic-bezier(0.05, 0.7, 0.1, 1.0)`, 240–280ms) or tuned spring (`stiffness: 420, damping: 34, mass: 0.8`).

1. **State 0: Compact Pill (常驻胶囊态)**
   - Geometry: `248px × 36px` (adapts smoothly to `276px` when showing an attention badge), `border-radius: 9999px`.
   - Maximum 3 glanceable tokens (strictly anti-clutter):
     - **Left**: Agent pulse indicator + concise count (e.g. `2 运行中`) OR amber attention pill (`待确认 · Claude`) if any task has `status === 'needs_approval'`.
     - **Divider**: `1px × 12px` hairline (`rgba(255,255,255,0.12)`).
     - **Right**: Overall / tightest quota radial micro-ring (`16px` SVG) + percentage + shortest refresh countdown (e.g. `68% · 1h42m`). Subtle amber dot if any subscription expires in ≤7 days.
2. **State 1: Hover Peek / Live Activity (轻态预览)**
   - Trigger: Mouse hover over Compact Pill for **180ms** (debounced to prevent accidental triggers when moving cursor toward browser tabs), OR transient live event alert (task needs approval / just completed).
   - Geometry: `364px × 58px`, `border-radius: 24px`.
   - Content: Top-1 highest-priority signal:
     - Top line: Agent badge + task title + step (`Step 4/6`) OR tightest quota warning.
     - Bottom line: sleek 3px animated progress bar + shortest quota refresh timer + subtle hint (`点击展开`).
   - Behavior: Moving cursor outside collapses smoothly back to Compact Pill after a short 220ms grace delay; clicking anywhere on the peek expands to Expanded Panel.
3. **State 2: Expanded Panel (完整面板态)**
   - Trigger: Click Compact/Peek pill OR press global hotkey `Alt+L`.
   - Geometry: `448px` wide × dynamic height (capped at `540px` with smooth custom slim scrollbars), `border-radius: 28px` (MD3 Extra-Large).
   - **Header (Fixed 46px)**:
     - Left: Minimalist `LookIt` brand dot + title.
     - Center: **MD3 Segmented Button** with animated pill indicator: `总览` | `任务` | `额度`.
     - Right: Privacy toggle (eye icon), Pin toggle (keeps panel open on blur), Settings icon.
   - **Tab 1: 总览 (Overview — Default)**
     - **2-Column Hero Bento Strip**:
       - Left KPI Card: Overall Quota Health (weighted/lowest remaining %, shortest refresh countdown, total reset cards available).
       - Right KPI Card: Agent Mission Status (`运行中` / `待确认` / `今日完成` counters).
     - **Attention & Active Tasks (max 3 rows)**: Prioritized (`needs_approval` > `failed` > `running`), showing agent icon, title, current step, progress bar, and quick status pill / approve-acknowledge action.
     - **Quota Watchlist (4 compact rows)**: One crisp line per provider (icon, name, plan tag, sleek remaining bar, countdown, reset-card chip `卡×2`). Clicking a row jumps to that provider in the `额度` tab.
   - **Tab 2: 任务 (Tasks)**
     - Filter chips: `全部` | `需处理` | `运行中` | `已完成`.
     - Rich MD3 tonal task cards: agent brand badge, workspace name, task title, current step text, determinate or indeterminate progress bar, elapsed duration, and action buttons (mark resolved / dismiss / copy workspace path).
     - Quick link to "接入指南 / Telemetry Endpoint" showing the live local HTTP URL (`http://127.0.0.1:19820/v1/tasks/report`) & copyable Hook/curl snippet.
   - **Tab 3: 额度 (Quotas)**
     - Expandable MD3 tonal cards for each subscription provider (`Claude / Claude Code`, `Cursor`, `ChatGPT / Codex`, `Antigravity`, plus `+ 添加工具` button).
     - **Always-visible summary**:
       - Provider icon + Name + Plan badge (`Max 20x`, `Pro`, etc.) + Sync status dot (`实时` / `本地` / `手动`).
       - Multi-track quota bars (e.g., `5h 滑动窗口` + `周额度` or `月度 Fast Requests`), each with remaining % and live `HH:MM:SS` / `Xh Ym` countdown.
       - Clean 2-pill metadata row:
         - **Subscription Expiry**: `12/18 到期 · 剩 18 天` (amber if ≤7 days, coral if expired, auto-renew indicator).
         - **Reset Cards**: `重置卡 2/3` with interactive **「使用 1 张」** button (with inline confirm) that decrements available cards, resets the selected window to 100%, and logs the usage.
     - **Expanded details inside card**:
       - Burn-rate estimate (when available), reset card history log, quick inline editor for remaining %, reset time, expiry date, and reset card count.
   - **Settings Drawer (in-panel view, no jarring extra OS window needed)**
     - Trigger mode: `悬浮 180ms 轻预览 + 点击展开` (default) vs `仅点击 / 快捷键展开`.
     - Position: Top-Left / Top-Center (default) / Top-Right + Monitor selector + vertical offset.
     - Theme: Dark (default) / Light.
     - Privacy mode toggle (masks plan details & task titles), Fullscreen auto-hide toggle, Global shortcut (`Alt+L`), Local Telemetry Port (`19820`) & Auth Token copy.

---

## 3. Desktop Window Ergonomics (Tauri v2 + Windows API)

The window MUST feel native, effortless, and never get in the way of browser tabs or IDE editing:

1. **Single Transparent Frameless Always-on-Top Window**:
   - Window size hosts the maximum expanded bounds (`480 × 580` logical px, centered horizontally at `y = 8` on the active/selected monitor, `transparent: true`, `decorations: false`, `always_on_top: true`, `skip_taskbar: true`, `shadow: false`, `resizable: false`).
   - The HTML/CSS island sits top-center inside this transparent canvas (`margin-top: 4px`, centered horizontally).
2. **Precision Click-Through Outside Island Bounds**:
   - In Rust (and synchronized with frontend island bounding rect via a lightweight Tauri command `set_island_hit_rect(rect)`):
     - A background Windows cursor hit-test poller (~30–60Hz when not expanded, paused or lightweight) checks `GetCursorPos` against the island's physical pixel bounding box (converting logical DOM rect × monitor scale factor + window origin).
     - Whenever the cursor is **outside** the current pill/peek/panel rect, call `window.set_ignore_cursor_events(true)` so clicks pass right through to browser tabs and titlebars underneath!
     - Whenever the cursor enters the island rect, call `window.set_ignore_cursor_events(false)` immediately so hover (180ms peek) and click work seamlessly.
3. **Non-Activating Overlay (`WS_EX_NOACTIVATE` + `WS_EX_TOOLWINDOW`)**:
   - Apply `WS_EX_TOOLWINDOW` so LookIt never appears in Alt-Tab or Taskbar.
   - Apply `WS_EX_NOACTIVATE` in Compact & Peek modes so hovering/viewing never steals keyboard focus from IDE/terminal.
   - Only remove `WS_EX_NOACTIVATE` temporarily when user focuses an input field inside Settings/Editor, and restore it on collapse.
4. **System Tray & Global Hotkey**:
   - Tray icon with quick menu: `展开/收起 (Alt+L)`, `隐私模式`, `重置位置`, `退出`.
   - Global shortcut `Alt+L` via `tauri-plugin-global-shortcut` toggles Expanded Panel.
5. **Fullscreen Auto-Hide**:
   - Windows helper checks if foreground window covers the full monitor rect (excluding shell/desktop) to automatically collapse/hide the island when watching fullscreen video or presenting (configurable in Settings).

---

## 4. Backend Architecture (Rust / Tauri v2)

### Directory Layout
```text
d:\LookIt\
├── docs/
│   └── DESIGN_SPEC.md
├── package.json
├── pnpm-lock.yaml
├── tsconfig.json
├── vite.config.ts
├── index.html
├── src/                                  # React 19 + TS + Tailwind v4 + Motion
│   ├── main.tsx
│   ├── App.tsx
│   ├── styles/
│   │   ├── tokens.css                    # MD3 dark/light tokens & typography
│   │   └── global.css
│   ├── types/
│   │   └── lookit.ts                     # Shared TS contracts matching Rust serde types
│   ├── store/
│   │   └── useLookItStore.ts             # Zustand store + Tauri IPC bridge
│   ├── hooks/
│   │   ├── useIslandBoundsSync.ts        # Reports ResizeObserver DOM rect to Rust hit-tester
│   │   └── useCountdownTick.ts           # Synchronized 1s ticker for live tabular countdowns
│   └── components/
│       ├── IslandShell.tsx               # 3-state morphing container (Compact / Peek / Expanded)
│       ├── CompactPill.tsx
│       ├── PeekBar.tsx
│       ├── ExpandedPanel.tsx
│       ├── SegmentedTabs.tsx             # MD3 Segmented Control
│       ├── tabs/
│       │   ├── OverviewTab.tsx
│       │   ├── TasksTab.tsx
│       │   ├── QuotasTab.tsx
│       │   └── SettingsView.tsx
│       └── common/
│           ├── ProviderIcon.tsx          # Clean crisp SVG marks for Claude, Cursor, Codex, Antigravity
│           ├── QuotaRing.tsx             # Precision SVG circular gauge
│           └── QuotaBar.tsx              # Multi-track MD3 linear indicator
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── build.rs
    ├── icons/                            # App & tray icons
    └── src/
        ├── main.rs
        ├── lib.rs                        # Tauri builder, plugins, commands, event wiring
        ├── models.rs                     # Serde structs: SubscriptionQuota, QuotaWindow, AgentTask, Settings
        ├── window_win.rs                 # Windows hit-testing, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, fullscreen detect
        ├── db.rs                         # SQLite persistence (quotas, reset card logs, settings, task history)
        ├── telemetry_server.rs           # Local axum HTTP/JSON server on 127.0.0.1:19820 for agent task reporting
        └── adapters/
            ├── mod.rs                    # Background scanner orchestrator
            ├── claude_adapter.rs         # Reads local ~/.claude/history.jsonl & projects/activity
            ├── cursor_adapter.rs         # Detects local Cursor agent activity & ~/.cursor projects
            ├── codex_adapter.rs          # Reads local ~/.codex/session_index.jsonl & state
            └── antigravity_adapter.rs    # Reads local ~/.gemini/antigravity/brain & conversations activity
```

### Local Telemetry Protocol (`127.0.0.1:19820`)
- `GET /v1/health` -> `{ ok: true, version: "0.1.0" }`
- `POST /v1/tasks/report` -> Upserts an `AgentTask` (accepts `id`, `agentId`, `agentName`, `workspace`, `title`, `currentStep`, `status`, `progress`) and emits `lookit://tasks-updated` to frontend.
- `POST /v1/quotas/update` -> Allows external scripts/plugins to push live quota updates for a provider and emits `lookit://quotas-updated`.
- `GET /v1/state` -> Returns current tasks + quotas snapshot (useful for CLI/MCP tooling).
- Security: Bind strictly to `127.0.0.1`, optional local bearer token generated and stored in SQLite/app config.

### Local Agent Auto-Discovery (Read-Only, Privacy-Safe)
- All local adapters run read-only file metadata / recent-entry scans (never exfiltrating tokens or secrets, never mutating external agent files):
  - **Claude Code**: checks `~/.claude/history.jsonl` and recent file mtimes in `~/.claude/projects` + active `claude` process presence.
  - **Cursor**: checks `~/.cursor/projects` / `%APPDATA%/Cursor/User/globalStorage` recent activity + `Cursor.exe` process presence.
  - **Codex**: checks `~/.codex/session_index.jsonl` / `~/.codex/history.jsonl` recent entries + `codex` process presence.
  - **Antigravity** reads the conversation summaries in the desktop, IDE and CLI data directories. It reads metadata for known conversation and artifact files when a session has no recent summary. Reported steps are counts of recorded steps. An idle session appears as idle.
  - **WorkBuddy** reads session metadata in `~/.workbuddy/workbuddy.db` and watches project transcript modification times. Its quota card accepts manual calibration and telemetry.
- On Windows, directory-change notifications wake the affected adapter. A 12-second reconciliation scan discovers new installations and recovers missed notifications. Local activity without a terminal event becomes idle after three minutes. Codex rollout events identify a finished or interrupted turn.

### Antigravity quota on Windows

Build the Windows installer with `pnpm build:installer`. Its welcome page offers **接入 Antigravity 额度同步（可选）** when it detects the desktop app or CLI. This option starts unchecked. Selecting it reuses an installed CLI or runs Google's per-user installer, connects the official status line, and opens the interactive client for sign-in. Silent and passive installations skip this step. [Google's installation guide](https://antigravity.google/docs/getting-started?tab=cli)

Users can also enable or disconnect the integration under **额度 → 接入 Antigravity 额度** (expand the Antigravity card when present). LookIt preserves custom or disabled status lines. Disconnecting removes the LookIt callback and keeps the CLI installed. A signed-in CLI session supplies quota buckets when its state changes. LookIt stores them in `~/.lookit/antigravity-quota.json` and displays the last observation after the CLI closes.

For a one-time snapshot, run `agy -p /usage --output-format json | Out-File -Encoding utf8 quota.json` in PowerShell and choose **导入额度 JSON**. The file modification time dates the sample. A new sample is required to update the measured remaining percentage after its reset deadline. Desktop-only users can copy model names and remaining percentages from Antigravity Settings into **粘贴桌面额度** and confirm the preview. The resulting snapshot records the entry time. Account login, plan changes and quota queries stay in the official client. [Official status line documentation](https://antigravity.google/docs/cli/statusline) · [Google's guidance for consumer accounts](https://discuss.ai.google.dev/t/tos-clarification-read-only-agy-p-usage-credits-from-acp-clients-or-native-quota-surface/203283)

- Because web/subscription APIs don't expose reset cards or expiry dates universally, **Tier 3 Smart Local Ledger** persists user-configured expiry dates, reset card counts, refresh schedules, and manual calibration, while automatically advancing rolling/fixed refresh timers when `now >= resetsAt`!

---

## 5. Verification & Quality Criteria

1. `pnpm tsc --noEmit` passes with zero errors.
2. `pnpm build` (Vite production bundle) succeeds cleanly.
3. `cargo check` and `cargo test` inside `src-tauri` pass with zero errors and unit tests covering:
   - Quota window auto-rollover & reset card consumption logic.
   - SQLite persistence round-trip.
   - Local Telemetry HTTP ingestion (`POST /v1/tasks/report`).
4. Visual & UX sanity check:
   - The desktop app reads its local ledger through Tauri IPC. The standalone Vite preview starts with empty task and quota lists and supports manual edits in memory.
   - Zero overlapping text, crisp tabular numbers, clean dark/light MD3 tokens, smooth 3-state transitions.
