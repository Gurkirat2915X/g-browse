<div align="center">
  <img src="assets/logo.svg" alt="G-browse logo" width="88" height="88" />
  <h1>G-browse</h1>
  <p>A lightweight, fast desktop web browser built with Rust, SolidJS, TypeScript, and Tailwind CSS v4.</p>
  <p>
    <a href="https://github.com/Gurkirat2915X/g-browse/releases/latest">
      <img src="https://img.shields.io/badge/release-v0.2.2-2563eb?style=flat-square" alt="Release v0.2.2" />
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

- **Installer (recommended):** `g-browse-0.2.2-setup-x64.exe` - installs per-user into `%LOCALAPPDATA%\Programs\G-browse` with no administrator prompt. Adds Start Menu shortcuts (including **Incognito**) and an optional Desktop shortcut.
- **Portable:** `g-browse-v0.2.2-windows-x64.zip` - extract and run `g-browse.exe`.

> **Note:** Binaries are currently unsigned, so Windows SmartScreen may show a warning on first launch. Choose **More info → Run anyway** if you trust the build.

---

## Features

- **Fast, lightweight footprint** — native Rust host with embedded single-file UI bundles (`~5 MB` stripped release binary including the ad-block engine and bundled scriptlet resources).
- **Frameless modern UI** - custom tab strip, integrated window controls, System / Light / Dark modes with 8 color skins, native window color matching, and a matching boot splash screen.
- **Smooth multi-tab browsing** — lazy session restore, drag-to-reorder tabs, middle-click to close, tab favicons, click-to-mute speaker icon, hover link previews, and automatic hibernation for silent inactive tabs after 30 minutes.
- **G-Shield** (<img src="assets/g-shield.svg" alt="G-Shield" width="14" height="14" /> built-in) — ad, tracker & annoyances blocker powered by the `adblock` engine (EasyList syntax): EasyList + EasyPrivacy subscriptions with auto-update, cosmetic filtering, uBlock scriptlet support, `$redirect` stubs, `$removeparam` URL cleaning, element picker, blocked-request log, custom rules editor, per-site allowlist, live layer toggles, and a full settings control center.
- **Site permission prompts** — per-site prompts for camera, microphone, location, notifications, clipboard, and other browser capabilities, with remembered Allow/Block choices (X or Esc denies once), a Settings → Permissions manager to revoke or clear entries, and session-only permissions in Incognito. Decisions are stored in `%LOCALAPPDATA%\g-browse\permissions.json`.
- **Site controls popover** — click the lock (HTTPS) or globe (HTTP) in the URL bar for the active site's exact origin, security status, and remembered permissions. Toggle each permission Allow ↔ Block, forget one permission to ask again, reset all permissions for that site, or jump straight to Settings → Permissions. Incognito shows a session-only popover that never writes `permissions.json`.
- **Material 3 Expressive motion** — physics-based spring animations (CSS `linear()` spring curves with cubic-bezier fallbacks) for popovers, permission prompts, toolbar dropdowns, tabs, switches, status pills, and Settings sections, with staggered list rows and full `prefers-reduced-motion` support.
- **Profile-aware data layout** — G-Shield keeps its settings, lists and rules under `%LOCALAPPDATA%\g-browse\g-shield` (migrating legacy `g-block` data automatically).
- **Live Media Controls (Dynamic Island)** — compact toolbar pill that appears while audio is playing or paused, expands to show artwork and playback controls, drives real-time frequency-band bars via Windows WASAPI loopback FFT, and integrates with the native Windows Now Playing overlay (paused media stays controllable).
- **Downloads manager** — Save As dialog, multiple concurrent downloads with live progress/speed and cancel button, plus quick access to the last 3 completed downloads.
- **Incognito Mode** - private browsing windows that follow your selected theme and color skin (with an incognito badge) and don't save history or cookies.
- **Settings, History & Bookmarks** — built-in tab with live search, newest/oldest sorting, 20-per-page pagination, and individual entry removal.
- **Built-in Updater** — checks GitHub Releases at most once every 24 hours on startup (with an on-demand check in Settings), verifies SHA-256 checksums, swaps the binary safely, and restarts automatically.
- **SPA-aware address bar** — stays in sync across client-side `pushState`, `replaceState`, `popstate`, `hashchange`, and Navigation API navigations (including YouTube).
- **Smart address bar suggestions** — a floating overlay rendered above the webpage (content never shifts), with ranked local matches across bookmarks and history (host/prefix, fuzzy, multi-word, visit/recency scoring, URL merging), highlighted title/URL, visit/bookmark metadata, keyboard/hover sync, Delete to remove history entries, a final Search row using the selected engine, and opt-in autocomplete in Settings > Privacy (off by default, disabled in Incognito).
- **Artwork-themed media player** — the Dynamic Island popup and toolbar pill derive a live accent color from the album art, with six compact, smoothly damped waveform lines.
- **Seamless active tab** — the selected tab blends continuously into the toolbar below without a divider line.
- **Vertical tabs sidebar** — optional left-hand tab sidebar in Settings → Appearance (off by default, applies to Incognito too). The page resizes beside it, the top tab strip is removed so the search/nav row moves up to the top of the window, and window controls move into that row. “Collapse until hovered” shows only site icons in a 52px rail and springs open with Material 3 physics motion over the page without shifting content.
- **Search engine selection** - choose Google, Bing, DuckDuckGo, Brave Search, Startpage, Ecosia, or Yahoo, or add a custom engine with a search URL and optional suggestions URL. Applies everywhere: address bar, suggestions, home page, and context menu.
- **Themes & home background** - System / Light / Dark modes with 8 color skins (Graphite, Ocean, Violet, Rose, Emerald, Amber, Nord, Onyx), live native window theming, and an optional custom home page background image.
- **Fingerprint protection & Secure DNS** - Standard-by-default anti-fingerprinting (canvas/audio/WebGL noise or blocking, hardware/UA/client-hint normalization, device-label masking, Privacy Sandbox and background-telemetry flags) with Strict mode and per-site exceptions, plus DNS-over-HTTPS presets and custom DoH URLs.
- **Context menu & clear browsing data** - right-click menu with back/forward/reload, copy/cut/paste/select all, search selected text with the active engine, open/copy links, image actions, and Save image as; plus a Clear browsing data dialog with time ranges and granular categories.
- **Tab search & recently closed** - Ctrl+Shift+A or the sidebar search button opens a fuzzy tab switcher with a Recently closed section that persists across restarts and is cleared with history data.
- **Download location** - keep `Ask every time` (default) or save directly into a default folder (system Downloads by default, customizable with a native folder picker), with automatic `(1)`, `(2)` duplicate naming.
- **Permissions search & filtering** - search remembered site permissions, filter with All / Allowed / Blocked chips, and paginate 20 per page.
- **What's New** - installed-version-only release notes bundled with each build, presented with a product hero and homepage preview; never shows other versions or fetches GitHub notes.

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
| `Ctrl + Shift + A` | Search tabs & recently closed |
| `Ctrl + Shift + Delete` | Clear browsing data |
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
├── assets/                 # Logo SVG, G-Shield SVG, app icons, splash screen, G-Shield resources & app.rc
├── scripts/                # build-ubo-resources.mjs (uBlock Origin resource pack generator)
├── installer/              # Inno Setup script (g-browse.iss)
├── src/
│   ├── main.rs             # Window, layout, IPC bridge, shortcuts, popups
│   ├── tabs.rs             # Multi-tab manager, lazy load, hibernation, SPA URL sync
│   ├── storage.rs          # Background disk writer for session, history, bookmarks & permissions
│   ├── permissions.rs      # Site permission model, WebView2 request interception & permission queue
│   ├── gshield/            # G-Shield engine (mod, engine, lists, log, resources, inject, rules, windows)
│   ├── whats_new.rs        # Bundled installed-version release notes for What's New
│   ├── audio_meter.rs      # Real-time WASAPI loopback + radix-2 FFT band analyzer
│   ├── downloads.rs        # Download manager & native Save As dialog
│   ├── media.rs            # Native Windows SMTC Now Playing controller
│   └── updater.rs          # GitHub Releases updater with SHA-256 verification
└── ui/                     # SolidJS + TypeScript + Vite + Tailwind CSS v4
    ├── src/
    │   ├── components/     # TabStrip, NavBar, SiteMenu, GShieldMenu, GShieldSettings, PermissionPrompt, PermissionsSettings, WhatsNewPage, DynamicIsland*, DownloadsMenu, FindBar, Suggestions
    │   ├── styles/         # Tailwind v4 theme + M3 Expressive spring motion tokens, What's New Markdown styles
    │   ├── ipc.ts          # Typed Rust ↔ UI bridge
    │   ├── ToolbarApp.tsx
    │   ├── HomeApp.tsx
    │   └── SettingsApp.tsx
    └── dist/               # Single-file HTML bundles embedded into the binary
```

---

## License

G-browse is licensed under the **GNU General Public License v3.0 or later** (see `LICENSE`).

G-Shield bundles scriptlet and redirect resources derived from
[uBlock Origin](https://github.com/gorhill/uBlock) 1.78.2 (GPL-3.0-or-later, see
`assets/gshield/UBO-LICENSE.txt`) and uses the
[`adblock`](https://github.com/brave/adblock-rust) crate (MPL-2.0). See
`assets/gshield/README.md` for the pinned resource sources and regeneration steps.

---

## Stack

- **Host:** Rust (`tao`, `wry`, `webview2-com`, `windows`, `serde_json`)
- **UI:** SolidJS, TypeScript, Vite, Bun, Tailwind CSS v4, Lucide icons
- **Packaging:** Inno Setup 6 & GitHub Actions release workflow
