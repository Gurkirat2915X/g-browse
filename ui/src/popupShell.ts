import { onCleanup, onMount } from "solid-js";
import { postIpc, type OutboundMessage } from "./ipc";

function popupSurface(): HTMLElement | null {
  return document.querySelector<HTMLElement>(".popup-surface");
}

// Installed at module scope (before the host can show the popup WebView) so
// the Rust host can replay enter/exit spring animations around visibility.
if (typeof window !== "undefined") {
  window.__gbrowsePopupOpen = () => {
    const el = popupSurface();
    if (!el) return;
    el.classList.remove("popup-closing");
    el.classList.remove("popup-entering");
    // Force a reflow so the animation restarts even when already open.
    void el.offsetWidth;
    el.classList.add("popup-entering");
  };
  window.__gbrowsePopupClose = () => {
    const el = popupSurface();
    if (!el) return;
    el.classList.remove("popup-entering");
    el.classList.add("popup-closing");
  };
}

export interface PopupShellOptions {
  /** IPC message posted when the popup asks the host to close it (Escape key or window blur). */
  closeMessage: OutboundMessage | (() => OutboundMessage);
  /**
   * Expose window.__gbrowseSetIncognito, which flips the incognito dataset
   * flag on documentElement. The downloads and G-Shield popups do this; the
   * island popup does not.
   */
  registerIncognito?: boolean;
  /** Whether losing focus should send the close message (default true). */
  closeOnBlur?: boolean;
}

/**
 * Shared shell behavior for popup windows: closes the popup on Escape or
 * window blur by posting a close IPC message, and optionally exposes the
 * window.__gbrowseSetIncognito hook. Call once from a popup root component.
 */
export function createPopupShell(options: PopupShellOptions): void {
  const close = () => {
    const message =
      typeof options.closeMessage === "function" ? options.closeMessage() : options.closeMessage;
    postIpc(message);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") close();
  };
  const onBlur = () => {
    if (options.closeOnBlur !== false) close();
  };

  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);
    if (options.registerIncognito) {
      window.__gbrowseSetIncognito = (on) => {
        if (on) document.documentElement.dataset.incognito = "true";
        else delete document.documentElement.dataset.incognito;
      };
    }
  });

  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("blur", onBlur);
  });
}
