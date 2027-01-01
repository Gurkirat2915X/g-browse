import { For, Show, createMemo } from "solid-js";
import type { GShieldLogEntry } from "../ipc";
import { GShieldIcon } from "./GShieldIcon";

interface GShieldMenuProps {
  enabled: boolean;
  count: number;
  host: string;
  rulesCount: number;
  log: GShieldLogEntry[];
  onToggleSite: () => void;
  onReload: () => void;
  onPickElement: () => void;
  onOpenSettings: () => void;
  onClose: () => void;
}

const TYPE_LABELS: Record<string, string> = {
  script: "Scripts",
  image: "Images",
  stylesheet: "Styles",
  xmlhttprequest: "XHR",
  document: "Documents",
  subdocument: "Frames",
  media: "Media",
  font: "Fonts",
  websocket: "WebSockets",
  ping: "Pings",
  other: "Other",
};

function timeAgo(ts: number): string {
  const now = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, now - ts);
  if (diff < 60) return `${diff}s`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m`;
  return `${Math.floor(diff / 3600)}h`;
}

export function GShieldMenu(props: GShieldMenuProps) {
  const pageEntries = createMemo(() => {
    const host = (props.host || "").toLowerCase();
    const entries = props.log || [];
    const filtered = host && host !== "this site" && host !== "G-browse home"
      ? entries.filter((e) => e.page_host === host)
      : entries;
    return filtered.slice(0, 60);
  });

  const breakdown = createMemo(() => {
    const counts = new Map<string, number>();
    for (const entry of pageEntries()) {
      counts.set(entry.resource_type, (counts.get(entry.resource_type) || 0) + 1);
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1])
      .slice(0, 4);
  });

  return (
    <div class="flex h-full w-full bg-bg-panel">
      <div class="flex h-full w-full flex-col overflow-hidden rounded-[10px] border border-border bg-bg-panel">
        <div class="flex items-center justify-between gap-2.5 border-b border-border-soft px-3.5 py-3">
          <div class="flex min-w-0 items-center gap-2.5">
            <GShieldIcon
              class={`h-7 w-7 shrink-0 ${props.enabled ? "text-shield-on" : "text-text-dim"}`}
            />
            <div class="flex min-w-0 flex-col">
              <span class="text-[13px] font-bold leading-tight text-text-strong">
                {props.enabled ? "G-Shield is UP" : "G-Shield is DOWN"}
              </span>
              <span class="truncate text-[11px] text-text-muted">{props.host || "this site"}</span>
            </div>
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={props.enabled ? "true" : "false"}
            aria-label="G-Shield for this site"
            class="relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none transition-colors after:absolute after:top-[3px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow after:transition-[left] after:content-['']"
            classList={{
              "bg-shield-on after:left-[23px]": props.enabled,
              "bg-border-input after:left-[3px]": !props.enabled,
            }}
            title="Toggle G-Shield for this site"
            onClick={props.onToggleSite}
          />
        </div>

        <div class="flex items-baseline justify-between border-b border-border-soft px-3.5 py-2.5">
          <span class="text-xs text-text-muted">Trackers &amp; ads blocked</span>
          <span class="text-[22px] font-bold tabular-nums text-text-strong">{props.count}</span>
        </div>

        <div class="flex flex-col gap-1 border-b border-border-soft px-3.5 py-2.5">
          <Show
            when={breakdown().length > 0}
            fallback={
              <span class="text-[11px] text-text-dim">
                No blocked requests recorded on this page yet.
              </span>
            }
          >
            <div class="flex flex-wrap gap-1.5">
              <For each={breakdown()}>
                {([type, n]) => (
                  <span class="rounded-full bg-bg-hover px-2 py-0.5 text-[10px] font-semibold text-text-muted">
                    {TYPE_LABELS[type] || type} · {n}
                  </span>
                )}
              </For>
            </div>
          </Show>
          <div class="flex items-center justify-between text-[11px] text-text-dim">
            <span>Active rules</span>
            <span class="tabular-nums">
              {props.rulesCount > 0 ? props.rulesCount.toLocaleString() : "—"}
            </span>
          </div>
        </div>

        <div class="min-h-0 flex-1 overflow-y-auto px-2 py-1.5">
          <Show
            when={pageEntries().length > 0}
            fallback={
              <div class="px-2 py-3 text-center text-[11px] text-text-dim">
                Blocked requests will appear here.
              </div>
            }
          >
            <For each={pageEntries()}>
              {(entry) => (
                <div
                  class="flex items-center gap-2 rounded-md px-2 py-1 text-[11px] hover:bg-bg-hover"
                  title={
                    (entry.rule ? `Rule: ${entry.rule}\n` : "") +
                    (entry.source ? `List: ${entry.source}\n` : "") +
                    entry.url
                  }
                >
                  <span
                    class={`shrink-0 rounded px-1 py-px text-[9px] font-bold uppercase ${
                      entry.action === "redirected"
                        ? "bg-dl-bg text-dl-fg"
                        : "bg-shield-on-bg text-shield-on"
                    }`}
                  >
                    {entry.action === "redirected" ? "RDR" : "BLK"}
                  </span>
                  <span class="shrink-0 text-text-dim">{TYPE_LABELS[entry.resource_type] || entry.resource_type}</span>
                  <span class="min-w-0 flex-1 truncate text-text">
                    {entry.url.replace(/^https?:\/\//, "")}
                  </span>
                  <span class="shrink-0 tabular-nums text-text-dim">{timeAgo(entry.ts)}</span>
                </div>
              )}
            </For>
          </Show>
        </div>

        <div class="flex gap-1.5 border-t border-border-soft px-2.5 py-2">
          <button
            type="button"
            class="h-7 flex-1 cursor-pointer rounded-[7px] border border-border-input bg-bg-input text-[11px] font-semibold text-text transition-colors hover:bg-bg-hover"
            title="Pick an element on the page to hide"
            onClick={props.onPickElement}
          >
            Block element
          </button>
          <button
            type="button"
            class="h-7 flex-1 cursor-pointer rounded-[7px] border border-border-input bg-bg-input text-[11px] font-semibold text-text transition-colors hover:bg-bg-hover"
            title="Open G-Shield settings"
            onClick={props.onOpenSettings}
          >
            Settings
          </button>
          <button
            type="button"
            class="h-7 flex-1 cursor-pointer rounded-[7px] border border-border-input bg-bg-input text-[11px] font-semibold text-text transition-colors hover:bg-bg-hover"
            onClick={props.onReload}
          >
            Reload
          </button>
        </div>
      </div>
    </div>
  );
}
