import "./theme";
import { createSignal } from "solid-js";
import { render } from "solid-js/web";
import { ToolbarApp, type ToolbarBridge } from "./ToolbarApp";
import { activeSearchEngine } from "./searchEngine";
import { applyArtworkThemeFromUrl, resetArtTheme } from "./artTheme";
import {
  postIpc,
  type NowPlayingData,
  type SuggestionItem,
  type TabItem,
  type TabRecord,
  type WebSuggestionsPayload,
} from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

function createTabRecord(tab: TabItem): TabRecord {
  const [title, setTitle] = createSignal(tab.title);
  const [url, setUrl] = createSignal(tab.url);
  const [favicon, setFavicon] = createSignal<string | null | undefined>(tab.favicon);
  const [isLoading, setIsLoading] = createSignal(tab.is_loading);
  const [isPlayingAudio, setIsPlayingAudio] = createSignal(tab.is_playing_audio);
  const [isMuted, setIsMuted] = createSignal(tab.is_muted);
  const [lazy, setLazy] = createSignal(tab.lazy);
  return {
    id: tab.id,
    title,
    setTitle,
    url,
    favicon,
    is_loading: isLoading,
    is_playing_audio: isPlayingAudio,
    is_muted: isMuted,
    lazy,
    update(next) {
      setTitle(next.title);
      setUrl(next.url);
      setFavicon(next.favicon);
      setIsLoading(next.is_loading);
      setIsPlayingAudio(next.is_playing_audio);
      setIsMuted(next.is_muted);
      setLazy(next.lazy);
    },
  };
}

// Rust pushes state into this webview via evaluate_script calls to the
// window.__gbrowse* callbacks, starting immediately after the webview is built
// (src/main.rs) â€” potentially before this bundle executes or before the
// component mounts. All signals and callbacks therefore live at module scope,
// not inside onMount, so early pushes land in live signals instead of being
// dropped. ToolbarApp additionally sends a `request_toolbar_state` handshake on
// mount so Rust re-syncs anything pushed before the bundle ran.
const [tabs, setTabs] = createSignal<TabRecord[]>([]);
const [activeId, setActiveId] = createSignal(0);
const [url, setUrl] = createSignal("");
const [isLoading, setIsLoading] = createSignal(false);
const [isBookmarked, setIsBookmarked] = createSignal(false);
const [incognito, setIncognito] = createSignal(Boolean(window.__gbrowseInitialIncognito));
if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}
const [verticalTabs, setVerticalTabs] = createSignal(false);
const [canGoBack, setCanGoBack] = createSignal(false);
const [canGoForward, setCanGoForward] = createSignal(false);

const [gshieldEnabled, setGshieldEnabled] = createSignal(true);
const [gshieldCount, setGshieldCount] = createSignal(0);
const [nowPlaying, setNowPlaying] = createSignal<NowPlayingData>({
  is_playing: false,
  tab_id: 0,
  title: "",
  artist: "",
  artwork: "",
  is_muted: false,
});
const [bands, setBands] = createSignal<number[]>([0, 0, 0, 0, 0, 0]);

const [findOpen, setFindOpen] = createSignal(false);
const [findQuery, setFindQuery] = createSignal("");

const [suggestions, setSuggestions] = createSignal<SuggestionItem[]>([]);
const [localSuggestionsQuery, setLocalSuggestionsQuery] = createSignal("");
const [suggestQuery, setSuggestQuery] = createSignal("");
const [webSuggestions, setWebSuggestions] = createSignal<WebSuggestionsPayload>({
  query: "",
  items: [],
});
const [selectedSuggestion, setSelectedSuggestion] = createSignal(-1);

const [activeDownloads, setActiveDownloads] = createSignal(0);
const [siteMenuOpen, setSiteMenuOpen] = createSignal(false);

let urlInputEl: HTMLInputElement | undefined;
let findInputEl: HTMLInputElement | undefined;
// True only while the user has edited the URL field without submitting or
// leaving it. Host-pushed URL updates must not clobber what the user is
// typing, but a merely-focused (unedited) field still follows navigations.
let urlDirty = false;

const markUrlDirty = () => {
  urlDirty = true;
};
const markUrlClean = () => {
  urlDirty = false;
};

// Rust re-serializes the full tab list on every push, so reconcile into
// stable per-tab records keyed by id: create missing records, update existing
// records' signals in place, drop records for tabs that are gone.
const tabRecords = new Map<number, TabRecord>();

const closeSuggestions = () => {
  setSuggestions([]);
  setLocalSuggestionsQuery("");
  setWebSuggestions({ query: "", items: [] });
  setSuggestQuery("");
  setSelectedSuggestion(-1);
};

const clearWebSuggestions = () => {
  setWebSuggestions({ query: "", items: [] });
};

const removeLocalSuggestion = (url: string) => {
  setSuggestions((prev) => prev.filter((item) => item.url !== url));
};

const openFind = () => {
  closeSuggestions();
  postIpc({ type: "gshield_popup_close" });
  setFindOpen(true);
  setTimeout(() => {
    findInputEl?.focus();
    findInputEl?.select();
  }, 10);
};

const focusUrl = () => {
  urlDirty = false;
  urlInputEl?.focus();
  urlInputEl?.select();
};

