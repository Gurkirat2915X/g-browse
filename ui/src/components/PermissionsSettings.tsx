import { For, Show } from "solid-js";
import { Lock, Trash2 } from "lucide-solid";
import type { PermissionEntry } from "../ipc";
import { PermissionKindIcon } from "./PermissionPrompt";

const btnDangerClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:enabled:border-red-500/35 hover:enabled:bg-red-500/15 hover:enabled:text-red-500 disabled:cursor-default disabled:opacity-45";

interface PermissionsSettingsProps {
  entries: PermissionEntry[];
  onRemove: (origin: string, kind: string) => void;
  onClear: () => void;
}

export function PermissionsSettings(props: PermissionsSettingsProps) {
  const incognito = () => document.documentElement.dataset.incognito === "true";

  return (
    <>
      <div class="flex items-center justify-between gap-3">
        <h1 class="text-[22px] font-bold text-text-strong">Permissions</h1>
        <button
          type="button"
          class={btnDangerClass}
          disabled={props.entries.length === 0}
          onClick={props.onClear}
        >
          <Trash2 size={14} stroke-width={2} />
          Clear all
        </button>
      </div>

      <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
        <div class="flex items-start gap-3 border-b border-border-soft px-4 py-3.5">
          <div class="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-bg-hover text-text-muted">
            <Lock size={15} stroke-width={2} />
          </div>
          <div class="flex min-w-0 flex-1 flex-col gap-0.5">
            <span class="text-[13px] font-semibold text-text-strong">
              Site permissions
            </span>
            <span class="text-[11px] leading-relaxed text-text-muted">
              Sites you've allowed or blocked from using camera, microphone, location,
              notifications, and other features. Remove an entry to make the site ask again.
              {incognito() ? " Incognito permissions apply only to this window and are cleared when you close it." : ""}
            </span>
          </div>
        </div>

        <Show
          when={props.entries.length > 0}
          fallback={
            <div class="flex flex-col items-center gap-1.5 px-4 py-10 text-center">
              <Lock size={20} stroke-width={1.7} class="text-text-dim" />
              <span class="text-[13px] font-medium text-text-muted">
                No site permissions saved yet
              </span>
              <span class="text-[11px] text-text-dim">
                When a site asks for a permission, your choice will appear here.
              </span>
            </div>
          }
        >
          <For each={props.entries}>
            {(entry, index) => (
              <div
                class="stagger-row flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0"
                style={{ "--row-index": String(Math.min(index(), 5)) }}
              >
                <div class="flex min-w-0 flex-1 items-center gap-2.5">
                  <div class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/10 text-accent">
                    <PermissionKindIcon kind={entry.kind} class="h-4 w-4" />
                  </div>
                  <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span class="truncate text-[13px] font-semibold text-text-strong">
                      {entry.label} · {entry.host}
                    </span>
                    <span class="truncate text-[11px] text-text-muted">{entry.origin}</span>
                  </div>
                </div>
                <span
                  class={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-bold uppercase tracking-wide ${
                    entry.decision === "allow"
                      ? "bg-shield-on-bg text-shield-on"
                      : "bg-red-500/15 text-red-500"
                  }`}
                >
                  {entry.decision === "allow" ? "Allowed" : "Blocked"}
                </span>
                <button
                  type="button"
                  class={btnDangerClass}
                  title={`Remove ${entry.label} permission for ${entry.host}`}
                  onClick={() => props.onRemove(entry.origin, entry.kind)}
                >
                  <Trash2 size={14} stroke-width={2} />
                  Remove
                </button>
              </div>
            )}
          </For>
        </Show>
      </div>
    </>
  );
}
