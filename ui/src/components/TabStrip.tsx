import { For, Show } from "solid-js";
import type { TabItem } from "../ipc";
import { Logo } from "./Logo";

interface TabStripProps {
  tabs: TabItem[];
  activeId: number;
  onSelect: (id: number) => void;
  onClose: (id: number) => void;
  onNewTab: () => void;
  onMinimize: () => void;
  onMaximize: () => void;
  onCloseWindow: () => void;
  onDragStart: () => void;
}

export function TabStrip(props: TabStripProps) {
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
      <div class="brand" title="G-browse">
        <Logo />
      </div>

      <div class="tabs">
        <For each={props.tabs}>
          {(tab) => (
            <div
              classList={{
                tab: true,
                active: tab.id === props.activeId,
                lazy: tab.lazy,
              }}
              onClick={() => props.onSelect(tab.id)}
            >
              <Show when={tab.is_loading}>
                <span class="tab-dot" />
              </Show>
              <span class="tab-title" title={tab.url}>
                {tab.title || "New Tab"}
              </span>
              <Show when={tab.is_playing_audio}>
                <span class="tab-audio" title="Playing audio">
                  🔊
                </span>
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
                &#10005;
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
          +
        </button>
      </div>

      <div class="win-controls">
        <button
          type="button"
          class="win-btn"
          title="Minimize"
          onClick={props.onMinimize}
        >
          <svg viewBox="0 0 12 12" aria-hidden="true">
            <line x1="2" y1="6" x2="10" y2="6" stroke="currentColor" stroke-width="1.2" />
          </svg>
        </button>
        <button
          type="button"
          class="win-btn"
          title="Maximize / Restore"
          onClick={props.onMaximize}
        >
          <svg viewBox="0 0 12 12" aria-hidden="true">
            <rect
              x="2.2"
              y="2.2"
              width="7.6"
              height="7.6"
              fill="none"
              stroke="currentColor"
              stroke-width="1.2"
            />
          </svg>
        </button>
        <button
          type="button"
          class="win-btn win-close"
          title="Close"
          onClick={props.onCloseWindow}
        >
          <svg viewBox="0 0 12 12" aria-hidden="true">
            <line x1="2.5" y1="2.5" x2="9.5" y2="9.5" stroke="currentColor" stroke-width="1.2" />
            <line x1="9.5" y1="2.5" x2="2.5" y2="9.5" stroke="currentColor" stroke-width="1.2" />
          </svg>
        </button>
      </div>
    </div>
  );
}
