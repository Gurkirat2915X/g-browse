import { Show, createEffect, on } from "solid-js";
import {
  ArrowLeft,
  ArrowRight,
  Download,
  Globe,
  Home,
  Lock,
  Minus,
  RotateCw,
  Search,
  Settings,
  Square,
  Star,
  VenetianMask,
  X,
} from "lucide-solid";
import { DynamicIslandPill } from "./DynamicIslandPill";
import { GShieldIcon } from "./GShieldIcon";
import { SUGGESTIONS_LISTBOX_ID, suggestionOptionId } from "./Suggestions";
import type { NowPlayingData } from "../ipc";

interface NavBarProps {
  verticalTabs?: boolean;
  searchEngineName?: string;
  onMinimize: () => void;
  onMaximize: () => void;
  onCloseWindow: () => void;
  onDragStart: () => void;
  url: string;
  isLoading: boolean;
  isBookmarked: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  gshieldEnabled: boolean;
  gshieldCount: number;
  nowPlaying: NowPlayingData;
  bands: number[];
  activeDownloads: number;
  siteMenuOpen: boolean;
  /** Index of the highlighted suggestion row, -1 when none. */
  activeSuggestion: number;
  setInputRef: (el: HTMLInputElement) => void;
  onUrlInput: (value: string) => void;
  onUrlSubmit: () => void;
  onUrlKeyDown: (e: KeyboardEvent) => void;
  onUrlFocus: () => void;
  onUrlBlur: () => void;
  onBack: () => void;
  onForward: () => void;
  onReloadOrStop: () => void;
  onHome: () => void;
  onToggleBookmark: () => void;
  onToggleGShieldPanel: (e: MouseEvent) => void;
  onToggleIslandPanel: (e: MouseEvent) => void;
  onToggleSiteMenu: (e: MouseEvent) => void;
  onToggleDownloadsPanel: (e: MouseEvent) => void;
  onToggleFind: () => void;
  onOpenIncognito: () => void;
  onOpenSettings: () => void;
}

const iconBtnClass =
  "motion-press inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:enabled:bg-bg-hover hover:enabled:text-text-strong disabled:cursor-default disabled:opacity-35";

