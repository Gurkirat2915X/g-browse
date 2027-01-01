import { For, Show } from "solid-js";
import { AlertCircle, FolderOpen, X } from "lucide-solid";
import type { DownloadItem, DownloadsPayload } from "../ipc";

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  let val = bytes;
  while (val >= 1024 && i < units.length - 1) {
    val /= 1024;
    i++;
  }
  return `${val >= 100 || i === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[i]}`;
}

function progressPercent(item: DownloadItem): number {
  if (item.state === "completed") return 100;
  if (!item.total_bytes || item.total_bytes <= 0) return 0;
  return Math.min(100, Math.round((item.received_bytes / item.total_bytes) * 100));
}

interface DownloadsMenuProps {
  data: DownloadsPayload;
  onReveal: (id: number) => void;
  onCancel: (id: number) => void;
  onClose: () => void;
}

export function DownloadsMenu(props: DownloadsMenuProps) {
  const isEmpty = () => props.data.active.length === 0 && props.data.recent.length === 0;

  return (
    <div class="popup-surface flex h-full w-full flex-col overflow-hidden rounded-[10px] border border-border bg-bg-panel">
      <div class="flex shrink-0 items-center justify-between border-b border-border-soft py-2 pr-2.5 pl-3.5">
        <span class="text-[13px] font-bold text-text-strong">Downloads</span>
        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong"
          title="Close (Esc)"
          onClick={props.onClose}
        >
          <X size={15} stroke-width={2} />
        </button>
      </div>

      <div class="flex flex-1 flex-col gap-1.5 overflow-y-auto p-2">
        <Show when={isEmpty()}>
          <div class="px-3 py-7 text-center text-xs text-text-dim">No downloads yet</div>
        </Show>

        <Show when={props.data.active.length > 0}>
          <div class="px-1 pt-1 text-[10px] font-bold tracking-wider uppercase text-text-dim">
            Active ({props.data.active.length})
          </div>
          <For each={props.data.active}>
            {(item) => (
              <div class="flex w-full flex-col gap-1.5 rounded-lg border border-border-soft bg-bg-input px-2.5 py-2 text-left">
                <div class="flex items-center justify-between gap-2">
                  <span class="flex-1 truncate text-xs font-semibold text-text-strong" title={item.filename}>
                    {item.filename}
                  </span>
                  <span class="shrink-0 text-[11px] font-semibold tabular-nums text-accent">
                    {item.total_bytes > 0 ? `${progressPercent(item)}%` : "..."}
                  </span>
                  <button
                    type="button"
                    class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded-[5px] bg-transparent text-text-dim transition-colors hover:bg-red-500/15 hover:text-red-500"
                    title="Cancel download"
                    onClick={() => props.onCancel(item.id)}
                  >
                    <X size={13} stroke-width={2.2} />
                  </button>
                </div>
                <div class="h-1 w-full overflow-hidden rounded-full bg-border-soft">
                  <div
                    class="h-full rounded-full bg-gradient-to-r from-sky-400 to-indigo-500 transition-[width]"
                    classList={{ "anim-dl-pulse w-[45%]": item.total_bytes <= 0 }}
                    style={
                      item.total_bytes > 0
                        ? { width: `${progressPercent(item)}%` }
                        : undefined
                    }
                  />
                </div>
                <div class="flex items-center justify-between text-[11px] tabular-nums text-text-muted">
                  <span>
                    {formatBytes(item.received_bytes)}
                    {item.total_bytes > 0 ? ` / ${formatBytes(item.total_bytes)}` : ""}
                  </span>
                  <span>
                    {item.speed_bps > 0 ? `${formatBytes(item.speed_bps)}/s` : "Starting..."}
                  </span>
                </div>
              </div>
            )}
          </For>
        </Show>

        <Show when={props.data.recent.length > 0}>
          <div class="px-1 pt-1 text-[10px] font-bold tracking-wider uppercase text-text-dim">
            Recent (Last 3)
          </div>
          <For each={props.data.recent}>
            {(item) => (
              <button
                type="button"
                class="flex w-full cursor-pointer flex-col gap-1.5 rounded-lg border border-border-soft bg-bg-input px-2.5 py-2 text-left transition-colors hover:enabled:border-border-input hover:enabled:bg-bg-hover disabled:cursor-default disabled:opacity-75"
                disabled={item.state !== "completed"}
                title={
                  item.state === "completed" ? "Open in File Explorer" : "Download cancelled/failed"
                }
                onClick={() => {
                  if (item.state === "completed") props.onReveal(item.id);
                }}
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="flex-1 truncate text-xs font-semibold text-text-strong">
                    {item.filename}
                  </span>
                  <span
                    class="shrink-0"
                    classList={{
                      "text-shield-on": item.state === "completed",
                      "text-red-500": item.state !== "completed",
                    }}
                  >
                    {item.state === "completed" ? (
                      <FolderOpen size={13} stroke-width={2} />
                    ) : (
                      <AlertCircle size={13} stroke-width={2} />
                    )}
                  </span>
                </div>
                <div class="flex items-center justify-between text-[11px] tabular-nums text-text-muted">
                  <span>{formatBytes(item.total_bytes || item.received_bytes)}</span>
                  <span>
                    {item.state === "completed"
                      ? "Completed"
                      : item.state === "cancelled"
                        ? "Cancelled"
                        : "Interrupted"}
                  </span>
                </div>
              </button>
            )}
          </For>
        </Show>
      </div>
    </div>
  );
}
