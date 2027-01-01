import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import { Globe, Minus, Plus, Settings, Square, VenetianMask, Volume2, VolumeX, X } from "lucide-solid";
import type { TabRecord } from "../ipc";
import {
  prefersReducedMotion,
  springDuration,
  springEasing,
  springFallback,
} from "../motion";
import { Logo } from "./Logo";

interface TabStripProps {
  tabs: TabRecord[];
  activeId: number;
  incognito?: boolean;
  onSelect: (id: number) => void;
  onClose: (id: number) => void;
  onToggleMute: (id: number) => void;
  onReorder: (fromId: number, toId: number) => void;
  onNewTab: () => void;
  onMinimize: () => void;
  onMaximize: () => void;
  onCloseWindow: () => void;
  onDragStart: () => void;
}

export function TabStrip(props: TabStripProps) {
  const [draggedId, setDraggedId] = createSignal<number | null>(null);
  const [dragOverId, setDragOverId] = createSignal<number | null>(null);
  const [brokenFavicons, setBrokenFavicons] = createSignal<Record<string, boolean>>({});
  const [closingIds, setClosingIds] = createSignal<Set<number>>(new Set());

  let tablistEl: HTMLDivElement | undefined;
  const closeTimers = new Map<number, ReturnType<typeof setTimeout>>();
  const flipAnims = new Map<number, Animation>();
  let lastRects = new Map<number, DOMRect>();
  let flipRaf = 0;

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

  onCleanup(() => {
    for (const timer of closeTimers.values()) clearTimeout(timer);
    closeTimers.clear();
    if (flipRaf) cancelAnimationFrame(flipRaf);
    for (const anim of flipAnims.values()) anim.cancel();
    flipAnims.clear();
  });

  // FLIP animation for tab reorders / closes: spring existing tab nodes from
  // their previous x position into place.
  createEffect(() => {
    const orderKey = props.tabs.map((tab) => tab.id).join(",");
    void orderKey;
    if (flipRaf) cancelAnimationFrame(flipRaf);
    flipRaf = requestAnimationFrame(() => {
      flipRaf = 0;
      const rows = tabRows();
      const next = new Map<number, DOMRect>();
      for (const row of rows) {
        const id = rowIdOf(row);
        if (id === null || closingIds().has(id)) continue;
        const rect = row.getBoundingClientRect();
        next.set(id, rect);
        const prev = lastRects.get(id);
        if (prev && !prefersReducedMotion()) {
          const dx = prev.left - rect.left;
          if (Math.abs(dx) > 0.5) {
            flipAnims.get(id)?.cancel();
            const token = "spatial-fast" as const;
            const keyframes = [{ transform: `translateX(${dx}px)` }, { transform: "translateX(0)" }];
            const options = { duration: springDuration(token), easing: springEasing(token) };
            try {
              flipAnims.set(id, row.animate(keyframes, options));
            } catch {
              flipAnims.set(
                id,
                row.animate(keyframes, { ...options, easing: springFallback(token) })
              );
            }
          }
        }
      }
      lastRects = next;
    });
  });

  const isSettingsTab = (url: string) => {
    const lower = url.replace(/%20/g, " ").replace(/\\/g, "/").toLowerCase();
    return lower === "g-browse://settings" || lower.endsWith("/g-browse/settings.html");
  };

  const handleStripMouseDown = (e: MouseEvent) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("[data-tab], button")) return;
    props.onDragStart();
  };

  const handleStripDblClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest("[data-tab], button")) return;
    props.onMaximize();
  };

  const tabRows = () =>
    tablistEl ? Array.from(tablistEl.querySelectorAll<HTMLElement>('[data-tab="true"]')) : [];

  const rowIdOf = (el: HTMLElement) => {
    const id = Number(el.dataset.tabId);
    return Number.isNaN(id) ? null : id;
  };

  // Roving-tabindex keyboard support for the tab list: arrows move focus and
  // select, Home/End focus the first/last tab, Enter/Space select the focused
  // tab and Delete closes it. When focus sits on a button inside a row (mute,
  // close) Enter/Space/Delete keep their native button behavior instead.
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
      case "ArrowRight": {
        e.preventDefault();
        const next = currentIndex < 0 ? 0 : Math.min(currentIndex + 1, rows.length - 1);
        focusAndSelect(rows[next]);
        break;
      }
      case "ArrowLeft": {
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
      class="relative flex h-[38px] items-center gap-1.5 bg-bg-strip pl-2"
      onMouseDown={handleStripMouseDown}
      onDblClick={handleStripDblClick}
    >
      {/* Bottom divider drawn behind tabs; the active tab overlaps it so it
          blends seamlessly into the toolbar below. */}
      <div class="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-px bg-border-soft" aria-hidden="true" />
      <div
        class="inline-flex shrink-0 items-center pr-1.5 pl-0.5 [&_svg]:block [&_svg]:h-[22px] [&_svg]:w-[22px]"
        title={props.incognito ? "G-browse Incognito" : "G-browse"}
      >
        <Show when={props.incognito} fallback={<Logo />}>
          <span class="inline-flex h-6 w-6 items-center justify-center rounded-[7px] bg-gradient-to-br from-violet-600 to-purple-500 text-white">
            <VenetianMask size={15} stroke-width={2} />
          </span>
        </Show>
      </div>

      <div
        ref={tablistEl}
        role="tablist"
        aria-label="Browser tabs"
        aria-orientation="horizontal"
        class="no-scrollbar flex h-full flex-1 items-end gap-1 overflow-x-auto overflow-y-hidden pt-1.5"
        onKeyDown={handleTablistKeyDown}
      >
        <For each={props.tabs}>
          {(tab) => {
            const isActive = () => tab.id === props.activeId;
            return (
              <div
                data-tab="true"
                data-tab-id={tab.id}
                role="tab"
                aria-selected={isActive() ? "true" : "false"}
                tabIndex={isActive() ? 0 : -1}
                draggable={true}
                class="relative flex h-[30px] min-w-[110px] max-w-[210px] shrink-0 cursor-pointer items-center gap-1.5 rounded-t-lg border border-b-0 pr-2 pl-2.5 text-xs transition-colors"
                classList={{
                  "z-20 border-border bg-bg-nav text-text-strong": isActive(),
                  "border-transparent bg-bg-tab text-text-muted hover:bg-bg-tab-hover hover:text-text-strong":
                    !isActive(),
                  "border-l-2 border-l-accent": dragOverId() === tab.id && draggedId() !== tab.id,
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
                <Show
                  when={!tab.is_loading()}
                  fallback={<span class="anim-tab-dot h-[7px] w-[7px] shrink-0 rounded-full bg-sky-400" />}
                >
                  <Show
                    when={!isSettingsTab(tab.url())}
                    fallback={<Settings size={13} stroke-width={2} class="shrink-0 text-text-muted" />}
                  >
                    <Show
                      when={tab.favicon() && !brokenFavicons()[tab.favicon()!]}
                      fallback={<Globe size={13} stroke-width={1.9} class="shrink-0 text-text-dim" />}
                    >
                      <img
                        class="h-3.5 w-3.5 shrink-0 rounded-[3px] object-contain"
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
                <span
                  class="flex-1 truncate"
                  classList={{ "opacity-65": tab.lazy() }}
                  title={tab.url()}
                >
                  {tab.title() || "New Tab"}
                </span>
                <Show when={tab.is_playing_audio() || tab.is_muted()}>
                  <button
                    type="button"
                    class="inline-flex h-[18px] w-[18px] shrink-0 cursor-pointer items-center justify-center rounded bg-transparent transition-colors hover:bg-bg-hover"
                    classList={{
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
                  class="inline-flex h-[18px] w-[18px] shrink-0 cursor-pointer items-center justify-center rounded bg-transparent text-text-dim transition-colors hover:bg-bg-hover hover:text-text-strong"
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

        <button
          type="button"
          tabIndex={0}
          class="motion-press mb-0.5 inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          title="New Tab (Ctrl+T)"
          aria-label="New tab"
          onClick={props.onNewTab}
        >
          <Plus size={16} stroke-width={2} />
        </button>
      </div>

      <div class="ml-1.5 flex h-full shrink-0 items-stretch">
        <button
          type="button"
          class="inline-flex h-full w-11 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          title="Minimize"
          aria-label="Minimize"
          onClick={props.onMinimize}
        >
          <Minus size={13} stroke-width={1.75} />
        </button>
        <button
          type="button"
          class="inline-flex h-full w-11 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          title="Maximize / Restore"
          aria-label="Maximize / Restore"
          onClick={props.onMaximize}
        >
          <Square size={10} stroke-width={1.75} />
        </button>
        <button
          type="button"
          class="inline-flex h-full w-11 cursor-pointer items-center justify-center bg-transparent text-text-icon transition-colors hover:bg-[#e81123] hover:text-white"
          title="Close"
          aria-label="Close"
          onClick={props.onCloseWindow}
        >
          <X size={13} stroke-width={1.75} />
        </button>
      </div>
    </div>
  );
}
