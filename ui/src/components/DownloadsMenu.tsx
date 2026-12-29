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
    <div class="dl-panel">
      <div class="dl-head">
        <span class="dl-title">Downloads</span>
        <button type="button" class="icon-btn" title="Close (Esc)" onClick={props.onClose}>
          <X size={15} stroke-width={2} />
        </button>
      </div>

      <div class="dl-body">
        <Show when={isEmpty()}>
          <div class="dl-empty">No downloads yet</div>
        </Show>

        <Show when={props.data.active.length > 0}>
          <div class="dl-section-label">Active ({props.data.active.length})</div>
          <For each={props.data.active}>
            {(item) => (
              <div class="dl-item active-item">
                <div class="dl-item-top">
                  <span class="dl-name" title={item.filename}>
                    {item.filename}
                  </span>
                  <span class="dl-pct">
                    {item.total_bytes > 0 ? `${progressPercent(item)}%` : "..."}
                  </span>
                  <button
                    type="button"
                    class="dl-cancel-btn"
                    title="Cancel download"
                    onClick={() => props.onCancel(item.id)}
                  >
                    <X size={13} stroke-width={2.2} />
                  </button>
                </div>
                <div class="dl-bar">
                  <div
                    classList={{ "dl-bar-fill": true, indeterminate: item.total_bytes <= 0 }}
                    style={
                      item.total_bytes > 0
                        ? { width: `${progressPercent(item)}%` }
                        : undefined
                    }
                  />
                </div>
                <div class="dl-meta">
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
          <div class="dl-section-label">Recent (Last 3)</div>
          <For each={props.data.recent}>
            {(item) => (
              <button
                type="button"
                class="dl-item"
                disabled={item.state !== "completed"}
                title={
                  item.state === "completed" ? "Open in File Explorer" : "Download cancelled/failed"
                }
                onClick={() => {
                  if (item.state === "completed") props.onReveal(item.id);
                }}
              >
                <div class="dl-item-top">
                  <span class="dl-name">{item.filename}</span>
                  <span classList={{ "dl-status": true, fail: item.state !== "completed" }}>
                    {item.state === "completed" ? (
                      <FolderOpen size={13} stroke-width={2} />
                    ) : (
                      <AlertCircle size={13} stroke-width={2} />
                    )}
                  </span>
                </div>
                <div class="dl-meta">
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
