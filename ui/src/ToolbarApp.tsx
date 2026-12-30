import { Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { FindBar } from "./components/FindBar";
import { NavBar } from "./components/NavBar";
import { Suggestions } from "./components/Suggestions";
import { TabStrip } from "./components/TabStrip";
import { postIpc, type NowPlayingData, type SuggestionItem, type TabItem } from "./ipc";

const BASE_HEIGHT = 82;
const FIND_HEIGHT = 38;

export function ToolbarApp() {
  const [tabs, setTabs] = createSignal<TabItem[]>([]);
  const [activeId, setActiveId] = createSignal(0);
  const [url, setUrl] = createSignal("");
  const [isLoading, setIsLoading] = createSignal(false);
  const [isBookmarked, setIsBookmarked] = createSignal(false);
  const [incognito, setIncognito] = createSignal(false);
  const [canGoBack, setCanGoBack] = createSignal(false);
  const [canGoForward, setCanGoForward] = createSignal(false);

  const [gblockEnabled, setGblockEnabled] = createSignal(true);
  const [gblockCount, setGblockCount] = createSignal(0);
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
  const [selectedSuggestion, setSelectedSuggestion] = createSignal(-1);

  const [activeDownloads, setActiveDownloads] = createSignal(0);
  const [downloadText, setDownloadText] = createSignal<string | null>(null);
  const [downloadDone, setDownloadDone] = createSignal(false);

  let urlInputEl: HTMLInputElement | undefined;
  let findInputEl: HTMLInputElement | undefined;
  let suggestTimer: ReturnType<typeof setTimeout> | undefined;
  let dlTimer: ReturnType<typeof setTimeout> | undefined;

  const closeSuggestions = () => {
    setSuggestions([]);
    setSelectedSuggestion(-1);
  };

  const openFind = () => {
    closeSuggestions();
    postIpc({ type: "gblock_popup_close" });
    setFindOpen(true);
    setTimeout(() => {
      findInputEl?.focus();
      findInputEl?.select();
    }, 10);
  };

  const focusUrl = () => {
    urlInputEl?.focus();
    urlInputEl?.select();
  };

  // Automatically report exact toolbar height to Rust whenever overlays open/close.
  createEffect(() => {
    let height = BASE_HEIGHT;
    if (findOpen()) height += FIND_HEIGHT;
    const count = suggestions().length;
    if (count > 0) height += Math.min(count * 32 + 12, 204);
    postIpc({ type: "toolbar_height", height });
  });

  const handleKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      postIpc({ type: "gblock_popup_close" });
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
        focusUrl();
      } else if (key === "r") {
        e.preventDefault();
        postIpc({ type: "reload" });
      } else if (key === "f") {
        e.preventDefault();
        openFind();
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
    postIpc({ type: "gblock_popup_close" });
    postIpc({ type: "downloads_popup_close" });
    postIpc({ type: "island_popup_close" });
  };

  onMount(() => {
    window.addEventListener("keydown", handleKeyDown);
    window.addEventListener("pointerdown", handlePointerDown);

    window.__gbrowseSetTabs = (payload) => {
      setTabs(payload.tabs);
      setActiveId(payload.active_id);
    };

    window.__gbrowseSetUrl = (nextUrl) => {
      if (document.activeElement !== urlInputEl) {
        setUrl(nextUrl);
      }
    };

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

    window.__gbrowseSetIncognito = (on) => {
      const enabled = Boolean(on);
      setIncognito(enabled);
      if (enabled) {
        document.documentElement.dataset.incognito = "true";
      } else {
        delete document.documentElement.dataset.incognito;
      }
    };

    window.__gbrowseFocusUrl = focusUrl;
    window.__gbrowseOpenFind = openFind;

    window.__gbrowseSetSuggestions = (items) => {
      if (document.activeElement !== urlInputEl || !items?.length) {
        closeSuggestions();
        return;
      }
      setSuggestions(items);
      setSelectedSuggestion(-1);
    };

    window.__gbrowseSetActiveDownloads = (count) => {
      setActiveDownloads(count || 0);
    };

    window.__gbrowseDownloadStatus = (text, done) => {
      clearTimeout(dlTimer);
      setDownloadText(text);
      setDownloadDone(Boolean(done));
      if (done) {
        dlTimer = setTimeout(() => setDownloadText(null), 4500);
      }
    };

    window.__gblockUpdate = (enabled, count) => {
      setGblockEnabled(Boolean(enabled));
      setGblockCount(count || 0);
    };

    window.__gbrowseSetNowPlaying = (payload) => {
      if (payload) setNowPlaying(payload);
    };

    window.__gbrowseSetAudioBands = (next) => {
      if (Array.isArray(next)) setBands(next);
    };
  });

  onCleanup(() => {
    window.removeEventListener("keydown", handleKeyDown);
    window.removeEventListener("pointerdown", handlePointerDown);
    clearTimeout(suggestTimer);
    clearTimeout(dlTimer);
  });

  const handleUrlInput = (value: string) => {
    setUrl(value);
    clearTimeout(suggestTimer);
    const trimmed = value.trim();
    if (!trimmed) {
      closeSuggestions();
      return;
    }
    suggestTimer = setTimeout(() => {
      postIpc({ type: "suggest", query: trimmed });
    }, 80);
  };

  const navigateTo = (target: string) => {
    closeSuggestions();
    postIpc({ type: "navigate", url: target });
    urlInputEl?.blur();
  };

  const handleUrlSubmit = () => {
    const items = suggestions();
    const sel = selectedSuggestion();
    if (sel >= 0 && items[sel]) {
      navigateTo(items[sel].url);
      return;
    }
    const trimmed = url().trim();
    closeSuggestions();
    if (trimmed) {
      navigateTo(trimmed);
    }
  };

  const handleUrlKeyDown = (e: KeyboardEvent) => {
    const items = suggestions();
    if (!items.length) {
      if (e.key === "Escape") urlInputEl?.blur();
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedSuggestion((prev) => (prev + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedSuggestion((prev) => (prev - 1 + items.length) % items.length);
    } else if (e.key === "Escape") {
      closeSuggestions();
      urlInputEl?.blur();
    }
  };

  return (
    <div class="flex w-full flex-col">
      <TabStrip
        tabs={tabs()}
        activeId={activeId()}
        incognito={incognito()}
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

      <NavBar
        url={url()}
        isLoading={isLoading()}
        isBookmarked={isBookmarked()}
        canGoBack={canGoBack()}
        canGoForward={canGoForward()}
        gblockEnabled={gblockEnabled()}
        gblockCount={gblockCount()}
        nowPlaying={nowPlaying()}
        bands={bands()}
        activeDownloads={activeDownloads()}
        downloadText={downloadText()}
        downloadDone={downloadDone()}
        setInputRef={(el) => {
          urlInputEl = el;
        }}
        onUrlInput={handleUrlInput}
        onUrlSubmit={handleUrlSubmit}
        onUrlKeyDown={handleUrlKeyDown}
        onUrlFocus={() => urlInputEl?.select()}
        onUrlBlur={() => setTimeout(closeSuggestions, 140)}
        onBack={() => postIpc({ type: "back" })}
        onForward={() => postIpc({ type: "forward" })}
        onReloadOrStop={() => postIpc({ type: isLoading() ? "stop" : "reload" })}
        onHome={() => postIpc({ type: "home" })}
        onToggleBookmark={() => postIpc({ type: "toggle_bookmark" })}
        onToggleGBlockPanel={(e) => {
          e.stopPropagation();
          closeSuggestions();
          setFindOpen(false);
          postIpc({ type: "gblock_popup_toggle" });
        }}
        onToggleIslandPanel={(e) => {
          e.stopPropagation();
          closeSuggestions();
          setFindOpen(false);
          postIpc({ type: "island_popup_toggle" });
        }}
        onToggleDownloadsPanel={(e) => {
          e.stopPropagation();
          closeSuggestions();
          setFindOpen(false);
          postIpc({ type: "downloads_popup_toggle" });
        }}
        onToggleFind={() => {
          if (findOpen()) setFindOpen(false);
          else openFind();
        }}
        onOpenIncognito={() => postIpc({ type: "open_incognito" })}
        onOpenSettings={() => postIpc({ type: "open_settings" })}
        onDismissDownload={() => setDownloadText(null)}
      />

      <Show when={findOpen()}>
        <FindBar
          query={findQuery()}
          setInputRef={(el) => {
            findInputEl = el;
          }}
          onInput={setFindQuery}
          onFind={(backwards) => {
            const q = findQuery();
            if (q) postIpc({ type: "find", query: q, backwards });
          }}
          onClose={() => setFindOpen(false)}
        />
      </Show>

      <Show when={suggestions().length > 0}>
        <Suggestions
          items={suggestions()}
          selectedIndex={selectedSuggestion()}
          onPick={navigateTo}
        />
      </Show>
    </div>
  );
}