export function NavBar(props: NavBarProps) {
  const isSecure = () => props.url.startsWith("https://");
  const isWebPage = () => /^https?:\/\//i.test(props.url);
  // The url signal is "" on the home page; there is nothing to bookmark there.
  const isHome = () => props.url === "";
  const isInternal = () => {
    const lower = props.url.toLowerCase();
    return lower === "" || lower === "g-browse://settings" || lower.startsWith("file://");
  };
  const securityTitle = () => {
    if (isInternal()) return "G-browse internal page";
    return isSecure() ? "Secure connection (HTTPS)" : "Not HTTPS";
  };

  let starBtn: HTMLButtonElement | undefined;
  let downloadBadge: HTMLSpanElement | undefined;

  // Springy star pop when bookmark state toggles.
  createEffect(
    on(
      () => props.isBookmarked,
      (bookmarked, prev) => {
        if (prev === undefined || prev === bookmarked || !starBtn) return;
        starBtn.classList.remove("star-pop");
        void starBtn.offsetWidth;
        starBtn.classList.add("star-pop");
      },
      { defer: true }
    )
  );

  // Pop the downloads badge when a download starts/completes.
  createEffect(
    on(
      () => props.activeDownloads,
      (count, prev) => {
        if (prev === undefined || !count || count === prev || !downloadBadge) return;
        downloadBadge.classList.remove("motion-pop-trigger");
        void downloadBadge.offsetWidth;
        downloadBadge.classList.add("motion-pop-trigger");
      },
      { defer: true }
    )
  );

  return (
    <div
      class="relative flex h-[44px] items-center gap-1.5 border-b border-border bg-bg-nav px-2.5"
      onMouseDown={(e) => {
        if (e.button === 0 && e.target === e.currentTarget) props.onDragStart();
      }}
      onDblClick={(e) => {
        if (e.target === e.currentTarget) props.onMaximize();
      }}
    >
      <button
        type="button"
        class={iconBtnClass}
        disabled={!props.canGoBack}
        title="Back (Alt+Left)"
        aria-label="Back"
        onClick={props.onBack}
      >
        <ArrowLeft size={16} stroke-width={2} />
      </button>
      <button
        type="button"
        class={iconBtnClass}
        disabled={!props.canGoForward}
        title="Forward (Alt+Right)"
        aria-label="Forward"
        onClick={props.onForward}
      >
        <ArrowRight size={16} stroke-width={2} />
      </button>
      <button
        type="button"
        class={iconBtnClass}
        title={props.isLoading ? "Stop" : "Reload (Ctrl+R)"}
        aria-label={props.isLoading ? "Stop" : "Reload"}
        onClick={props.onReloadOrStop}
      >
        {props.isLoading ? <X size={16} stroke-width={2} /> : <RotateCw size={15} stroke-width={2} />}
      </button>
      <button
        type="button"
        class={iconBtnClass}
        title="Home"
        aria-label="Home"
        onClick={props.onHome}
      >
        <Home size={15} stroke-width={2} />
      </button>

      <form
        class="flex h-[30px] flex-1 items-center gap-1.5 rounded-lg border border-border-input bg-bg-input pr-1.5 pl-3 transition-colors focus-within:border-accent"
        onSubmit={(e) => {
          e.preventDefault();
          props.onUrlSubmit();
        }}
      >
        <Show when={props.url.length > 0}>
          <Show
            when={isWebPage()}
            fallback={
              <span
                class="inline-flex shrink-0 items-center"
                classList={{
                  "text-shield-on": isSecure(),
                  "text-text-dim": !isSecure(),
                }}
                title={securityTitle()}
              >
                {isSecure() ? (
                  <Lock size={12} stroke-width={2.2} />
                ) : (
                  <Globe size={12} stroke-width={2} />
                )}
              </span>
            }
          >
            <button
              type="button"
              data-popup-toggle="true"
              class="motion-press inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent hover:bg-bg-hover"
              classList={{
                "bg-bg-hover ring-1 ring-border-input": props.siteMenuOpen,
                "text-shield-on": isSecure(),
                "text-text-dim": !isSecure(),
              }}
              title={`${securityTitle()} — site controls`}
              aria-label="Site controls"
              aria-expanded={props.siteMenuOpen ? "true" : "false"}
              onClick={props.onToggleSiteMenu}
            >
              {isSecure() ? (
                <Lock size={12} stroke-width={2.2} />
              ) : (
                <Globe size={12} stroke-width={2} />
              )}
            </button>
          </Show>
        </Show>
        <input
          ref={props.setInputRef}
          class="w-full flex-1 bg-transparent text-[13px] text-text outline-none select-text placeholder:text-text-dim"
          type="text"
          value={props.url}
          placeholder={`Search ${props.searchEngineName || "Google"} or enter website URL`}
          aria-label={`Search ${props.searchEngineName || "Google"} or enter website URL`}
          aria-controls={SUGGESTIONS_LISTBOX_ID}
          aria-autocomplete="list"
          aria-activedescendant={
            props.activeSuggestion >= 0 ? suggestionOptionId(props.activeSuggestion) : undefined
          }
          spellcheck={false}
          autocomplete="off"
          onInput={(e) => props.onUrlInput(e.currentTarget.value)}
          onKeyDown={props.onUrlKeyDown}
          onFocus={props.onUrlFocus}
          onBlur={props.onUrlBlur}
        />
        <button
          type="button"
          ref={starBtn}
          class="motion-press inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent transition-colors hover:enabled:bg-bg-hover disabled:cursor-default disabled:opacity-35"
          classList={{
            "text-yellow-500": props.isBookmarked,
            "text-text-icon": !props.isBookmarked,
            "text-text-dim": isHome(),
          }}
          title="Bookmark page (Ctrl+D)"
          aria-label="Bookmark page"
          disabled={isHome()}
          onClick={props.onToggleBookmark}
        >
          <Star size={14} stroke-width={2} fill={props.isBookmarked ? "currentColor" : "none"} />
        </button>
      </form>

      <Show when={props.nowPlaying.tab_id !== 0}>
        <DynamicIslandPill
          nowPlaying={props.nowPlaying}
          bands={props.bands}
          onClick={props.onToggleIslandPanel}
        />
      </Show>

      <button
        type="button"
        data-popup-toggle="true"
        class="motion-press inline-flex h-[26px] shrink-0 cursor-pointer items-center gap-1 rounded-full border border-border-input bg-bg-input px-2 text-[11px] font-semibold transition-colors hover:bg-bg-hover [&_svg]:block [&_svg]:h-[15px] [&_svg]:w-[15px]"
        classList={{
          "text-shield-on": props.gshieldEnabled,
          "text-text-dim opacity-70": !props.gshieldEnabled,
        }}
        title={
          props.gshieldEnabled
            ? `G-Shield active (${props.gshieldCount} blocked) — click for controls`
            : "G-Shield paused on this site — click for controls"
        }
        onClick={props.onToggleGShieldPanel}
      >
        <GShieldIcon />
        <span>{props.gshieldEnabled ? String(props.gshieldCount) : "OFF"}</span>
      </button>

      <button
        type="button"
        data-popup-toggle="true"
        class={`relative ${iconBtnClass}`}
        title="Downloads"
        aria-label="Downloads"
        onClick={props.onToggleDownloadsPanel}
      >
        <Download size={15} stroke-width={2} />
        <Show when={props.activeDownloads > 0}>
          <span
            ref={downloadBadge}
            class="motion-pop-in absolute top-0.5 right-0.5 h-3.5 min-w-3.5 rounded-full bg-accent px-0.5 text-center text-[9px] font-bold leading-3.5 text-white"
          >
            {props.activeDownloads}
          </span>
        </Show>
      </button>

      <button
        type="button"
        class={iconBtnClass}
        title="Find in page (Ctrl+F)"
        aria-label="Find in page"
        onClick={props.onToggleFind}
      >
        <Search size={15} stroke-width={2} />
      </button>

      <button
        type="button"
        class={iconBtnClass}
        title="New Incognito window (Ctrl+Shift+N)"
        aria-label="New incognito window"
        onClick={props.onOpenIncognito}
      >
        <VenetianMask size={15} stroke-width={2} />
      </button>

      <button
        type="button"
        class={iconBtnClass}
        title="Settings, History & Bookmarks"
        aria-label="Settings, History & Bookmarks"
        onClick={props.onOpenSettings}
      >
        <Settings size={15} stroke-width={2} />
      </button>

      <Show when={props.verticalTabs}>
        <div class="-mr-2.5 ml-0.5 flex h-full shrink-0 items-stretch">
          <button
            type="button"
            class="inline-flex h-full w-10 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
            title="Minimize"
            aria-label="Minimize"
            onClick={props.onMinimize}
          >
            <Minus size={13} stroke-width={1.75} />
          </button>
          <button
            type="button"
            class="inline-flex h-full w-10 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
            title="Maximize / Restore"
            aria-label="Maximize / Restore"
            onClick={props.onMaximize}
          >
            <Square size={10} stroke-width={1.75} />
          </button>
          <button
            type="button"
            class="inline-flex h-full w-10 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-[#e81123] hover:text-white"
            title="Close"
            aria-label="Close"
            onClick={props.onCloseWindow}
          >
            <X size={13} stroke-width={1.75} />
          </button>
        </div>
      </Show>

      <div
        class="absolute bottom-0 left-0 h-0.5 bg-gradient-to-r from-sky-400 to-indigo-500 transition-opacity"
        classList={{
          "anim-loading-bar opacity-100": props.isLoading,
          "w-0 opacity-0": !props.isLoading,
        }}
      />
    </div>
  );
}
