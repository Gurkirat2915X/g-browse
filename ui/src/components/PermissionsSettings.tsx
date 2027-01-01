import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { ChevronLeft, ChevronRight, Lock, Search, Trash2 } from "lucide-solid";
import type { PermissionEntry } from "../ipc";
import { PermissionKindIcon } from "./PermissionPrompt";

const PAGE_SIZE = 20;
const btnClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:enabled:bg-bg-hover disabled:cursor-default disabled:opacity-45";
const btnDangerClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:enabled:border-red-500/35 hover:enabled:bg-red-500/15 hover:enabled:text-red-500 disabled:cursor-default disabled:opacity-45";

type DecisionFilter = "all" | "allow" | "block";

interface PermissionsSettingsProps {
  entries: PermissionEntry[];
  onRemove: (origin: string, kind: string) => void;
  onClear: () => void;
}

export function PermissionsSettings(props: PermissionsSettingsProps) {
  const incognito = () => document.documentElement.dataset.incognito === "true";
  const [query, setQuery] = createSignal("");
  const [decisionFilter, setDecisionFilter] = createSignal<DecisionFilter>("all");
  const [page, setPage] = createSignal(1);

  const counts = createMemo(() => {
    let allow = 0;
    let block = 0;
    for (const entry of props.entries) {
      if (entry.decision === "allow") allow++;
      else block++;
    }
    return { all: props.entries.length, allow, block };
  });

  const filtered = createMemo(() => {
    const tokens = query().trim().toLowerCase().split(/\s+/).filter(Boolean);
    const decision = decisionFilter();
    return props.entries.filter((entry) => {
      if (decision !== "all" && entry.decision !== decision) return false;
      if (tokens.length === 0) return true;
      const haystack = [
        entry.host,
        entry.origin,
        entry.kind,
        entry.label,
        entry.decision,
        entry.decision === "allow" ? "allowed" : "blocked",
      ]
        .join(" ")
        .toLowerCase();
      return tokens.every((token) => haystack.includes(token));
    });
  });

  const totalPages = createMemo(() => Math.max(1, Math.ceil(filtered().length / PAGE_SIZE)));
  const clampedPage = createMemo(() => Math.min(page(), totalPages()));
  const pagedEntries = createMemo(() => {
    const start = (clampedPage() - 1) * PAGE_SIZE;
    return filtered().slice(start, start + PAGE_SIZE);
  });
  const rangeStart = createMemo(() => (filtered().length === 0 ? 0 : (clampedPage() - 1) * PAGE_SIZE + 1));
  const rangeEnd = createMemo(() => Math.min(clampedPage() * PAGE_SIZE, filtered().length));

  createEffect(() => {
    // Reset to the first page whenever the search text or decision filter changes.
    query();
    decisionFilter();
    setPage(1);
  });

  createEffect(() => {
    if (page() > totalPages()) {
      setPage(totalPages());
    }
  });

  const clearFilters = () => {
    setQuery("");
    setDecisionFilter("all");
  };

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
        <div class="flex items-start gap-3 px-4 py-3.5">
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
              {incognito()
                ? " Incognito permissions apply only to this window and are cleared when you close it."
                : ""}
            </span>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2.5">
        <div class="flex h-[34px] min-w-[220px] flex-1 items-center gap-2 rounded-lg border border-border-input bg-bg-input px-3 text-text-dim focus-within:border-accent">
          <Search size={14} stroke-width={2} />
          <input
            type="text"
            class="min-w-0 flex-1 bg-transparent text-[13px] text-text outline-none placeholder:text-text-dim"
            value={query()}
            placeholder="Search permissions by site, type, or Allowed / Blocked"
            aria-label="Search site permissions"
            data-permission-search="true"
            spellcheck={false}
            onInput={(e) => setQuery(e.currentTarget.value)}
          />
        </div>
        <div
          class="flex items-center gap-1 rounded-lg border border-border-input bg-bg-input p-1"
          role="group"
          aria-label="Filter permissions by decision"
        >
          <For each={[
            { id: "all" as const, label: "All", count: () => counts().all },
            { id: "allow" as const, label: "Allowed", count: () => counts().allow },
            { id: "block" as const, label: "Blocked", count: () => counts().block },
          ]}>
            {(option) => {
              const active = () => decisionFilter() === option.id;
              return (
                <button
                  type="button"
                  data-permission-filter={option.id}
                  aria-pressed={active() ? "true" : "false"}
                  class="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-md border-none px-2.5 text-[11.5px] font-semibold transition-colors"
                  classList={{
                    "bg-accent/15 text-accent": active(),
                    "bg-transparent text-text-muted hover:bg-bg-hover hover:text-text-strong":
                      !active(),
                  }}
                  onClick={() => setDecisionFilter(option.id)}
                >
                  {option.label}
                  <span class="text-[10px] font-bold tabular-nums opacity-70">
                    {option.count()}
                  </span>
                </button>
              );
            }}
          </For>
        </div>
      </div>

      <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
        <Show
          when={filtered().length > 0}
          fallback={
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
              <div class="flex flex-col items-center gap-2 px-4 py-10 text-center">
                <Search size={20} stroke-width={1.7} class="text-text-dim" />
                <span class="text-[13px] font-medium text-text-muted">
                  No matching permissions
                </span>
                <span class="text-[11px] text-text-dim">
                  Try a different search, or reset the filter.
                </span>
                <button type="button" class={btnClass} onClick={clearFilters}>
                  Clear search & filter
                </button>
              </div>
            </Show>
          }
        >
          <For each={pagedEntries()}>
            {(entry, index) => (
              <div
                class="stagger-row flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0"
                style={{ "--row-index": String(Math.min(index(), 5)) }}
                data-permission-row="true"
                data-permission-origin={entry.origin}
                data-permission-kind={entry.kind}
                data-permission-decision={entry.decision}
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

      <Show when={filtered().length > PAGE_SIZE}>
        <div
          class="flex items-center justify-between px-0.5 text-xs text-text-muted"
          data-permission-pagination="true"
        >
          <span data-permission-page-info="true">
            Showing {rangeStart()}–{rangeEnd()} of {filtered().length}
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              data-permission-prev="true"
              class={btnClass}
              disabled={clampedPage() <= 1}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
            >
              <ChevronLeft size={14} stroke-width={2} />
              Prev
            </button>
            <span data-permission-page-number="true">
              Page {clampedPage()} / {totalPages()}
            </span>
            <button
              type="button"
              data-permission-next="true"
              class={btnClass}
              disabled={clampedPage() >= totalPages()}
              onClick={() => setPage((p) => Math.min(totalPages(), p + 1))}
            >
              Next
              <ChevronRight size={14} stroke-width={2} />
            </button>
          </div>
        </div>
      </Show>
    </>
  );
}
