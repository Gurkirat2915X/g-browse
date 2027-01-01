import { Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import { FindBar } from "./components/FindBar";
import { NavBar } from "./components/NavBar";
import { TabStrip } from "./components/TabStrip";
import { formatSearchUrl } from "./searchEngine";
import type { SearchEngineInfo } from "./ipc";
import {
  postIpc,
  type NowPlayingData,
  type SuggestionItem,
  type TabRecord,
  type WebSuggestionsPayload,
} from "./ipc";

const BASE_HEIGHT = 82;
const VERTICAL_BASE_HEIGHT = 44;
const FIND_HEIGHT = 38;
const TOOLBAR_PANEL_EXIT_MS = 150;

/**
 * Live toolbar state owned by toolbar-main.tsx. That module creates every
 * signal and assigns every window.__gbrowse* Rust push callback at module
 * scope (before render), so pushes arriving between bundle execution and this
 * component's mount land in live signals instead of being dropped.
 */
export interface ToolbarBridge {
  tabs: Accessor<TabRecord[]>;
  activeId: Accessor<number>;
  url: Accessor<string>;
  setUrl: Setter<string>;
  urlInput: Accessor<HTMLInputElement | undefined>;
  setUrlInput: (el: HTMLInputElement) => void;
  setFindInput: (el: HTMLInputElement) => void;
  markUrlDirty: () => void;
  markUrlClean: () => void;
  isLoading: Accessor<boolean>;
  isBookmarked: Accessor<boolean>;
  incognito: Accessor<boolean>;
  searchEngine: Accessor<SearchEngineInfo>;
  verticalTabs: Accessor<boolean>;
  canGoBack: Accessor<boolean>;
  canGoForward: Accessor<boolean>;
  gshieldEnabled: Accessor<boolean>;
  gshieldCount: Accessor<number>;
  nowPlaying: Accessor<NowPlayingData>;
  bands: Accessor<number[]>;
  findOpen: Accessor<boolean>;
  setFindOpen: Setter<boolean>;
  findQuery: Accessor<string>;
  setFindQuery: Setter<string>;
  suggestions: Accessor<SuggestionItem[]>;
  localSuggestionsQuery: Accessor<string>;
  suggestQuery: Accessor<string>;
  setSuggestQuery: (query: string) => void;
  webSuggestions: Accessor<WebSuggestionsPayload>;
  clearWebSuggestions: () => void;
  removeLocalSuggestion: (url: string) => void;
  selectedSuggestion: Accessor<number>;
  setSelectedSuggestion: Setter<number>;
  activeDownloads: Accessor<number>;
  siteMenuOpen: Accessor<boolean>;
  closeSuggestions: () => void;
  openFind: () => void;
  focusUrl: () => void;
}

export function ToolbarApp(props: { bridge: ToolbarBridge }) {
  const bridge = props.bridge;

  let suggestTimer: ReturnType<typeof setTimeout> | undefined;
  let findCloseTimer: ReturnType<typeof setTimeout> | undefined;
  let suggestCloseTimer: ReturnType<typeof setTimeout> | undefined;

  // Presence state so Find / Suggestions keep their layout space while the
  // spring exit animation plays (the toolbar WebView bounds shrink only after
  // the closing frame finishes).
  const [findMounted, setFindMounted] = createSignal(false);
  const [findMotion, setFindMotion] = createSignal<"open" | "closing">("open");
  const [displaySuggestions, setDisplaySuggestions] = createSignal<SuggestionItem[]>([]);
  const [displayQuery, setDisplayQuery] = createSignal("");
  const [suggestionsMotion, setSuggestionsMotion] = createSignal<"open" | "closing">("open");

  const engineSearchUrl = (query: string) =>
    formatSearchUrl(bridge.searchEngine(), query);

  // Merge ranked local results + optional web suggestions + explicit search row,
  // capped at 6 total rows (5 suggestions + final search row).
  const composedSuggestions = createMemo<SuggestionItem[]>(() => {
    const q = bridge.suggestQuery().trim();
    if (!q) return [];
    const local =
      bridge.localSuggestionsQuery() === q ? bridge.suggestions() : [];
    const web =
      bridge.webSuggestions().query === q ? bridge.webSuggestions().items : [];
    const out: SuggestionItem[] = [];
    for (const item of local) {
      if (out.length >= 5) break;
      out.push({ ...item, bookmarked: item.bookmarked || item.kind === "bookmark" });
    }
    const seen = new Set(out.map((item) => (item.title || item.url).trim().toLowerCase()));
    for (const text of web) {
      if (out.length >= 5) break;
      const trimmed = text.trim();
      const key = trimmed.toLowerCase();
      if (!trimmed || seen.has(key)) continue;
      seen.add(key);
      out.push({
        url: engineSearchUrl(trimmed),
        title: trimmed,
        kind: "web",
        query: trimmed,
      });
    }
    out.push({
      url: engineSearchUrl(q),
      title: q,
      kind: "search",
      query: q,
    });
    return out.slice(0, 6);
  });

  createEffect(() => {
    const len = composedSuggestions().length;
    const selected = bridge.selectedSuggestion();
    if (selected >= len) {
      bridge.setSelectedSuggestion(len > 0 ? len - 1 : -1);
    }
  });

  createEffect(() => {
    const open = bridge.findOpen();
    clearTimeout(findCloseTimer);
    if (open) {
      findCloseTimer = undefined;
      setFindMounted(true);
      setFindMotion("open");
    } else if (findMounted()) {
      setFindMotion("closing");
      findCloseTimer = setTimeout(() => {
        setFindMounted(false);
        findCloseTimer = undefined;
      }, TOOLBAR_PANEL_EXIT_MS);
    }
  });

  createEffect(() => {
    const items = composedSuggestions();
    clearTimeout(suggestCloseTimer);
    if (items.length > 0) {
      suggestCloseTimer = undefined;
      setDisplayQuery(bridge.suggestQuery());
      setDisplaySuggestions(items);
      setSuggestionsMotion("open");
    } else if (displaySuggestions().length > 0) {
      setSuggestionsMotion("closing");
      suggestCloseTimer = setTimeout(() => {
        setDisplaySuggestions([]);
        suggestCloseTimer = undefined;
      }, TOOLBAR_PANEL_EXIT_MS);
    }
  });

  // The toolbar height never grows for suggestions: they render in a separate
  // floating WebView popup over the page (like G-Shield / media popups).
  createEffect(() => {
    let height = bridge.verticalTabs() ? VERTICAL_BASE_HEIGHT : BASE_HEIGHT;
    if (findMounted()) height += FIND_HEIGHT;
    postIpc({ type: "toolbar_height", height });
  });

  // Mirror the suggestion overlay state into the floating suggestions popup.
  createEffect(() => {
    const items = displaySuggestions();
    const count = items.length;
    if (count === 0) {
      postIpc({
        type: "suggestions_render",
        items: [],
        query: "",
        selected_index: -1,
        opening: false,
        closing: false,
        height: 0,
      });
      return;
    }
    postIpc({
      type: "suggestions_render",
      items,
      query: displayQuery(),
      selected_index: bridge.selectedSuggestion(),
      opening: suggestionsMotion() === "open",
      closing: suggestionsMotion() === "closing",
      height: Math.min(count * 40 + 8, 248),
      engine_name: bridge.searchEngine().name,
    });
  });

  const closeAllPopups = () => {
    postIpc({ type: "gshield_popup_close" });
    postIpc({ type: "downloads_popup_close" });
    postIpc({ type: "island_popup_close" });
    postIpc({ type: "site_menu_close" });
  };

  const handleKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      closeAllPopups();
    }
    const ctrl = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    if (ctrl && !e.shiftKey && !e.altKey) {
      if (key === "t") {
        e.preventDefault();
        postIpc({ type: "new_tab" });
      } else if (key === "w") {
        e.preventDefault();
        postIpc({ type: "close_active_tab" });
      } else if (key === "l") {
        e.preventDefault();
        bridge.focusUrl();
      } else if (key === "r") {
        e.preventDefault();
        postIpc({ type: "reload" });
      } else if (key === "f") {
        e.preventDefault();
        bridge.openFind();
      } else if (key === "d") {
        e.preventDefault();
        postIpc({ type: "toggle_bookmark" });
      } else if (key === "tab") {
        e.preventDefault();
        postIpc({ type: "next_tab" });
      } else if (key === "=" || key === "+") {
        e.preventDefault();
        postIpc({ type: "zoom_in" });
      } else if (key === "-") {
        e.preventDefault();
        postIpc({ type: "zoom_out" });
      } else if (key === "0") {
        e.preventDefault();
        postIpc({ type: "zoom_reset" });
      }
    } else if (ctrl && e.shiftKey && !e.altKey) {
      if (key === "t") {
        e.preventDefault();
        postIpc({ type: "reopen_tab" });
      } else if (key === "n") {
        e.preventDefault();
        postIpc({ type: "open_incognito" });
      } else if (key === "tab") {
        e.preventDefault();
        postIpc({ type: "prev_tab" });
      }
    } else if (e.altKey && !ctrl) {
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        postIpc({ type: "back" });
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        postIpc({ type: "forward" });
      }
    } else if (e.key === "F5") {
      e.preventDefault();
      postIpc({ type: "reload" });
    }
  };

  const handlePointerDown = (e: PointerEvent) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest('[data-popup-toggle="true"]')) return;
    closeAllPopups();
  };

  onMount(() => {
    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("pointerdown", handlePointerDown);
    window.__gbrowsePickSuggestion = (url) => navigateTo(url);
    window.__gbrowseCloseSuggestions = () => bridge.closeSuggestions();
    // One-time handshake: Rust pushes state right after building the webview,
    // before this bundle executed. Ask it to re-sync everything (tabs, url,
    // loading, bookmark, nav, shield, now-playing, downloads, incognito).
    postIpc({ type: "request_toolbar_state" });
  });

  onCleanup(() => {
    window.removeEventListener("keydown", handleKeyDown);
    window.removeEventListener("pointerdown", handlePointerDown);
    window.__gbrowsePickSuggestion = undefined;
    window.__gbrowseCloseSuggestions = undefined;
    clearTimeout(suggestTimer);
    clearTimeout(findCloseTimer);
    clearTimeout(suggestCloseTimer);
  });

  const handleUrlInput = (value: string) => {
    bridge.markUrlDirty();
    bridge.setUrl(value);
    clearTimeout(suggestTimer);
    const trimmed = value.trim();
    if (!trimmed) {
      bridge.closeSuggestions();
      return;
    }
    bridge.setSuggestQuery(trimmed);
    bridge.clearWebSuggestions();
    bridge.setSelectedSuggestion(-1);
    suggestTimer = setTimeout(() => {
      postIpc({ type: "suggest", query: trimmed });
    }, 80);
  };

  const navigateTo = (target: string) => {
    clearTimeout(suggestTimer);
    bridge.markUrlClean();
    bridge.closeSuggestions();
    postIpc({ type: "navigate", url: target });
    bridge.urlInput()?.blur();
  };

  const handleUrlSubmit = () => {
    const items = composedSuggestions();
    const sel = bridge.selectedSuggestion();
    if (sel >= 0 && items[sel]) {
      navigateTo(items[sel].url);
      return;
    }
    const trimmed = bridge.url().trim();
    bridge.closeSuggestions();
    if (trimmed) {
      navigateTo(trimmed);
    }
  };

  const deleteSelectedHistorySuggestion = () => {
    const items = composedSuggestions();
    const sel = bridge.selectedSuggestion();
    const item = sel >= 0 ? items[sel] : undefined;
    if (!item || item.kind !== "history") return false;
    bridge.removeLocalSuggestion(item.url);
    postIpc({ type: "remove_history", url: item.url });
    const remaining = items.length - 1;
    bridge.setSelectedSuggestion(remaining > 0 ? Math.min(sel, remaining - 1) : -1);
    return true;
  };

  const handleUrlKeyDown = (e: KeyboardEvent) => {
    const items = composedSuggestions();
    if (e.key === "Escape") {
      bridge.closeSuggestions();
      bridge.urlInput()?.blur();
      return;
    }
    if (!items.length) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      bridge.setSelectedSuggestion((prev) => (prev + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      bridge.setSelectedSuggestion((prev) => (prev <= 0 ? items.length - 1 : prev - 1));
    } else if (e.key === "Delete") {
      if (deleteSelectedHistorySuggestion()) {
        e.preventDefault();
      }
    }
  };

  return (
    <div
      class="flex w-full flex-col"
      data-vertical-tabs={bridge.verticalTabs() ? "true" : "false"}
    >
      <Show when={!bridge.verticalTabs()}>
        <TabStrip
          tabs={bridge.tabs()}
          activeId={bridge.activeId()}
          incognito={bridge.incognito()}
          onSelect={(id) => postIpc({ type: "select_tab", id })}
          onClose={(id) => postIpc({ type: "close_tab", id })}
          onToggleMute={(id) => postIpc({ type: "toggle_mute", id })}
          onReorder={(from_id, to_id) => postIpc({ type: "reorder_tab", from_id, to_id })}
          onNewTab={() => postIpc({ type: "new_tab" })}
          onMinimize={() => postIpc({ type: "win_minimize" })}
          onMaximize={() => postIpc({ type: "win_maximize" })}
          onCloseWindow={() => postIpc({ type: "win_close" })}
          onDragStart={() => postIpc({ type: "win_drag" })}
        />
      </Show>

      <NavBar
        verticalTabs={bridge.verticalTabs()}
        searchEngineName={bridge.searchEngine().name}
        onMinimize={() => postIpc({ type: "win_minimize" })}
        onMaximize={() => postIpc({ type: "win_maximize" })}
        onCloseWindow={() => postIpc({ type: "win_close" })}
        onDragStart={() => postIpc({ type: "win_drag" })}
        url={bridge.url()}
        isLoading={bridge.isLoading()}
        isBookmarked={bridge.isBookmarked()}
        canGoBack={bridge.canGoBack()}
        canGoForward={bridge.canGoForward()}
        gshieldEnabled={bridge.gshieldEnabled()}
        gshieldCount={bridge.gshieldCount()}
        nowPlaying={bridge.nowPlaying()}
        bands={bridge.bands()}
        activeDownloads={bridge.activeDownloads()}
        siteMenuOpen={bridge.siteMenuOpen()}
        activeSuggestion={bridge.selectedSuggestion()}
        setInputRef={bridge.setUrlInput}
        onUrlInput={handleUrlInput}
        onUrlSubmit={handleUrlSubmit}
        onUrlKeyDown={handleUrlKeyDown}
        onUrlFocus={() => {
          bridge.markUrlClean();
          bridge.urlInput()?.select();
        }}
        onUrlBlur={() => {
          bridge.markUrlClean();
          setTimeout(bridge.closeSuggestions, 140);
        }}
        onBack={() => postIpc({ type: "back" })}
        onForward={() => postIpc({ type: "forward" })}
        onReloadOrStop={() => postIpc({ type: bridge.isLoading() ? "stop" : "reload" })}
        onHome={() => postIpc({ type: "home" })}
        onToggleBookmark={() => postIpc({ type: "toggle_bookmark" })}
        onToggleGShieldPanel={(e) => {
          e.stopPropagation();
          bridge.closeSuggestions();
          bridge.setFindOpen(false);
          postIpc({ type: "gshield_popup_toggle" });
        }}
        onToggleIslandPanel={(e) => {
          e.stopPropagation();
          bridge.closeSuggestions();
          bridge.setFindOpen(false);
          postIpc({ type: "island_popup_toggle" });
        }}
        onToggleSiteMenu={(e) => {
          e.stopPropagation();
          bridge.closeSuggestions();
          bridge.setFindOpen(false);
          const anchorLeft = (e.currentTarget as HTMLElement).getBoundingClientRect().left;
          postIpc({ type: "site_menu_toggle", anchor_left: anchorLeft });
        }}
        onToggleDownloadsPanel={(e) => {
          e.stopPropagation();
          bridge.closeSuggestions();
          bridge.setFindOpen(false);
          postIpc({ type: "downloads_popup_toggle" });
        }}
        onToggleFind={() => {
          if (bridge.findOpen()) bridge.setFindOpen(false);
          else bridge.openFind();
        }}
        onOpenIncognito={() => postIpc({ type: "open_incognito" })}
        onOpenSettings={() => postIpc({ type: "open_settings" })}
      />

      <Show when={findMounted()}>
        <div
          class="motion-expand"
          classList={{
            "motion-open": findMotion() === "open",
            "motion-closing": findMotion() === "closing",
          }}
        >
          <FindBar
            query={bridge.findQuery()}
            setInputRef={bridge.setFindInput}
            onInput={bridge.setFindQuery}
            onFind={(backwards) => {
              const q = bridge.findQuery();
              if (q) postIpc({ type: "find", query: q, backwards });
            }}
            onClose={() => bridge.setFindOpen(false)}
          />
        </div>
      </Show>

    </div>
  );
}
