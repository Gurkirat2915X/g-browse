import "./theme";
import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import { Clock, Globe, History, Search, X } from "lucide-solid";
import type { TabSearchClosed, TabSearchPayload, TabSearchTab } from "./ipc";
import { postIpc } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

type Row =
  | { kind: "tab"; tab: TabSearchTab; key: string }
  | { kind: "closed"; closed: TabSearchClosed; key: string };

function scoreText(query: string, text: string): number {
  const q = query.toLowerCase().trim();
  const t = text.toLowerCase();
  if (!q) return 1;
  let score = 0;
  for (const token of q.split(/\s+/).filter(Boolean)) {
    const idx = t.indexOf(token);
    if (idx < 0) return 0;
    score += idx === 0 ? 20 : 10;
    if (idx > 0 && /[\s./:_-]/.test(t[idx - 1])) score += 6;
  }
  return score;
}

function scoreRow(query: string, title: string, url: string): number {
  if (!query.trim()) return 1;
  const t = scoreText(query, title);
  const u = scoreText(query, url);
  return Math.max(t * 1.2, u);
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function Highlight(props: { text: string; query: string }) {
  const parts = createMemo(() => {
    const text = props.text ?? "";
    const tokens = props.query
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map(escapeRegExp)
      .sort((a, b) => b.length - a.length);
    if (!tokens.length) return [{ text, match: false }];
    try {
      const re = new RegExp(tokens.join("|"), "gi");
      const out: { text: string; match: boolean }[] = [];
      let last = 0;
      let m: RegExpExecArray | null;
      while ((m = re.exec(text)) !== null) {
        if (m.index > last) out.push({ text: text.slice(last, m.index), match: false });
        if (m[0].length) {
          out.push({ text: m[0], match: true });
          last = m.index + m[0].length;
        } else {
          re.lastIndex++;
        }
      }
      if (last < text.length) out.push({ text: text.slice(last), match: false });
      return out.length ? out : [{ text, match: false }];
    } catch {
      return [{ text, match: false }];
    }
  });
  return (
    <For each={parts()}>
      {(p) =>
        p.match ? (
          <mark class="rounded-[2px] bg-accent/30 px-0.5 text-text-strong">{p.text}</mark>
        ) : (
          <>{p.text}</>
        )
      }
    </For>
  );
}

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

function TabSearchPopup() {
  const [payload, setPayload] = createSignal<TabSearchPayload>({
    tabs: [],
    active_id: 0,
    closed: [],
  });
  const [query, setQuery] = createSignal("");
  const [selected, setSelected] = createSignal(0);
  let inputEl: HTMLInputElement | undefined;
  let panelEl: HTMLDivElement | undefined;

  createPopupShell({
    closeMessage: { type: "tab_search_close" },
    registerIncognito: true,
    closeOnBlur: true,
  });

  const filteredTabs = createMemo<Row[]>(() => {
    const q = query().trim();
    const tabs = payload().tabs;
    return tabs
      .map((tab) => ({
        tab,
        score: scoreRow(q, tab.title || "New Tab", tab.url),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => ({
        kind: "tab" as const,
        tab: entry.tab,
        key: `tab-${entry.tab.id}`,
      }));
  });

  const filteredClosed = createMemo<Row[]>(() => {
    const q = query().trim();
    return payload()
      .closed.map((closed) => ({
        closed,
        score: scoreRow(q, closed.title || "New Tab", closed.url),
      }))
      .filter((entry) => entry.score > 0)
      .filter((entry) => q.length > 0 || payload().closed.length > 0)
      .map((entry) => ({
        kind: "closed" as const,
        closed: entry.closed,
        key: `closed-${entry.closed.stack_index}`,
      }));
  });

  const rows = createMemo<Row[]>(() => {
    if (query().trim()) {
      // Interleave by grouped sections, open tabs first when scores matter.
      return [...filteredTabs(), ...filteredClosed()];
    }
    return [...filteredTabs(), ...filteredClosed()];
  });

  const grouped = createMemo(() => {
    const list = rows();
    return {
      tabs: list.filter((r): r is Extract<Row, { kind: "tab" }> => r.kind === "tab"),
      closed: list.filter((r): r is Extract<Row, { kind: "closed" }> => r.kind === "closed"),
    };
  });

  const pick = (row: Row | undefined) => {
    if (!row) return;
    if (row.kind === "tab") {
      postIpc({ type: "tab_search_pick", kind: "tab", id: row.tab.id });
    } else {
      postIpc({
        type: "tab_search_pick",
        kind: "closed",
        stack_index: row.closed.stack_index,
      });
    }
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const count = rows().length;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (count) setSelected((selected() + 1) % count);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (count) setSelected((selected() - 1 + count) % count);
    } else if (e.key === "Enter") {
      e.preventDefault();
      pick(rows()[selected()]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      postIpc({ type: "tab_search_close" });
    }
  };

  const reportHeight = () => {
    requestAnimationFrame(() => {
      const h = panelEl?.getBoundingClientRect().height ?? 320;
      postIpc({ type: "tab_search_resize", height: Math.min(560, Math.max(140, Math.ceil(h))) });
    });
  };

  createEffect(() => {
    query();
    payload();
    rows();
    setSelected(0);
    requestAnimationFrame(reportHeight);
  });

  onMount(() => {
    window.__gbrowseSetTabSearch = (next) => {
      if (!next) return;
      setPayload(next);
      setQuery("");
      setSelected(0);
      queueMicrotask(() => {
        inputEl?.focus();
        inputEl?.select();
        reportHeight();
      });
    };
    const onResize = () => reportHeight();
    window.addEventListener("resize", onResize);
    onCleanup(() => {
      window.removeEventListener("resize", onResize);
      postIpc({ type: "tab_search_close" });
    });
  });

  return (
    <div
      ref={panelEl}
      class="popup-surface flex w-full flex-col overflow-hidden rounded-[14px] border border-border bg-bg-panel text-text shadow-2xl"
      role="dialog"
      aria-label="Search tabs"
      data-tab-search="true"
      onContextMenu={(e) => e.preventDefault()}
    >
      <div class="flex h-[52px] shrink-0 items-center gap-2.5 border-b border-border-soft px-3.5">
        <Search size={16} stroke-width={2} class="shrink-0 text-text-dim" />
        <input
          ref={inputEl}
          type="text"
          value={query()}
          placeholder="Search tabs & recently closed"
          aria-label="Search tabs"
          spellcheck={false}
          autocomplete="off"
          class="min-w-0 flex-1 bg-transparent text-[13.5px] text-text outline-none placeholder:text-text-dim"
          onInput={(e) => {
            setQuery(e.currentTarget.value);
          }}
          onKeyDown={onKeyDown}
        />
        <span class="shrink-0 rounded border border-border-soft px-1.5 py-0.5 text-[10px] font-semibold text-text-dim">
          Esc
        </span>
      </div>

      <div class="min-h-0 flex-1 overflow-y-auto p-1.5" role="listbox" aria-label="Tabs">
        <Show
          when={rows().length > 0}
          fallback={
            <div class="flex flex-col items-center gap-1.5 px-4 py-8 text-center">
              <Search size={18} stroke-width={1.8} class="text-text-dim" />
              <span class="text-[12.5px] font-semibold text-text-muted">No matching tabs</span>
            </div>
          }
        >
          <Show when={grouped().tabs.length > 0}>
            <div class="px-2 pt-1.5 pb-1 text-[10px] font-bold tracking-wider text-text-dim uppercase">
              Open tabs
            </div>
            <For each={grouped().tabs}>
              {(row, idx) => {
                const flatIndex = () => rows().findIndex((r) => r.key === row.key);
                const isSelected = () => selected() === flatIndex();
                const isActiveTab = () => row.tab.id === payload().active_id;
                return (
                  <button
                    type="button"
                    role="option"
                    aria-selected={isSelected() ? "true" : "false"}
                    data-tab-search-item="tab"
                    data-tab-id={row.tab.id}
                    data-active-tab={isActiveTab() ? "true" : "false"}
                    class="flex h-[44px] w-full shrink-0 cursor-pointer items-center gap-2.5 rounded-lg border-none px-2.5 text-left transition-colors"
                    classList={{
                      "bg-bg-hover": isSelected(),
                    }}
                    onMouseEnter={() => setSelected(flatIndex())}
                    onClick={() => pick(row)}
                  >
                    <span class="flex h-6 w-6 shrink-0 items-center justify-center">
                      <Show
                        when={row.tab.favicon}
                        fallback={<Globe size={15} stroke-width={1.9} class="text-text-dim" />}
                      >
                        <img class="h-4 w-4 rounded-[3px] object-contain" src={row.tab.favicon!} alt="" />
                      </Show>
                    </span>
                    <span class="min-w-0 flex-1">
                      <span class="flex items-center gap-2">
                        <span class="truncate text-[12.5px] font-semibold text-text-strong">
                          <Highlight text={row.tab.title || "New Tab"} query={query()} />
                        </span>
                        <Show when={isActiveTab()}>
                          <span class="shrink-0 rounded-full bg-accent/15 px-1.5 py-0.5 text-[9px] font-bold tracking-wide text-accent uppercase">
                            Current
                          </span>
                        </Show>
                      </span>
                      <span class="block truncate text-[10.5px] text-text-dim">
                        <Highlight text={row.tab.url} query={query()} />
                      </span>
                    </span>
                  </button>
                );
              }}
            </For>
          </Show>

          <Show when={grouped().closed.length > 0}>
            <div class="mt-1 flex items-center gap-1.5 border-t border-border-soft px-2 pt-2 pb-1 text-[10px] font-bold tracking-wider text-text-dim uppercase">
              <History size={11} stroke-width={2} />
              Recently closed
            </div>
            <For each={grouped().closed}>
              {(row) => {
                const flatIndex = () => rows().findIndex((r) => r.key === row.key);
                const isSelected = () => selected() === flatIndex();
                return (
                  <button
                    type="button"
                    role="option"
                    aria-selected={isSelected() ? "true" : "false"}
                    data-tab-search-item="closed"
                    data-stack-index={row.closed.stack_index}
                    class="flex h-[44px] w-full shrink-0 cursor-pointer items-center gap-2.5 rounded-lg border-none px-2.5 text-left transition-colors"
                    classList={{
                      "bg-bg-hover": isSelected(),
                    }}
                    onMouseEnter={() => setSelected(flatIndex())}
                    onClick={() => pick(row)}
                  >
                    <span class="flex h-6 w-6 shrink-0 items-center justify-center text-text-dim">
                      <Clock size={14} stroke-width={2} />
                    </span>
                    <span class="min-w-0 flex-1">
                      <span class="block truncate text-[12.5px] font-semibold text-text">
                        <Highlight text={row.closed.title || "New Tab"} query={query()} />
                      </span>
                      <span class="block truncate text-[10.5px] text-text-dim">
                        <Highlight text={row.closed.url} query={query()} />
                      </span>
                    </span>
                  </button>
                );
              }}
            </For>
          </Show>
        </Show>
      </div>
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <TabSearchPopup />, root);
}
