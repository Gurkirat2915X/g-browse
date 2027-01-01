import { For, Show } from "solid-js";
import { Globe, Lock, RotateCcw, Trash2, X } from "lucide-solid";
import type { SiteMenuData } from "../ipc";
import { PermissionKindIcon } from "./PermissionPrompt";

interface SiteMenuProps {
  data: SiteMenuData;
  onToggle: (origin: string, kind: string, decision: "allow" | "block") => void;
  onForget: (origin: string, kind: string) => void;
  onReset: (origin: string) => void;
  onManage: () => void;
  onClose: () => void;
  onToggleFingerprint: (origin: string, protectedOn: boolean) => void;
}

export function SiteMenu(props: SiteMenuProps) {
  const incognito = () =>
    props.data.incognito || document.documentElement.dataset.incognito === "true";

  return (
    <div
      class="popup-surface flex h-full w-full flex-col overflow-hidden rounded-[12px] border border-border bg-bg-panel shadow-2xl"
      role="dialog"
      aria-label={`Site controls for ${props.data.host}`}
      data-site-menu-origin={props.data.origin}
    >
      <div class="flex items-start gap-2.5 border-b border-border-soft px-3.5 py-3">
        <div
          class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
          classList={{
            "bg-shield-on-bg text-shield-on": props.data.secure,
            "bg-bg-hover text-text-muted": !props.data.secure,
          }}
        >
          {props.data.secure ? (
            <Lock size={15} stroke-width={2.2} />
          ) : (
            <Globe size={15} stroke-width={2} />
          )}
        </div>
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-1.5">
            <span class="truncate text-[13px] font-bold text-text-strong">
              {props.data.host}
            </span>
            <Show when={incognito()}>
              <span class="shrink-0 rounded-full bg-accent/15 px-1.5 py-0.5 text-[9px] font-bold tracking-wide text-accent uppercase">
                This window only
              </span>
            </Show>
          </div>
          <div class="truncate text-[11px] text-text-muted" title={props.data.origin}>
            {props.data.origin}
          </div>
          <div
            class="mt-0.5 flex items-center gap-1.5 text-[10.5px] font-medium"
            classList={{
              "text-shield-on": props.data.secure,
              "text-amber-400": !props.data.secure,
            }}
          >
            <span
              class="h-1.5 w-1.5 shrink-0 rounded-full bg-current"
              aria-hidden="true"
            />
            {props.data.secure ? "Secure connection" : "Not secure"}
          </div>
        </div>
        <button
          type="button"
          class="motion-press inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim hover:bg-bg-hover hover:text-text-strong"
          title="Close (Esc)"
          aria-label="Close site controls"
          onClick={props.onClose}
        >
          <X size={15} stroke-width={2} />
        </button>
      </div>

      <div
        class="flex items-center gap-2.5 border-b border-border-soft px-3.5 py-2.5"
        data-site-fingerprint-row="true"
      >
        <div class="min-w-0 flex-1">
          <div class="text-[12px] font-semibold text-text-strong">Fingerprint protection</div>
          <div class="truncate text-[10.5px] text-text-muted">
            {!props.data.fingerprint_enabled
              ? "Off globally in Settings"
              : props.data.fingerprint_protected
                ? `Protected (${props.data.fingerprint_mode === "strict" ? "Strict" : "Standard"})`
                : "Allowed for this site"}
          </div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={props.data.fingerprint_protected ? "true" : "false"}
          aria-label="Fingerprint protection for this site"
          title={
            props.data.fingerprint_enabled
              ? "Toggle fingerprint protection for this site"
              : "Enable fingerprint protection in Settings > Privacy first"
          }
          disabled={!props.data.fingerprint_enabled}
          class="site-switch motion-press relative h-5 w-9 shrink-0 cursor-pointer rounded-full border-none p-0 disabled:cursor-default disabled:opacity-45"
          onClick={() =>
            props.onToggleFingerprint(
              props.data.origin,
              !(props.data.fingerprint_protected ?? true)
            )
          }
        >
          <span class="motion-switch-knob absolute top-[2px] left-[2px] h-4 w-4 rounded-full bg-white shadow-sm" />
        </button>
      </div>

      <div class="flex items-center justify-between px-3.5 pt-2.5 pb-1">
        <span class="text-[10px] font-bold tracking-wider text-text-dim uppercase">
          Permissions for this site
        </span>
        <span class="text-[10px] text-text-dim">
          {props.data.permissions.length} remembered
        </span>
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto px-2 pb-2" data-site-menu-permissions>
        <Show
          when={props.data.permissions.length > 0}
          fallback={
            <div class="flex flex-col items-center gap-1 px-4 py-7 text-center">
              <Lock size={18} stroke-width={1.7} class="text-text-dim" />
              <span class="text-[12.5px] font-semibold text-text-muted">
                No permissions remembered for this site
              </span>
              <span class="text-[11px] text-text-dim">
                Sites will ask when needed.
              </span>
            </div>
          }
        >
          <For each={props.data.permissions}>
            {(perm, index) => {
              const allowed = () => perm.decision === "allow";
              return (
                <div
                  class="stagger-row flex items-center gap-2.5 rounded-lg px-2 py-2 hover:bg-bg-hover"
                  style={{ "--row-index": String(Math.min(index(), 5)) }}
                  data-site-permission={perm.kind}
                  data-decision={perm.decision}
                >
                  <div class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-accent/10 text-accent">
                    <PermissionKindIcon kind={perm.kind} class="h-4 w-4" />
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-[12.5px] font-semibold text-text-strong">
                      {perm.label}
                    </div>
                    <div class="text-[10.5px] text-text-muted">
                      {allowed() ? "Allowed" : "Blocked"}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={allowed() ? "true" : "false"}
                    aria-label={`${perm.label}: ${allowed() ? "Allowed" : "Blocked"}. Toggle permission`}
                    title={allowed() ? "Allowed — click to block" : "Blocked — click to allow"}
                    class="site-switch motion-press relative h-5 w-9 shrink-0 cursor-pointer rounded-full border-none p-0"
                    onClick={() =>
                      props.onToggle(
                        props.data.origin,
                        perm.kind,
                        allowed() ? "block" : "allow"
                      )
                    }
                  >
                    <span class="motion-switch-knob absolute top-[2px] left-[2px] h-4 w-4 rounded-full bg-white shadow-sm" />
                  </button>
                  <button
                    type="button"
                    class="motion-press inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim hover:bg-bg-hover hover:text-text-strong"
                    title="Ask again (forget this permission)"
                    aria-label={`Forget ${perm.label} permission for ${props.data.host}`}
                    onClick={() => props.onForget(props.data.origin, perm.kind)}
                  >
                    <RotateCcw size={13} stroke-width={2} />
                  </button>
                </div>
              );
            }}
          </For>
        </Show>
      </div>

      <Show when={incognito()}>
        <div class="border-t border-border-soft px-3.5 py-1.5 text-[10.5px] text-accent">
          Incognito — changes apply only to this window and are cleared when it closes.
        </div>
      </Show>

      <div class="flex items-center gap-2 border-t border-border-soft px-2.5 py-2">
        <button
          type="button"
          class="motion-press inline-flex h-8 flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-2 text-[11px] font-semibold text-text hover:enabled:border-red-500/35 hover:enabled:bg-red-500/15 hover:enabled:text-red-500 disabled:cursor-default disabled:opacity-45"
          disabled={props.data.permissions.length === 0}
          title="Remove all remembered permissions for this site"
          onClick={() => props.onReset(props.data.origin)}
        >
          <Trash2 size={12} stroke-width={2} />
          Reset permissions for this site
        </button>
        <button
          type="button"
          class="motion-press inline-flex h-8 shrink-0 cursor-pointer items-center justify-center rounded-lg border border-border-input bg-bg-input px-2.5 text-[11px] font-semibold text-text hover:bg-bg-hover"
          title="Open Settings → Permissions"
          onClick={props.onManage}
        >
          Manage in Settings
        </button>
      </div>
    </div>
  );
}