const bridge: ToolbarBridge = {
  tabs,
  activeId,
  url,
  setUrl,
  isLoading,
  isBookmarked,
  incognito,
  searchEngine: activeSearchEngine,
  verticalTabs,
  canGoBack,
  canGoForward,
  gshieldEnabled,
  gshieldCount,
  nowPlaying,
  bands,
  findOpen,
  setFindOpen,
  findQuery,
  setFindQuery,
  suggestions,
  localSuggestionsQuery,
  suggestQuery,
  setSuggestQuery,
  webSuggestions,
  clearWebSuggestions,
  removeLocalSuggestion,
  selectedSuggestion,
  setSelectedSuggestion,
  activeDownloads,
  siteMenuOpen,
  setUrlInput: (el) => {
    urlInputEl = el;
  },
  setFindInput: (el) => {
    findInputEl = el;
  },
  markUrlDirty,
  markUrlClean,
  urlInput: () => urlInputEl,
  closeSuggestions,
  openFind,
  focusUrl,
};

window.__gbrowseSetTabs = (payload) => {
  if (payload.active_id !== activeId()) {
    // Tab switched: the new tab's URL should replace any stale edit.
    urlDirty = false;
  }
  const ordered: TabRecord[] = [];
  for (const tab of payload.tabs) {
    let record = tabRecords.get(tab.id);
    if (!record) {
      record = createTabRecord(tab);
      tabRecords.set(tab.id, record);
    } else {
      record.update(tab);
    }
    ordered.push(record);
  }
  const present = new Set(payload.tabs.map((tab) => tab.id));
  for (const id of [...tabRecords.keys()]) {
    if (!present.has(id)) tabRecords.delete(id);
  }
  setTabs(ordered);
  setActiveId(payload.active_id);
};

window.__gbrowseSetTabTitle = (id, title) => {
  tabRecords.get(id)?.setTitle(title);
};

window.__gbrowseSetUrl = (nextUrl) => {
  // Only suppress host URL updates while the user is actively editing the
  // field. A focused-but-unedited field (e.g. right after opening a new tab)
  // must still show navigations â€” including site-initiated ones â€” immediately.
  const editing =
    urlDirty && document.activeElement === urlInputEl && document.hasFocus();
  if (!editing) {
    urlDirty = false;
    setUrl(nextUrl);
  }
};

window.addEventListener("blur", () => {
  urlDirty = false;
});

window.__gbrowseSetLoading = (loading) => {
  setIsLoading(Boolean(loading));
};

window.__gbrowseSetBookmarked = (bookmarked) => {
  setIsBookmarked(Boolean(bookmarked));
};

window.__gbrowseSetNavState = (back, fwd) => {
  setCanGoBack(Boolean(back));
  setCanGoForward(Boolean(fwd));
};

window.__gbrowseSetVerticalTabs = (enabled) => {
  setVerticalTabs(Boolean(enabled));
};

window.__gbrowseSetIncognito = (on) => {
  const enabled = Boolean(on);
  setIncognito(enabled);
  // Incognito follows the selected theme/skin; the data attribute only drives
  // the incognito icon/badge and labels.
  if (enabled) {
    document.documentElement.dataset.incognito = "true";
  } else {
    delete document.documentElement.dataset.incognito;
  }
};

window.__gbrowseFocusUrl = focusUrl;
window.__gbrowseOpenFind = openFind;

window.__gbrowseSetSuggestions = (items, query) => {
  const current = urlInputEl?.value.trim() ?? "";
  if (document.activeElement !== urlInputEl) {
    closeSuggestions();
    return;
  }
  const q = typeof query === "string" ? query : current;
  if (typeof query === "string" && q !== current) return;
  if (Array.isArray(items) && items.length > 0) {
    setSuggestions(items);
    setSelectedSuggestion(-1);
  } else {
    setSuggestions([]);
  }
  setLocalSuggestionsQuery(q);
};

window.__gbrowseSetWebSuggestions = (payload) => {
  if (
    !payload ||
    typeof payload.query !== "string" ||
    !Array.isArray(payload.items) ||
    document.activeElement !== urlInputEl
  ) {
    return;
  }
  const current = urlInputEl?.value.trim() ?? "";
  if (payload.query !== current || payload.query !== suggestQuery()) return;
  setWebSuggestions({
    query: payload.query,
    items: payload.items
      .filter((item): item is string => typeof item === "string" && item.trim().length > 0)
      .slice(0, 8),
  });
};

window.__gbrowseSetSuggestionHover = (index) => {
  if (typeof index === "number") setSelectedSuggestion(index);
};

window.__gbrowseRemoveSuggestion = (url) => {
  if (typeof url === "string") removeLocalSuggestion(url);
};

window.__gbrowseSetActiveDownloads = (count) => {
  setActiveDownloads(count || 0);
};

window.__gshieldUpdate = (enabled, count) => {
  setGshieldEnabled(Boolean(enabled));
  setGshieldCount(count || 0);
};

resetArtTheme();
window.__gbrowseSetNowPlaying = (payload) => {
  if (payload) {
    setNowPlaying(payload);
    applyArtworkThemeFromUrl(payload.artwork);
  }
};

window.__gbrowseSetAudioBands = (next) => {
  if (Array.isArray(next)) setBands(next);
};

window.__gbrowseSetSiteMenuOpen = (open) => {
  setSiteMenuOpen(Boolean(open));
};

window.addEventListener("keydown", (e) => {
  if (!e.isTrusted) return;
  if (e.ctrlKey && e.shiftKey && !e.altKey) {
    const key = e.key.toLowerCase();
    if (key === "a") {
      e.preventDefault();
      postIpc({ type: "open_tab_search" });
    } else if (key === "delete") {
      e.preventDefault();
      postIpc({ type: "open_clear_data" });
    }
  }
});

const root = document.getElementById("root");
if (root) {
  render(() => <ToolbarApp bridge={bridge} />, root);
}
