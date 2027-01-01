import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import {
  Check,
  FolderOpen,
  Plus,
  RefreshCw,
  Save,
  Search,
  Trash2,
  X,
} from "lucide-solid";
import {
  postIpc,
  type GShieldFeatureToggles,
  type GShieldLogEntry,
  type GShieldState,
} from "../ipc";

const btnClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:enabled:bg-bg-hover disabled:cursor-default disabled:opacity-45";
const btnDangerClass = `${btnClass} hover:enabled:border-red-500/35 hover:enabled:bg-red-500/15 hover:enabled:text-red-500`;
const inputClass =
  "h-8 flex-1 rounded-lg border border-border-input bg-bg-input px-2.5 text-[12px] text-text outline-none placeholder:text-text-dim focus:border-accent";

const FEATURE_ROWS: { key: keyof GShieldFeatureToggles; title: string; desc: string }[] = [
  { key: "network", title: "Network blocking", desc: "Block ad, tracker and malware requests before they load" },
  { key: "cosmetic", title: "Cosmetic filtering", desc: "Hide ads, banners and sponsored elements with CSS" },
  { key: "scriptlets", title: "Scriptlets", desc: "Neutralize anti-adblock and ad-injection scripts" },
  { key: "redirect", title: "Redirect stubs", desc: "Serve harmless stand-ins instead of blocking (noop.js, 1x1.gif)" },
  { key: "removeparam", title: "Strip tracking parameters", desc: "Remove utm_* and other trackers from navigation URLs" },
];

const TYPE_LABELS: Record<string, string> = {
  script: "Script",
  image: "Image",
  stylesheet: "Style",
  xmlhttprequest: "XHR",
  document: "Document",
  subdocument: "Frame",
  media: "Media",
  font: "Font",
  websocket: "WebSocket",
  ping: "Ping",
  other: "Other",
};

function Toggle(props: { checked: boolean; title: string; onChange: () => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={props.checked ? "true" : "false"}
      aria-label={props.title}
      title={props.title}
      disabled={props.disabled}
      class="relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none transition-colors after:absolute after:top-[3px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow after:transition-[left] after:content-[''] disabled:cursor-default disabled:opacity-50"
      classList={{
        "bg-shield-on after:left-[23px]": props.checked,
        "bg-border-input after:left-[3px]": !props.checked,
      }}
      onClick={props.onChange}
    />
  );
}

function Card(props: { title: string; subtitle?: string; action?: any; children: any }) {
  return (
    <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
      <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3">
        <div class="flex min-w-0 flex-1 flex-col gap-0.5">
          <span class="text-[13px] font-semibold text-text-strong">{props.title}</span>
          <Show when={props.subtitle}>
            <span class="truncate text-[11px] text-text-muted">{props.subtitle}</span>
          </Show>
        </div>
        {props.action}
      </div>
      {props.children}
    </div>
  );
}

