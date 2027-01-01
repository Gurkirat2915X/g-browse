import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import { Globe, Plus, Search, Settings, VenetianMask, Volume2, VolumeX, X } from "lucide-solid";
import type { TabRecord } from "../ipc";
import { postIpc } from "../ipc";

interface SidebarProps {
  tabs: TabRecord[];
  activeId: number;
  incognito?: boolean;
  onSelect: (id: number) => void;
  onClose: (id: number) => void;
  onToggleMute: (id: number) => void;
  onReorder: (fromId: number, toId: number) => void;
  onNewTab: () => void;
  onDragStart: () => void;
  onMaximize: () => void;
}

const COLLAPSED_MAX_WIDTH = 90;

export function Sidebar(props: SidebarProps) {
  const [draggedId, setDraggedId] = createSignal<number | null>(null);
  const [dragOverId, setDragOverId] = createSignal<number | null>(null);
  const [brokenFavicons, setBrokenFavicons] = createSignal<Record<string, boolean>>({});
  const [closingIds, setClosingIds] = createSignal<Set<number>>(new Set());
  const [collapsed, setCollapsed] = createSignal(
    typeof window !== "undefined" && window.innerWidth <= COLLAPSED_MAX_WIDTH
  );

  let tablistEl: HTMLDivElement | undefined;
  const closeTimers = new Map<number, ReturnType<typeof setTimeout>>();
  let cleanupResize: (() => void) | undefined;

  onMount(() => {
    const updateCollapsed = () => setCollapsed(window.innerWidth <= COLLAPSED_MAX_WIDTH);
    updateCollapsed();
    window.addEventListener("resize", updateCollapsed);
    const observer =
      typeof ResizeObserver !== "undefined" ? new ResizeObserver(updateCollapsed) : null;
    if (observer) {
      observer.observe(document.documentElement);
      observer.observe(document.body);
    }
    cleanupResize = () => {
      window.removeEventListener("resize", updateCollapsed);
      observer?.disconnect();
    };
  });

  onCleanup(() => {
    cleanupResize?.();
    for (const timer of closeTimers.values()) clearTimeout(timer);
    closeTimers.clear();
  });

  const closeWithAnimation = (id: number) => {
    if (closingIds().has(id)) return;
    setClosingIds((prev) => new Set(prev).add(id));
    const timer = setTimeout(() => {
      closeTimers.delete(id);
      setClosingIds((prev) => {
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
      props.onClose(id);
    }, 150);
    closeTimers.set(id, timer);
  };

  const isSettingsTab = (url: string) => {
    const lower = url.replace(/%20/g, " ").replace(/\\/g, "/").toLowerCase();
    return lower === "g-browse://settings" || lower.endsWith("/g-browse/settings.html");
  };

  const tabRows = () =>
    tablistEl ? Array.from(tablistEl.querySelectorAll<HTMLElement>('[data-tab="true"]')) : [];

  const rowIdOf = (el: HTMLElement) => {
    const id = Number(el.dataset.tabId);
    return Number.isNaN(id) ? null : id;
  };

  const handleTablistKeyDown = (e: KeyboardEvent) => {
    const rows = tabRows();
    if (!rows.length) return;
    const target = e.target as HTMLElement | null;
    const row = target?.closest<HTMLElement>('[data-tab="true"]');
    const onRowButton = row !== null && target?.closest("button") !== null;
    const currentIndex = row ? rows.indexOf(row) : -1;

    const focusAndSelect = (el: HTMLElement | undefined) => {
      if (!el) return;
      el.focus();
      const id = rowIdOf(el);
      if (id !== null) props.onSelect(id);
    };

    switch (e.key) {
      case "ArrowDown": {
        e.preventDefault();
        const next = currentIndex < 0 ? 0 : Math.min(currentIndex + 1, rows.length - 1);
        focusAndSelect(rows[next]);
        break;
      }
      case "ArrowUp": {
        e.preventDefault();
        if (currentIndex > 0) focusAndSelect(rows[currentIndex - 1]);
        break;
      }
      case "Home": {
        e.preventDefault();
        rows[0]?.focus();
        break;
      }
      case "End": {
        e.preventDefault();
        rows[rows.length - 1]?.focus();
        break;
      }
      case "Enter":
      case " ": {
        if (!row || onRowButton) return;
        e.preventDefault();
        const id = rowIdOf(row);
        if (id !== null) props.onSelect(id);
        break;
      }
      case "Delete": {
        if (!row || onRowButton) return;
        e.preventDefault();
        const id = rowIdOf(row);
        if (id !== null) props.onClose(id);
        break;
      }
    }
  };

  return (
    <div
      data-sidebar="true"
      class="flex h-full w-full flex-col overflow-hidden border-r border-border bg-bg-strip text-xs select-none"
      onMouseEnter={() => postIpc({ type: "sidebar_hover", hovered: true })}
      onMouseLeave={() => postIpc({ type: "sidebar_hover", hovered: false })}
    >
      <div
        class="flex h-10 shrink-0 items-center border-b border-border-soft"
        classList={{
          "gap-1 px-1.5": collapsed(),
          "gap-2 pr-2 pl-3": !collapsed(),
        }}
        onMouseDown={(e) => {
          if (e.button === 0 && e.target === e.currentTarget) props.onDragStart();
        }}
        onDblClick={(e) => {
          if (e.target === e.currentTarget) props.onMaximize();
        }}
      >
        <button
          type="button"
          class="motion-press inline-flex shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          classList={{ "h-5 w-5": collapsed(), "h-7 w-7": !collapsed() }}
          title="New Tab (Ctrl+T)"
          aria-label="New tab"
          onClick={props.onNewTab}
        >
          <Plus size={16} stroke-width={2} />
        </button>
        <span
          class="sidebar-reveal flex min-w-0 flex-1 items-center gap-1.5 truncate text-[11px] font-semibold tracking-wide text-text-dim uppercase"
          classList={{ "sidebar-label-hidden": collapsed(), hidden: collapsed() }}
        >
          <Show when={props.incognito}>
            <VenetianMask size={13} stroke-width={2} class="shrink-0 text-text-muted" />
          </Show>
          Tabs
        </span>
        <button
          type="button"
          data-sidebar-tab-search="true"
          class="motion-press inline-flex shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          classList={{ "h-5 w-5": collapsed(), "h-7 w-7": !collapsed() }}
          title="Search tabs & recently closed (Ctrl+Shift+A)"
          aria-label="Search tabs and recently closed"
          onClick={() => postIpc({ type: "open_tab_search" })}
        >
          <Search size={15} stroke-width={2} />
        </button>
      </div>

      <div
        ref={tablistEl}
        role="tablist"
        aria-label="Browser tabs"
        aria-orientation="vertical"
        class="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-1.5"
        onKeyDown={handleTablistKeyDown}
      >
        <For each={props.tabs}>
          {(tab) => {
            const isActive = () => tab.id === props.activeId;
            return (
              <div
                data-tab="true"
                data-tab-id={tab.id}
                data-sidebar-tab="true"
                role="tab"
                aria-selected={isActive() ? "true" : "false"}
                tabIndex={isActive() ? 0 : -1}
                draggable={true}
                title={collapsed() ? tab.title() || "New Tab" : tab.url()}
                class="group relative flex h-[34px] w-full shrink-0 cursor-pointer items-center gap-2 overflow-hidden rounded-lg border pl-2 transition-colors"
                classList={{
                  "pr-0": collapsed(),
                  "pr-2": !collapsed(),
                  "border-border bg-bg-nav text-text-strong shadow-sm": isActive(),
                  "border-transparent text-text-muted hover:bg-bg-tab-hover hover:text-text-strong":
                    !isActive(),
                  "border-t-2 border-t-accent": dragOverId() === tab.id && draggedId() !== tab.id,
                  "tab-closing": closingIds().has(tab.id),
                }}
                onClick={() => props.onSelect(tab.id)}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    closeWithAnimation(tab.id);
                  }
                }}
                onDragStart={(e) => {
                  setDraggedId(tab.id);
                  e.dataTransfer?.setData("text/plain", String(tab.id));
                }}
                onDragOver={(e) => {
                  e.preventDefault();
                  if (draggedId() !== null && draggedId() !== tab.id) {
                    setDragOverId(tab.id);
                  }
                }}
                onDragLeave={() => {
                  if (dragOverId() === tab.id) setDragOverId(null);
                }}
                onDrop={(e) => {
                  e.preventDefault();
                  const from = draggedId();
                  setDraggedId(null);
                  setDragOverId(null);
                  if (from !== null && from !== tab.id) {
                    props.onReorder(from, tab.id);
                  }
                }}
                onDragEnd={() => {
                  setDraggedId(null);
                  setDragOverId(null);
                }}
              >
                <Show when={isActive()}>
                  <span
                    class="pointer-events-none absolute top-1/2 left-0 h-4 w-[2px] -translate-y-1/2 rounded-r bg-accent"
                    aria-hidden="true"
                  />
                </Show>
                <span class="relative flex h-6 w-6 shrink-0 items-center justify-center">
                  <Show
                    when={!tab.is_loading()}
                    fallback={
                      <span class="anim-tab-dot h-[7px] w-[7px] shrink-0 rounded-full bg-sky-400" />
                    }
                  >
                    <Show
                      when={!isSettingsTab(tab.url())}
                      fallback={<Settings size={15} stroke-width={2} class="shrink-0 text-text-muted" />}
                    >
                      <Show
                        when={tab.favicon() && !brokenFavicons()[tab.favicon()!]}
                        fallback={<Globe size={15} stroke-width={1.9} class="shrink-0 text-text-dim" />}
                      >
                        <img
                          class="h-4 w-4 shrink-0 rounded-[3px] object-contain"
                          src={tab.favicon()!}
                          alt=""
                          onError={() => {
                            const failed = tab.favicon();
                            if (failed) {
                              setBrokenFavicons((prev) => ({ ...prev, [failed]: true }));
                            }
                          }}
                        />
                      </Show>
                    </Show>
                  </Show>
                  <Show when={collapsed() && (tab.is_playing_audio() || tab.is_muted())}>
                    <span
                      class="absolute -right-0.5 -bottom-0.5 h-[7px] w-[7px] rounded-full ring-2 ring-bg-strip"
                      classList={{
                        "bg-dl-fg": !tab.is_muted(),
                        "bg-text-dim": tab.is_muted(),
                      }}
                      aria-hidden="true"
                    />
                  </Show>
                </span>
                <span
                  class="sidebar-reveal min-w-0 flex-1 truncate"
                  classList={{
                    "sidebar-label-hidden": collapsed(),
                    "opacity-65": tab.lazy(),
                  }}
                >
                  {tab.title() || "New Tab"}
                </span>
                <Show when={tab.is_playing_audio() || tab.is_muted()}>
                  <button
                    type="button"
                    class="sidebar-reveal inline-flex h-[18px] w-[18px] shrink-0 cursor-pointer items-center justify-center rounded bg-transparent hover:bg-bg-hover"
                    classList={{
                      "sidebar-label-hidden": collapsed(),
                      "text-text-dim": tab.is_muted(),
                      "text-dl-fg": !tab.is_muted(),
                    }}
                    title={tab.is_muted() ? "Unmute tab" : "Mute tab"}
                    aria-label={tab.is_muted() ? "Unmute tab" : "Mute tab"}
                    onClick={(e) => {
                      e.stopPropagation();
                      props.onToggleMute(tab.id);
                    }}
                  >
                    {tab.is_muted() ? (
                      <VolumeX size={13} stroke-width={2} />
                    ) : (
                      <Volume2 size={13} stroke-width={2} />
                    )}
                  </button>
                </Show>
                <button
                  type="button"
                  tabIndex={-1}
                  class="sidebar-reveal inline-flex h-[18px] w-[18px] shrink-0 cursor-pointer items-center justify-center rounded bg-transparent text-text-dim hover:bg-bg-hover hover:text-text-strong"
                  classList={{
                    "sidebar-label-hidden": collapsed(),
                    "opacity-100": !collapsed() && isActive(),
                    "opacity-0 group-hover:opacity-100": !collapsed() && !isActive(),
                  }}
                  title="Close tab"
                  aria-label={`Close ${tab.title() || "New Tab"}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    closeWithAnimation(tab.id);
                  }}
                >
                  <X size={13} stroke-width={2} />
                </button>
              </div>
            );
          }}
        </For>
      </div>
    </div>
  );
}
