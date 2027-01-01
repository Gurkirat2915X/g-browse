export interface ThemePayload {
  mode: "system" | "light" | "dark";
  resolved: "light" | "dark";
  skin: string;
  vars: Record<string, string>;
  home_background?: string | null;
}

export function applyThemePayload(payload: ThemePayload | null | undefined): void {
  if (!payload) return;
  const root = document.documentElement;
  root.dataset.theme = payload.resolved;
  root.dataset.skin = payload.skin;
  root.dataset.mode = payload.mode;
  root.style.colorScheme = payload.resolved;
  if (payload.vars) {
    for (const [key, value] of Object.entries(payload.vars)) {
      if (key.startsWith("--")) {
        root.style.setProperty(key, value);
      }
    }
  }
  if (payload.home_background) {
    root.dataset.homeBg = "true";
    root.style.setProperty("--home-bg-image", `url("${payload.home_background.replace(/"/g, "%22")}")`);
  } else {
    delete root.dataset.homeBg;
    root.style.removeProperty("--home-bg-image");
  }
}

declare global {
  interface Window {
    __gbrowseInitialTheme?: ThemePayload;
    __gbrowseSetTheme?: (payload: ThemePayload) => void;
  }
}

window.__gbrowseSetTheme = (payload) => applyThemePayload(payload);
if (window.__gbrowseInitialTheme) {
  applyThemePayload(window.__gbrowseInitialTheme);
}
