import { GShieldIcon } from "./GShieldIcon";

interface GShieldMenuProps {
  enabled: boolean;
  count: number;
  host: string;
  rulesCount: number;
  onToggleSite: () => void;
  onReload: () => void;
  onEditFilters: () => void;
  onClose: () => void;
}

export function GShieldMenu(props: GShieldMenuProps) {
  const pillClasses = () => ({
    "bg-shield-on-bg text-shield-on": props.enabled,
    "bg-bg-hover text-text-dim": !props.enabled,
  });
  const pillText = () => (props.enabled ? "ON" : "OFF");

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
              <span class="truncate text-[11px] text-text-muted">
                {props.host || "this site"}
              </span>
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

        <div class="flex items-baseline justify-between border-b border-border-soft px-3.5 py-3">
          <span class="text-xs text-text-muted">Trackers &amp; ads blocked</span>
          <span class="text-[22px] font-bold tabular-nums text-text-strong">{props.count}</span>
        </div>

        <div class="flex flex-col gap-[7px] border-b border-border-soft px-3.5 py-2">
          <div class="flex items-center justify-between text-xs text-text">
            <span>Network blocking</span>
            <span class="rounded-full px-[7px] py-0.5 text-[10px] font-semibold" classList={pillClasses()}>
              {pillText()}
            </span>
          </div>
          <div class="flex items-center justify-between text-xs text-text">
            <span>Cosmetic CSS filter</span>
            <span class="rounded-full px-[7px] py-0.5 text-[10px] font-semibold" classList={pillClasses()}>
              {pillText()}
            </span>
          </div>
          <div class="flex items-center justify-between text-xs text-text">
            <span>Scriptlet shield</span>
            <span class="rounded-full px-[7px] py-0.5 text-[10px] font-semibold" classList={pillClasses()}>
              {pillText()}
            </span>
          </div>
          <div class="flex items-center justify-between text-xs text-text">
            <span>Active rules</span>
            <span class="tabular-nums text-text-muted">
              {props.rulesCount > 0 ? props.rulesCount : "—"}
            </span>
          </div>
        </div>

        <div class="flex gap-1.5 px-2.5 py-[9px]">
          <button
            type="button"
            class="h-7 flex-1 cursor-pointer rounded-[7px] border border-border-input bg-bg-input text-[11px] font-semibold text-text transition-colors hover:bg-bg-hover"
            onClick={props.onReload}
          >
            Reload page
          </button>
        </div>
      </div>
    </div>
  );
}
