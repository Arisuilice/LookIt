<div align="center">
  <img src="src-tauri/icons/128x128.png" alt="LookIt icon" width="88" height="88" />
  <h1>LookIt</h1>
  <p><strong>A calm, high-precision desktop Dynamic Island for AI agent tasks and subscription quotas.</strong></p>
  <p>
    <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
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

**LookIt** is a Windows-first (cross-platform-ready) desktop **Dynamic Island** built with **Tauri v2 (Rust)**, **React 19**, **TypeScript**, **Tailwind CSS v4**, and **Motion**.

Anchored unobtrusively at the top of your screen, it unifies two everyday needs when working with multiple AI coding agents:

1. **Subscription Quota & Lifecycle Ledger** — Track remaining quota across rolling or fixed windows (5-hour, daily, weekly, monthly), live tabular refresh countdowns, subscription expiration dates, and reset cards / boost packs with usage history and refill alerts.
2. **Live Agent Task Aggregation** — Monitor running AI agent sessions, current steps, elapsed time, workspace paths, and high-priority `needs_approval` / `failed` attention alerts in one glanceable overlay.

---

## Features

### Three-State Dynamic Island
- **Compact Pill (`248×36` / `276×36` px)** — Shows active agent count (or an amber attention badge when a task needs approval) alongside the tightest quota micro-ring and shortest refresh countdown.
- **Hover Peek & Live Alerts (`364×58` px)** — Hover for 180 ms (debounced so cursor travel to browser tabs won't misfire) to preview the highest-priority task or quota signal. Automatically pops transient 3.2 s alerts when a task needs approval, completes, or a quota window refills.
- **Expanded Panel (up to `448×540` px)** — Click the island or press `Alt + L` to open the Material Design 3 panel with **Overview**, **Tasks**, **Quotas**, and an in-panel **Settings** drawer. Supports Dark & Light themes, **Privacy Mode** (masks task titles, workspaces, and plan details), and **Pin** mode.

### Native Windows Ergonomics
- **Zero Focus Theft** — Uses `WS_EX_TOOLWINDOW` and `WS_EX_NOACTIVATE` so the overlay never appears in Alt-Tab or the taskbar and never steals keyboard focus from your IDE or terminal. Focusability is enabled only while interacting with text inputs inside Settings or editors.
- **Precision Click-Through** — Synchronizes the island's DOM bounding rect to a background Windows cursor hit-tester (`set_ignore_cursor_events`), letting clicks outside the pill pass straight through to browser tabs and window titlebars beneath it.
- **Adaptive Placement & Controls** — Anchor to Top-Left, Top-Center, or Top-Right on any monitor with configurable vertical offset (`0–200 px`), **Fullscreen Auto-Hide**, System Tray menu, and global shortcut `Alt + L`.

### Privacy-First Local Discovery & Persistence
- **Local SQLite Ledger** — Persists quotas, manual calibrations, reset card logs, tasks, and settings locally in SQLite (`lookit.db`). Manual schedules automatically roll over when a reset deadline passes.
- **Read-Only Local Adapters** — Inspects local session metadata and allowlisted billing fields without exfiltrating credentials, API keys, or prompt text. Refuses symlinks and Windows junctions. Uses Windows directory-change watchers paired with a 12-second reconciliation scan.

---

## Supported AI Agents

| Agent | Task & Session Discovery | Quota & Subscription Tracking |
| :--- | :--- | :--- |
| **Claude / Claude Code** (`claude`) | Reads `~/.claude/history.jsonl` and `~/.claude/projects` activity; supports Claude Code `Stop` hooks | Detects plan (`Max 20x/5x`, `Pro`, `Team`, `Enterprise`, `API Key`, or custom relay host); manual ledger & telemetry updates |
| **Cursor** (`cursor`) | Watches `~/.cursor/projects` and `%APPDATA%/Cursor/User/globalStorage` agent-worker activity | Reads membership tier & subscription status from `state.vscdb` (read-only); manual ledger & telemetry updates |
| **ChatGPT / Codex** (`codex`) | Reads `~/.codex/session_index.jsonl`, `history.jsonl`, and rollout turn events; supports Codex `Stop` hooks | Parses local rate-limit windows (`5h` / daily / weekly), plan tier, and subscription expiry |
| **Antigravity** (`antigravity`) | Reads Desktop/IDE/CLI `conversation_summaries.db` (status & step counts) and `~/.gemini/antigravity/brain` metadata | Live sync via official CLI status line (`~/.lookit/antigravity-quota.json`), one-time JSON import, or desktop quota paste |
| **WorkBuddy** (`workbuddy`) | Reads session status, workspace, and title from `~/.workbuddy/workbuddy.db` plus project transcript mtimes | Manual calibration & local telemetry reporting |
| **Custom Providers** | Any script, CLI, or agent via `POST /v1/tasks/report` | Add custom subscription cards in UI or push via `POST /v1/quotas/update` |

---

## Local Telemetry HTTP API

LookIt runs a local `axum` HTTP server strictly bound to `127.0.0.1:19820` so agent hooks, MCP tools, or scripts can push real-time task and quota updates. All routes except `/v1/health` require a `Bearer` token (copyable from **Settings → Local Auth Token** or **Tasks → Local Telemetry Hook**).

| Method & Endpoint | Auth | Description |
| :--- | :---: | :--- |
| `GET /v1/health` | No | Health check returning `{ "ok": true, "version": "0.1.0", "port": 19820 }` |
| `GET /v1/state` | Bearer | Returns current `quotas`, `tasks`, and `settings` (with `authToken` redacted) |
| `POST /v1/tasks/report` | Bearer | Upserts an agent task (`id`, `agentId`, `agentName`, `workspace`, `title`, `currentStep`, `status`, `step`, `totalSteps`, `progress`) |
| `POST /v1/quotas/update` | Bearer | Updates a provider's quota window (`providerId`, `windowId`, `remaining`, `resetsAt`, `burnRate`, `resetCards`, `expiresOn`, `plan`, `autoRenew`, `statusNote`) |

### Quick Example (PowerShell)

```powershell
Invoke-RestMethod -Method Post `
  -Uri 'http://127.0.0.1:19820/v1/tasks/report' `
  -Headers @{ Authorization = 'Bearer <YOUR_TOKEN>' } `
  -ContentType 'application/json' `
  -Body '{"id":"build-1","agentId":"claude","title":"Run test suite","currentStep":"Running cargo test","status":"running","step":2,"totalSteps":3,"progress":0.66}'
```

Ready-to-copy **PowerShell**, **Claude Code** (`.claude/settings.local.json`), and **Codex** (`~/.codex/hooks.json`) hook snippets—along with a one-click test button—are built directly into the **Tasks** tab.

---

## Antigravity Quota Sync on Windows

LookIt supports three ways to keep Antigravity quota up to date while keeping account login and billing strictly in Google's official client:

1. **Official CLI Status Line (Live)** — During the Windows NSIS installer (`pnpm build:installer`), you can opt into **Connect Antigravity quota sync (optional)**, or enable/disconnect it anytime in **Quotas → Antigravity**. LookIt connects the official CLI status line callback, stores observations in `~/.lookit/antigravity-quota.json`, and preserves any existing custom or disabled status line configuration.
2. **One-Time JSON Import** — Capture a snapshot in PowerShell and select **Import Quota JSON** inside the Antigravity card:
   ```powershell
   agy -p /usage --output-format json | Out-File -Encoding utf8 quota.json
   ```
3. **Desktop Paste** — Copy model names and remaining percentages from Antigravity Settings and paste them into **Paste Desktop Quota**.

---

## Getting Started

### Prerequisites
- **OS**: Windows 10 / 11 (recommended; core Tauri/React stack is cross-platform-ready)
- **Node.js**: 20+ with `pnpm`
- **Rust**: Stable toolchain (`rustup`, `cargo`) + MSVC C++ Build Tools & WebView2 Runtime (standard [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/))

### Development

```bash
# 1. Clone the repository
git clone https://github.com/Arisuilice/LookIt.git
cd LookIt

# 2. Install frontend dependencies
pnpm install

# 3. Launch the full Tauri desktop app (hot reload)
pnpm tauri dev
```

To preview only the React UI in a browser (in-memory state, no native window hooks or local file scanner):

```bash
pnpm dev
```

### Build & Test

```bash
# TypeScript check & Vite production bundle
pnpm typecheck
pnpm build

# Rust backend unit & integration tests (SQLite, quota rollover, HTTP telemetry, adapters)
cargo test --manifest-path src-tauri/Cargo.toml

# Build desktop binary without installer bundle
pnpm build:desktop

# Build Windows NSIS installer
pnpm build:installer
```

---

## Project Structure

```text
LookIt/
├── docs/
│   └── DESIGN_SPEC.md                  # Architecture, MD3 design tokens & UX specification
├── src/                                # React 19 + TypeScript + Tailwind v4 + Motion
│   ├── components/
│   │   ├── IslandShell.tsx             # 3-state Dynamic Island & transient alert scheduler
│   │   ├── CompactPill.tsx             # Compact pill state
│   │   ├── PeekBar.tsx                 # Hover peek & quota refill notice
│   │   ├── ExpandedPanel.tsx           # Expanded MD3 panel shell
│   │   ├── SegmentedTabs.tsx           # Overview / Tasks / Quotas switcher
│   │   ├── tabs/                       # OverviewTab, TasksTab, QuotasTab, SettingsView
│   │   └── common/                     # ProviderIcon, QuotaRing, QuotaBar, CopyButton
│   ├── hooks/                          # Hit-rect ResizeObserver sync & 1s countdown tick
│   ├── lib/                            # Tauri IPC bridge, quota calculations, Antigravity parser
│   ├── store/useLookItStore.ts         # Zustand state store
│   └── styles/                         # MD3 dark/light CSS tokens & layout styles
└── src-tauri/                          # Tauri v2 Rust backend
    ├── tauri.conf.json                 # Window & bundle config
    ├── tauri.windows.conf.json         # Windows NSIS config
    ├── windows/installer-hooks.nsh     # Optional Antigravity CLI NSIS hooks
    └── src/
        ├── lib.rs                      # Tauri setup, IPC commands, tray & Alt+L shortcut
        ├── models.rs                   # Quota, task, settings models & rollover logic
        ├── db.rs                       # SQLite persistence layer
        ├── telemetry_server.rs         # Local axum HTTP API (127.0.0.1:19820)
        ├── window_win.rs               # Win32 click-through, WS_EX_NOACTIVATE, fullscreen detect
        └── adapters/                   # Local read-only adapters (Claude, Cursor, Codex, Antigravity, WorkBuddy)
```

---

## Architecture & Design

For detailed visual tokens, state transitions, window ergonomics, and data contracts, see [`docs/DESIGN_SPEC.md`](docs/DESIGN_SPEC.md).
