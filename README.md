# G-browse

A lightweight, fast hobby browser built in Rust (`wry` + `tao`) with a modular **SolidJS + TypeScript + Bun** UI and built-in **G-block** ad & tracker blocker.

## Stack
- **Backend:** Rust (`tao`, `wry`, `webview2-com`, `windows`)
- **UI Chrome & Home Page:** **SolidJS + TypeScript + Vite + Bun** (compiled to single-file `ui/dist/*.html` and embedded directly into `g-browse.exe`)
- **Ad Blocking:** **G-block** (3-layer: network blocking, cosmetic CSS, YouTube scriptlets, Brave-style popover menu)
- **Theme:** Automatic OS system Light/Dark mode by default

## Build & Run
```powershell
# Rebuild UI (only needed after editing ui/)
cd ui
bun install
bun run build

# Run the browser
cd ..
cargo run
```

## Layout
```text
g-browse/
├── assets/                 # Logo SVG, G-block shield SVG, Windows ICO/PNG/RGBA & app.rc
├── src/
│   ├── main.rs             # Window, layout, IPC bridge, shortcuts
│   ├── tabs.rs             # Multi-tab manager, lazy loading, smart background audio
│   ├── storage.rs          # Persistent session, history & bookmarks
│   └── adblock/            # G-block (mod.rs, rules.rs, windows.rs)
└── ui/                     # SolidJS + TypeScript + Vite + Bun UI
    ├── src/
    │   ├── components/     # TabStrip, NavBar, GBlockMenu, FindBar, Suggestions, Logo, GBlockIcon
    │   ├── styles/         # theme.css, toolbar.css, home.css
    │   ├── ipc.ts          # Typed Rust ↔ SolidJS bridge
    │   ├── ToolbarApp.tsx
    │   └── HomeApp.tsx
    └── dist/               # Built single-file bundles embedded by Rust
```
