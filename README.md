<div align="center">
  <img src="assets/logo.svg" alt="G-browse logo" width="88" height="88" />
  <h1>G-browse</h1>
  <p>A lightweight, fast desktop web browser built with Rust, SolidJS, TypeScript, and Tailwind CSS v4.</p>
  <p>
    <a href="https://github.com/Gurkirat2915X/g-browse/releases/latest">
      <img src="https://img.shields.io/badge/release-v0.1.1-2563eb?style=flat-square" alt="Release v0.1.1" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%20x64-0f172a?style=flat-square" alt="Windows x64" />
    <img src="https://img.shields.io/badge/rust-2024-ea580c?style=flat-square" alt="Rust 2024" />
    <img src="https://img.shields.io/badge/ui-SolidJS%20%2B%20Tailwind%20v4-0284c7?style=flat-square" alt="SolidJS + Tailwind v4" />
  </p>
  <p>
    <a href="https://github.com/Gurkirat2915X/g-browse/releases/latest">Download</a> ·
    <a href="#features">Features</a> ·
    <a href="#keyboard-shortcuts">Shortcuts</a> ·
    <a href="#build-from-source">Build</a>
  </p>
</div>

---

<div align="center">
  <img src="assets/demo.gif" alt="G-browse UI preview" width="840" />
</div>

---

## Install

Download the latest release from the [Releases page](https://github.com/Gurkirat2915X/g-browse/releases/latest):

- **Installer (recommended):** `g-browse-0.1.1-setup-x64.exe` — installs per-user into `%LOCALAPPDATA%\Programs\G-browse` with no administrator prompt. Adds Start Menu shortcuts (including **Incognito**) and an optional Desktop shortcut.
- **Portable:** `g-browse-v0.1.1-windows-x64.zip` — extract and run `g-browse.exe`.

> **Note:** Binaries are currently unsigned, so Windows SmartScreen may show a warning on first launch. Choose **More info → Run anyway** if you trust the build.

---

## Features

- **Fast, lightweight footprint** — native Rust host with embedded single-file UI bundles (`~1.4 MB` stripped release binary).
- **Frameless modern UI** — custom tab strip, integrated window controls, automatic OS Light / Dark theme, and a matching boot splash screen.
- **Smooth multi-tab browsing** — lazy session restore, drag-to-reorder tabs, middle-click to close, tab favicons, click-to-mute speaker icon, hover link previews, and automatic hibernation for silent inactive tabs after 30 minutes.
- **G-block Shield** (<img src="assets/g-block.svg" alt="G-block" width="14" height="14" /> built-in) — 3-layer ad and tracker blocker with network filtering, cosmetic CSS rules, scriptlet shield, global ON/OFF toggle, and per-site controls.
- **Live Media Controls (Dynamic Island)** — compact toolbar pill that appears only while audio is playing, expands to show artwork and playback controls, drives real-time frequency-band bars via Windows WASAPI loopback FFT, and integrates with the native Windows Now Playing overlay.
- **Downloads manager** — Save As dialog, multiple concurrent downloads with live progress/speed and cancel button, plus quick access to the last 3 completed downloads.
- **Incognito Mode** — dedicated purple-themed private browsing windows that don't save history or cookies.
- **Settings, History & Bookmarks** — built-in tab with live search, newest/oldest sorting, 20-per-page pagination, and individual entry removal.
- **Built-in Updater** — checks GitHub Releases from Settings, verifies SHA-256 checksums, swaps the binary safely, and restarts automatically.
- **SPA-aware address bar** — stays in sync across client-side `pushState`, `replaceState`, `popstate`, and `hashchange` navigations.

---

## Screenshots

| Home | Dynamic Island |
|:---:|:---:|
| ![Home](assets/screenshots/01-home.png) | ![Dynamic Island media controls](assets/screenshots/02-dynamic-island.png) |

| New Tab | Settings |
|:---:|:---:|
| ![New Tab page](assets/screenshots/03-new-tab.png) | ![Settings, History & Bookmarks](assets/screenshots/04-settings.png) |

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl + T` | New tab |
| `Ctrl + W` | Close active tab |
| `Ctrl + Shift + T` | Reopen closed tab |
| `Ctrl + Shift + N` | Open Incognito window |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Next / previous tab |
| `Ctrl + 1` … `Ctrl + 9` | Jump to tab (`9` = last tab) |
| `Ctrl + L` | Focus address bar |
| `Ctrl + D` | Toggle bookmark |
| `Ctrl + F` | Find in page |
| `Ctrl + R` / `F5` | Reload page |
| `Alt + Left` / `Alt + Right` | Back / Forward |
| `Ctrl + =` / `Ctrl + -` / `Ctrl + 0` | Zoom in / out / reset |
| `F11` / `Esc` | Toggle / exit fullscreen |

---

## Build from Source

### Prerequisites
- [Rust](https://rustup.rs/) (edition 2024)
- [Bun](https://bun.sh/) (for building the UI bundles)
- Windows 10/11 with WebView2 Runtime (preinstalled on modern Windows)

### Steps
```powershell
# 1. Build the UI bundles
cd ui
bun install
bun run typecheck
bun run build

# 2. Run in development mode
cd ..
cargo run

# 3. Or build the optimized release binary
cargo build --release
```

To build the Windows installer locally (requires [Inno Setup 6](https://jrsoftware.org/isinfo.php)):
```powershell
iscc installer\g-browse.iss
```

---

## Project Layout

```text
g-browse/
├── assets/                 # Logo SVG, G-block SVG, app icons, splash screen & app.rc
├── installer/              # Inno Setup script (g-browse.iss)
├── src/
│   ├── main.rs             # Window, layout, IPC bridge, shortcuts, popups
│   ├── tabs.rs             # Multi-tab manager, lazy load, hibernation, SPA URL sync
│   ├── storage.rs          # Background disk writer for session, history & bookmarks
│   ├── adblock/            # G-block engine (mod.rs, rules.rs, windows.rs)
│   ├── audio_meter.rs      # Real-time WASAPI loopback + radix-2 FFT band analyzer
│   ├── downloads.rs        # Download manager & native Save As dialog
│   ├── media.rs            # Native Windows SMTC Now Playing controller
│   └── updater.rs          # GitHub Releases updater with SHA-256 verification
└── ui/                     # SolidJS + TypeScript + Vite + Tailwind CSS v4
    ├── src/
    │   ├── components/     # TabStrip, NavBar, DynamicIslandPill/Menu, GBlockMenu, DownloadsMenu, FindBar, Suggestions
    │   ├── styles/         # Tailwind v4 theme tokens & keyframes
    │   ├── ipc.ts          # Typed Rust ↔ UI bridge
    │   ├── ToolbarApp.tsx
    │   ├── HomeApp.tsx
    │   └── SettingsApp.tsx
    └── dist/               # Single-file HTML bundles embedded into the binary
```

---

## Stack

- **Host:** Rust (`tao`, `wry`, `webview2-com`, `windows`, `serde_json`)
- **UI:** SolidJS, TypeScript, Vite, Bun, Tailwind CSS v4, Lucide icons
- **Packaging:** Inno Setup 6 & GitHub Actions release workflow