function formatWhen(ts?: number | null): string {
  if (!ts) return "Never";
  const d = new Date(ts * 1000);
  return d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function formatTime(ts: number): string {
  const d = new Date(ts * 1000);
  return d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

export function GShieldSettings(props: { state: Accessor<GShieldState | null> }) {
  const state = () => props.state();

  const [rulesDraft, setRulesDraft] = createSignal("");
  const [rulesDirty, setRulesDirty] = createSignal(false);
  const [rulesSaved, setRulesSaved] = createSignal(false);
  const [newUrl, setNewUrl] = createSignal("");
  const [newTitle, setNewTitle] = createSignal("");
  const [listError, setListError] = createSignal("");
  const [newHost, setNewHost] = createSignal("");
  const [allowError, setAllowError] = createSignal("");
  const [logQuery, setLogQuery] = createSignal("");

  // Sync the editor with Rust state until the user starts editing.
  createEffect(() => {
    const incoming = state()?.custom_rules ?? "";
    if (!rulesDirty()) setRulesDraft(incoming);
  });

  const filteredLog = createMemo(() => {
    const q = logQuery().trim().toLowerCase();
    const entries = state()?.log ?? [];
    if (!q) return entries.slice(0, 150);
    return entries
      .filter(
        (e: GShieldLogEntry) =>
          e.url.toLowerCase().includes(q) ||
          e.page_host.toLowerCase().includes(q) ||
          (e.rule || "").toLowerCase().includes(q) ||
          (e.resource_type || "").toLowerCase().includes(q)
      )
      .slice(0, 150);
  });

  const addList = () => {
    const url = newUrl().trim();
    const ok =
      /^https:\/\/\S+$/i.test(url) ||
      /^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?(\/\S*)?$/i.test(url);
    if (!ok) {
      setListError("Enter an HTTPS filter-list URL (HTTP only for localhost).");
      return;
    }
    setListError("");
    postIpc({ type: "gshield_add_subscription", title: newTitle().trim(), url });
    setNewUrl("");
    setNewTitle("");
  };

  const addHost = () => {
    const host = newHost().trim().toLowerCase();
    if (!/^[a-z0-9.-]+\.[a-z]{2,}$/.test(host) && host !== "localhost") {
      setAllowError("Enter a plain domain like example.com.");
      return;
    }
    setAllowError("");
    postIpc({ type: "gshield_add_allowlist", host });
    setNewHost("");
  };

  return (
    <div class="flex flex-col gap-[18px]">
      <div class="flex items-center justify-between gap-3">
        <h1 class="text-[22px] font-bold text-text-strong">G-Shield</h1>
        <Show when={state()?.updating}>
          <span class="inline-flex items-center gap-1.5 rounded-full bg-bg-hover px-2.5 py-1 text-[11px] font-semibold text-text-muted">
            <RefreshCw size={12} stroke-width={2} class="animate-spin" />
            Updating lists…
          </span>
        </Show>
      </div>

      <Show
        when={state()}
        fallback={
          <div class="rounded-xl border border-border bg-bg-panel px-4 py-8 text-center text-[13px] text-text-dim">
            Loading G-Shield state…
          </div>
        }
      >
        {(s) => (
          <>
            {/* Overview */}
            <Card
              title="Protection"
              subtitle={`${s().rules.toLocaleString()} active rules · ${
                s().global_enabled ? "G-Shield is on" : "G-Shield is off"
              }`}
              action={
                <Toggle
                  checked={s().global_enabled}
                  title="Toggle G-Shield globally"
                  onChange={() => postIpc({ type: "toggle_gshield_global" })}
                />
              }
            >
              <For each={FEATURE_ROWS}>
                {(row) => (
                  <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3 last:border-b-0">
                    <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                      <span class="text-[13px] font-semibold text-text-strong">{row.title}</span>
                      <span class="text-[11px] text-text-muted">{row.desc}</span>
                    </div>
                    <Toggle
                      checked={s().features[row.key]}
                      title={row.title}
                      onChange={() =>
                        postIpc({
                          type: "gshield_set_feature",
                          name: row.key,
                          enabled: !s().features[row.key],
                        })
                      }
                    />
                  </div>
                )}
              </For>
            </Card>

            {/* Filter lists */}
            <Card
              title="Filter lists"
              subtitle="Subscriptions download in the background and apply automatically"
              action={
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    class={btnClass}
                    disabled={s().updating}
                    onClick={() => postIpc({ type: "gshield_update_lists" })}
                  >
                    <RefreshCw size={14} stroke-width={2} />
                    {s().updating ? "Updating…" : "Update all now"}
                  </button>
                </div>
              }
            >
              <div class="flex flex-wrap items-center justify-between gap-3 border-b border-border-soft px-4 py-3">
                <div class="flex items-center gap-2.5">
                  <Toggle
                    checked={s().lists_auto_update}
                    title="Auto-update filter lists"
                    onChange={() =>
                      postIpc({ type: "gshield_set_auto_update", enabled: !s().lists_auto_update })
                    }
                  />
                  <span class="text-[13px] text-text">Auto-update</span>
                </div>
                <label class="flex items-center gap-2 text-[12px] text-text-muted">
                  Check every
                  <select
                    class="h-8 rounded-lg border border-border-input bg-bg-input px-2 text-[12px] text-text outline-none focus:border-accent"
                    value={s().lists_update_interval_hours}
                    onChange={(e) =>
                      postIpc({
                        type: "gshield_set_update_interval",
                        hours: Number(e.currentTarget.value),
                      })
                    }
                  >
                    <option value="6">6 hours</option>
                    <option value="12">12 hours</option>
                    <option value="24">24 hours</option>
                    <option value="48">48 hours</option>
                    <option value="72">72 hours</option>
                    <option value="168">1 week</option>
                  </select>
                </label>
              </div>

              <For each={s().subscriptions}>
                {(sub) => (
                  <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3 last:border-b-0">
                    <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                      <div class="flex items-center gap-2">
                        <span class="truncate text-[13px] font-semibold text-text-strong">
                          {sub.title}
                        </span>
                        <Show when={sub.error}>
                          <span
                            class="truncate rounded-full bg-red-500/15 px-2 py-0.5 text-[10px] font-semibold text-red-500"
                            title={sub.error || ""}
                          >
                            {sub.error}
                          </span>
                        </Show>
                      </div>
                      <span class="truncate text-[11px] text-text-muted">{sub.url}</span>
                      <span class="text-[11px] text-text-dim">
                        {sub.enabled
                          ? sub.rules > 0
                            ? `${sub.rules.toLocaleString()} rules · updated ${formatWhen(sub.last_updated)}`
                            : sub.last_updated
                              ? `Updated ${formatWhen(sub.last_updated)}`
                              : "Not downloaded yet"
                          : "Disabled"}
                      </span>
                    </div>
                    <div class="flex shrink-0 items-center gap-2">
                      <Toggle
                        checked={sub.enabled}
                        title={`Toggle ${sub.title}`}
                        onChange={() =>
                          postIpc({
                            type: "gshield_set_list_enabled",
                            id: sub.id,
                            enabled: !sub.enabled,
                          })
                        }
                      />
                      <button
                        type="button"
                        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim transition-colors hover:bg-red-500/15 hover:text-red-500"
                        title={`Remove ${sub.title}`}
                        onClick={() =>
                          postIpc({ type: "gshield_remove_subscription", id: sub.id })
                        }
                      >
                        <Trash2 size={14} stroke-width={2} />
                      </button>
                    </div>
                  </div>
                )}
              </For>

              <div class="flex flex-col gap-2 px-4 py-3">
                <div class="flex items-center gap-2">
                  <input
                    type="text"
                    class={inputClass}
                    placeholder="https://example.com/filters.txt"
                    value={newUrl()}
                    onInput={(e) => setNewUrl(e.currentTarget.value)}
                  />
                  <input
                    type="text"
                    class="h-8 w-40 rounded-lg border border-border-input bg-bg-input px-2.5 text-[12px] text-text outline-none placeholder:text-text-dim focus:border-accent"
                    placeholder="Title (optional)"
                    value={newTitle()}
                    onInput={(e) => setNewTitle(e.currentTarget.value)}
                  />
                  <button type="button" class={btnClass} onClick={addList}>
                    <Plus size={14} stroke-width={2} />
                    Add list
                  </button>
                </div>
                <Show when={listError()}>
                  <span class="text-[11px] text-red-500">{listError()}</span>
                </Show>
              </div>
            </Card>

            {/* Custom rules */}
            <Card
              title="Custom rules"
              subtitle="Standard Adblock Plus / uBlock Origin syntax — network, cosmetic and scriptlet rules"
              action={
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    class={btnClass}
                    title="Open custom-rules.txt in Notepad"
                    onClick={() => postIpc({ type: "open_filters" })}
                  >
                    <FolderOpen size={14} stroke-width={2} />
                    Open file
                  </button>
                  <button
                    type="button"
                    class={btnClass}
                    disabled={!rulesDirty()}
                    onClick={() => {
                      postIpc({ type: "gshield_save_custom_rules", text: rulesDraft() });
                      setRulesDirty(false);
                      setRulesSaved(true);
                      setTimeout(() => setRulesSaved(false), 2500);
                    }}
                  >
                    <Show when={rulesSaved()} fallback={<Save size={14} stroke-width={2} />}>
                      <Check size={14} stroke-width={2} />
                    </Show>
                    {rulesSaved() ? "Saved" : "Save rules"}
                  </button>
                </div>
              }
            >
              <div class="px-4 py-3">
                <textarea
                  class="h-44 w-full resize-y rounded-lg border border-border-input bg-bg-input p-2.5 font-mono text-[12px] leading-relaxed text-text outline-none focus:border-accent"
                  spellcheck={false}
                  placeholder="||ads.example.com^&#10;example.com##.ad-banner&#10;example.com##+js(set-constant, canRunAds, false)"
                  value={rulesDraft()}
                  onInput={(e) => {
                    setRulesDraft(e.currentTarget.value);
                    setRulesDirty(e.currentTarget.value !== (state()?.custom_rules ?? ""));
                    setRulesSaved(false);
                  }}
                />
                <div class="pt-1.5 text-[11px] text-text-dim">
                  Changes apply on Save. Limits: 1 MB / 20,000 lines.
                </div>
              </div>
            </Card>

            {/* Sites & picker rules */}
            <Card
              title="Sites & picked elements"
              subtitle="Sites where G-Shield is disabled, and elements hidden with the element picker"
            >
              <div class="flex flex-col gap-2 border-b border-border-soft px-4 py-3">
                <span class="text-[12px] font-semibold text-text">Disabled sites</span>
                <Show
                  when={s().allowlist.length > 0}
                  fallback={<span class="text-[11px] text-text-dim">No sites disabled.</span>}
                >
                  <div class="flex flex-wrap gap-1.5">
                    <For each={s().allowlist}>
                      {(host) => (
                        <span class="inline-flex items-center gap-1 rounded-full bg-bg-hover px-2.5 py-1 text-[11px] font-medium text-text">
                          {host}
                          <button
                            type="button"
                            class="cursor-pointer text-text-dim hover:text-red-500"
                            title={`Re-enable G-Shield on ${host}`}
                            onClick={() =>
                              postIpc({ type: "gshield_remove_allowlist", host })
                            }
                          >
                            <X size={12} stroke-width={2} />
                          </button>
                        </span>
                      )}
                    </For>
                  </div>
                </Show>
                <div class="flex items-center gap-2 pt-1">
                  <input
                    type="text"
                    class={inputClass}
                    placeholder="example.com"
                    value={newHost()}
                    onInput={(e) => setNewHost(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") addHost();
                    }}
                  />
                  <button type="button" class={btnClass} onClick={addHost}>
                    <Plus size={14} stroke-width={2} />
                    Disable on site
                  </button>
                </div>
                <Show when={allowError()}>
                  <span class="text-[11px] text-red-500">{allowError()}</span>
                </Show>
              </div>

              <div class="flex flex-col gap-2 px-4 py-3">
                <span class="text-[12px] font-semibold text-text">Picked elements</span>
                <Show
                  when={s().site_rules.length > 0}
                  fallback={
                    <span class="text-[11px] text-text-dim">
                      No picked elements yet — use “Block element” from the G-Shield popup.
                    </span>
                  }
                >
                  <For each={s().site_rules}>
                    {(rule) => (
                      <div class="flex items-center justify-between gap-2 rounded-lg border border-border-soft bg-bg-input px-2.5 py-1.5">
                        <span class="min-w-0 flex-1 truncate font-mono text-[11px] text-text">
                          {rule.host}##{rule.selector}
                        </span>
                        <button
                          type="button"
                          class="inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-text-dim transition-colors hover:bg-red-500/15 hover:text-red-500"
                          title="Remove rule"
                          onClick={() =>
                            postIpc({
                              type: "gshield_remove_site_rule",
                              host: rule.host,
                              selector: rule.selector,
                            })
                          }
                        >
                          <Trash2 size={13} stroke-width={2} />
                        </button>
                      </div>
                    )}
                  </For>
                </Show>
              </div>
            </Card>

            {/* Blocked log */}
            <Card
              title="Blocked requests"
              subtitle={`Recent blocked and redirected requests (session only, not saved to disk) · ${s().log.length} shown`}
              action={
                <button
                  type="button"
                  class={btnDangerClass}
                  disabled={s().log.length === 0}
                  onClick={() => postIpc({ type: "gshield_clear_log" })}
                >
                  <Trash2 size={14} stroke-width={2} />
                  Clear log
                </button>
              }
            >
              <div class="border-b border-border-soft px-4 py-2.5">
                <div class="flex h-8 items-center gap-2 rounded-lg border border-border-input bg-bg-input px-2.5 text-text-dim focus-within:border-accent">
                  <Search size={13} stroke-width={2} />
                  <input
                    type="text"
                    class="flex-1 bg-transparent text-[12px] text-text outline-none"
                    placeholder="Filter by URL, site, type or rule…"
                    value={logQuery()}
                    onInput={(e) => setLogQuery(e.currentTarget.value)}
                  />
                </div>
              </div>
              <div class="max-h-[320px] overflow-y-auto">
                <Show
                  when={filteredLog().length > 0}
                  fallback={
                    <div class="px-4 py-6 text-center text-[12px] text-text-dim">
                      No blocked requests recorded this session.
                    </div>
                  }
                >
                  <For each={filteredLog()}>
                    {(entry: GShieldLogEntry) => (
                      <div class="flex items-center gap-2 border-b border-border-soft px-4 py-1.5 text-[11px] last:border-b-0">
                        <span class="w-[62px] shrink-0 tabular-nums text-text-dim">
                          {formatTime(entry.ts)}
                        </span>
                        <span
                          class={`w-[34px] shrink-0 rounded px-1 py-px text-center text-[9px] font-bold uppercase ${
                            entry.action === "redirected"
                              ? "bg-dl-bg text-dl-fg"
                              : "bg-shield-on-bg text-shield-on"
                          }`}
                        >
                          {entry.action === "redirected" ? "RDR" : "BLK"}
                        </span>
                        <span class="w-[70px] shrink-0 truncate text-text-muted">
                          {TYPE_LABELS[entry.resource_type] || entry.resource_type}
                        </span>
                        <span
                          class="min-w-0 flex-1 truncate text-text"
                          title={
                            (entry.rule ? `Rule: ${entry.rule}\n` : "") +
                            (entry.source ? `List: ${entry.source}\n` : "") +
                            `Site: ${entry.page_host}\n${entry.url}`
                          }
                        >
                          {entry.url}
                        </span>
                        <span class="w-[110px] shrink-0 truncate text-right text-text-dim" title={entry.source || ""}>
                          {entry.source || entry.page_host}
                        </span>
                      </div>
                    )}
                  </For>
                </Show>
              </div>
            </Card>
          </>
        )}
      </Show>
    </div>
  );
}
