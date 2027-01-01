import {
  Activity,
  Bell,
  Camera,
  Clipboard,
  Download,
  FileText,
  HelpCircle,
  MapPin,
  Mic,
  Monitor,
  Music,
  PlayCircle,
  Type,
  X,
} from "lucide-solid";
import type { PermissionPromptData } from "../ipc";

export function PermissionKindIcon(props: { kind: string; class?: string }) {
  const cls = props.class ?? "h-5 w-5";
  const sw = 2;
  switch (props.kind) {
    case "microphone":
      return <Mic class={cls} stroke-width={sw} />;
    case "camera":
      return <Camera class={cls} stroke-width={sw} />;
    case "location":
      return <MapPin class={cls} stroke-width={sw} />;
    case "notifications":
      return <Bell class={cls} stroke-width={sw} />;
    case "sensors":
      return <Activity class={cls} stroke-width={sw} />;
    case "clipboard-read":
      return <Clipboard class={cls} stroke-width={sw} />;
    case "multiple-downloads":
      return <Download class={cls} stroke-width={sw} />;
    case "file-read-write":
      return <FileText class={cls} stroke-width={sw} />;
    case "autoplay":
      return <PlayCircle class={cls} stroke-width={sw} />;
    case "local-fonts":
      return <Type class={cls} stroke-width={sw} />;
    case "midi":
      return <Music class={cls} stroke-width={sw} />;
    case "window-management":
      return <Monitor class={cls} stroke-width={sw} />;
    default:
      return <HelpCircle class={cls} stroke-width={sw} />;
  }
}

export type PermissionChoice = "allow" | "block" | "dismiss";

interface PermissionPromptProps {
  prompt: PermissionPromptData;
  onDecision: (decision: PermissionChoice) => void;
}

export function PermissionPrompt(props: PermissionPromptProps) {
  return (
    <div
      class="popup-surface popup-primary flex h-full w-full flex-col overflow-hidden rounded-xl border border-border bg-bg-panel shadow-2xl"
      role="dialog"
      aria-label={`Permission request from ${props.prompt.host}`}
      data-permission-kind={props.prompt.kind}
      data-permission-origin={props.prompt.origin}
    >
      <div class="flex items-start gap-3 px-4 pt-4 pb-3">
        <div class="flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-accent/15 text-accent">
          <PermissionKindIcon kind={props.prompt.kind} />
        </div>
        <div class="min-w-0 flex-1">
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 flex-1">
              <div class="truncate text-[11px] font-semibold tracking-wide text-text-dim">
                {props.prompt.host}
              </div>
              <div class="mt-0.5 text-[14px] font-bold leading-snug text-text-strong">
                {props.prompt.host} wants to {props.prompt.action}
              </div>
            </div>
            <button
              type="button"
              class="motion-press inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim transition-colors hover:bg-bg-hover hover:text-text-strong"
              title="Dismiss (Esc)"
              aria-label="Dismiss permission prompt"
              onClick={() => props.onDecision("dismiss")}
            >
              <X size={15} stroke-width={2} />
            </button>
          </div>
          <p class="mt-1.5 text-[11.5px] leading-relaxed text-text-muted">{props.prompt.note}</p>
        </div>
      </div>

      <div class="mt-auto flex items-center justify-between gap-2 border-t border-border-soft px-4 py-2.5">
        <span class="min-w-0 flex-1 truncate text-[10.5px] text-text-dim">
          {props.prompt.incognito
            ? "Allowed for this window only"
            : "Saved in Settings → Permissions"}
        </span>
        <div class="flex shrink-0 items-center gap-2">
          <button
            type="button"
            class="motion-press inline-flex h-8 cursor-pointer items-center rounded-lg border border-border-input bg-bg-input px-3.5 text-xs font-semibold text-text transition-colors hover:bg-bg-hover"
            onClick={() => props.onDecision("block")}
          >
            Block
          </button>
          <button
            type="button"
            class="motion-press inline-flex h-8 cursor-pointer items-center rounded-lg border border-transparent bg-accent px-3.5 text-xs font-semibold text-white transition-opacity hover:opacity-90"
            onClick={() => props.onDecision("allow")}
          >
            Allow
          </button>
        </div>
      </div>
    </div>
  );
}
