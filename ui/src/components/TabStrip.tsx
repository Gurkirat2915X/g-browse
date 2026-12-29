import { For, Show, createSignal } from "solid-js";
import { Minus, Plus, Square, VenetianMask, Volume2, VolumeX, X } from "lucide-solid";
import type { TabItem } from "../ipc";
import { Logo } from "./Logo";

interface TabStripProps {
  tabs: TabItem[];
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

  const handleStripMouseDown = (e: MouseEvent) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest(".tab, button")) return;
    props.onDragStart();
  };

  const handleStripDblClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest(".tab, button")) return;
    props.onMaximize();
  };

  return (
    <div
      class="tab-strip"
      onMouseDown={handleStripMouseDown}
      onDblClick={handleStripDblClick}
    >
      <div class="brand" title={props.incognito ? "G-browse Incognito" : "G-browse"}>
        <Show when={props.incognito} fallback={<Logo />}>
          <span class="brand-incognito">
            <VenetianMask size={15} stroke-width={2} />
          </span>
        </Show>
      </div>

      <div class="tabs">
        <For each={props.tabs}>
          {(tab) => (
            <div
              draggable={true}
              classList={{
                tab: true,
                active: tab.id === props.activeId,
                lazy: tab.lazy,
                "drag-over": dragOverId() === tab.id && draggedId() !== tab.id,
              }}
              onClick={() => props.onSelect(tab.id)}
              onAuxClick={(e) => {
                // Middle-click closes the tab.
                if (e.button === 1) {
                  e.preventDefault();
                  props.onClose(tab.id);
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
                when={!tab.is_loading}
                fallback={<span class="tab-dot" />}
              >
                <Show when={tab.favicon}>
                  <img
                    class="tab-favicon"
                    src={tab.favicon!}
                    alt=""
                    onError={(e) => {
                      e.currentTarget.style.display = "none";
                    }}
                  />
                </Show>
              </Show>
              <span class="tab-title" title={tab.url}>
                {tab.title || "New Tab"}
              </span>
              <Show when={tab.is_playing_audio || tab.is_muted}>
                <button
                  type="button"
                  classList={{ "tab-audio-btn": true, muted: tab.is_muted }}
                  title={tab.is_muted ? "Unmute tab" : "Mute tab"}
                  onClick={(e) => {
                    e.stopPropagation();
                    props.onToggleMute(tab.id);
                  }}
                >
                  {tab.is_muted ? (
                    <VolumeX size={13} stroke-width={2} />
                  ) : (
                    <Volume2 size={13} stroke-width={2} />
                  )}
                </button>
              </Show>
              <button
                type="button"
                class="tab-close"
                title="Close tab"
                onClick={(e) => {
                  e.stopPropagation();
                  props.onClose(tab.id);
                }}
              >
                <X size={13} stroke-width={2} />
              </button>
            </div>
          )}
        </For>

        <button
          type="button"
          class="new-tab-btn"
          title="New Tab (Ctrl+T)"
          onClick={props.onNewTab}
        >
          <Plus size={16} stroke-width={2} />
        </button>
      </div>

      <div class="win-controls">
        <button
          type="button"
          class="win-btn"
          title="Minimize"
          onClick={props.onMinimize}
        >
          <Minus size={13} stroke-width={1.75} />
        </button>
        <button
          type="button"
          class="win-btn"
          title="Maximize / Restore"
          onClick={props.onMaximize}
        >
          <Square size={10} stroke-width={1.75} />
        </button>
        <button
          type="button"
          class="win-btn win-close"
          title="Close"
          onClick={props.onCloseWindow}
        >
          <X size={13} stroke-width={1.75} />
        </button>
      </div>
    </div>
  );
}
