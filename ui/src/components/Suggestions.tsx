import { For, Show, createEffect, createMemo } from "solid-js";
import { History, Search, Star } from "lucide-solid";
import type { SuggestionItem } from "../ipc";

/** Shared between the url input (aria-controls/aria-activedescendant) and the
 * dropdown rendered here. */
export const SUGGESTIONS_LISTBOX_ID = "gb-url-suggestions";
export const suggestionOptionId = (index: number) => `${SUGGESTIONS_LISTBOX_ID}-${index}`;

interface SuggestionsProps {
  items: SuggestionItem[];
  selectedIndex: number;
  query: string;
  engineName?: string;
  onPick: (url: string) => void;
  onHover: (index: number) => void;
  onDelete: (item: SuggestionItem) => void;
}

function timeAgo(ts: number): string {
  if (!ts) return "";
  const now = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, now - ts);
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86_400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 30 * 86_400) return `${Math.floor(diff / 86_400)}d ago`;
  const date = new Date(ts * 1000);
  return date.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function metadataFor(item: SuggestionItem, engineName: string): string {
  if (item.kind === "search") return "Search the web";
  if (item.kind === "web") return `${engineName} suggestion`;
  const parts: string[] = [];
  if (item.kind === "bookmark" || item.bookmarked) parts.push("Bookmark");
  const visits = item.visits ?? 0;
  if (visits > 0) parts.push(visits === 1 ? "1 visit" : `${visits} visits`);
  if (item.last_visited) parts.push(timeAgo(item.last_visited));
  return parts.join(" · ");
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

interface HighlightPart {
  text: string;
  match: boolean;
}

function Highlight(props: { text: string; query: string }) {
  const parts = createMemo<HighlightPart[]>(() => {
    const text = props.text ?? "";
    const tokens = props.query
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map(escapeRegExp);
    if (tokens.length === 0) return [{ text, match: false }];
    tokens.sort((a, b) => b.length - a.length);
    try {
      const re = new RegExp(tokens.join("|"), "gi");
      const out: HighlightPart[] = [];
      let last = 0;
      let match: RegExpExecArray | null;
      while ((match = re.exec(text)) !== null) {
        if (match.index > last) {
          out.push({ text: text.slice(last, match.index), match: false });
        }
        if (match[0].length > 0) {
          out.push({ text: match[0], match: true });
          last = match.index + match[0].length;
        } else {
          re.lastIndex++;
        }
      }
      if (last < text.length) out.push({ text: text.slice(last), match: false });
      return out.length > 0 ? out : [{ text, match: false }];
    } catch {
      return [{ text, match: false }];
    }
  });
  return (
    <For each={parts()}>
      {(part) =>
        part.match ? (
          <mark class="rounded-[2px] bg-accent/30 px-0.5 text-text-strong">{part.text}</mark>
        ) : (
          <>{part.text}</>
        )
      }
    </For>
  );
}

function TypeIcon(props: { kind: SuggestionItem["kind"]; bookmarked?: boolean }) {
  if (props.kind === "bookmark") {
    return (
      <span class="flex w-3.5 shrink-0 items-center justify-center text-yellow-500">
        <Star size={12} stroke-width={2} fill="currentColor" />
      </span>
    );
  }
  if (props.kind === "history") {
    return (
      <span class="flex w-3.5 shrink-0 items-center justify-center text-dl-fg">
        <History size={12} stroke-width={2} />
      </span>
    );
  }
  return (
    <span class="flex w-3.5 shrink-0 items-center justify-center text-accent">
      <Search size={12} stroke-width={2} />
    </span>
  );
}

function displayTitle(item: SuggestionItem, engineName: string): string {
  if (item.kind === "search") return `Search ${engineName} for "${item.title}"`;
  return item.title || item.url;
}

function displayUrl(item: SuggestionItem): string {
  return item.url;
}

export function Suggestions(props: SuggestionsProps) {
  let listEl: HTMLDivElement | undefined;

  // Keep the keyboard-selected row visible when the list scrolls.
  createEffect(() => {
    const idx = props.selectedIndex;
    if (idx < 0) return;
    const el = listEl?.querySelector<HTMLElement>(`#${suggestionOptionId(idx)}`);
    el?.scrollIntoView({ block: "nearest" });
  });

  return (
    <div
      ref={listEl}
      id={SUGGESTIONS_LISTBOX_ID}
      role="listbox"
      aria-label="Suggestions"
      class="flex max-h-[248px] flex-col gap-0.5 overflow-y-auto border-b border-border bg-bg-panel px-2 pt-1 pb-1.5"
    >
      <For each={props.items}>
        {(item, idx) => {
          const selected = () => idx() === props.selectedIndex;
          return (
            <div
              id={suggestionOptionId(idx())}
              role="option"
              data-suggestion-kind={item.kind}
              data-suggestion-url={item.url}
              aria-selected={selected() ? "true" : "false"}
              class="group flex h-[38px] shrink-0 cursor-pointer items-center gap-2 rounded-md px-2 text-xs transition-colors"
              classList={{ "bg-bg-hover": selected() }}
              onMouseDown={(e) => {
                e.preventDefault();
                props.onPick(item.url);
              }}
              onMouseMove={() => {
                if (!selected()) props.onHover(idx());
              }}
            >
              <TypeIcon kind={item.kind} bookmarked={item.bookmarked} />
              <div class="flex min-w-0 flex-1 flex-col justify-center gap-0.5">
                <div class="flex min-w-0 items-center gap-2">
                  <span class="truncate text-[12px] font-medium text-text">
                    <Highlight
                      text={displayTitle(item, props.engineName || "Google")}
                      query={props.query}
                    />
                  </span>
                  <span class="ml-auto shrink-0 text-[10px] tabular-nums text-text-dim">
                    {metadataFor(item, props.engineName || "Google")}
                  </span>
                </div>
                <div class="truncate text-[10.5px] text-text-dim">
                  <Highlight text={displayUrl(item)} query={props.query} />
                </div>
              </div>
              <Show when={item.kind === "history"}>
                <button
                  type="button"
                  tabIndex={-1}
                  class="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded bg-transparent text-text-dim opacity-0 transition-opacity hover:bg-bg-hover hover:text-text-strong group-hover:opacity-100"
                  classList={{ "opacity-100": selected() }}
                  title="Remove from history (Delete)"
                  aria-label="Remove from history"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                  }}
                  onClick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    props.onDelete(item);
                  }}
                >
                  <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                    <path
                      d="M1.5 1.5L8.5 8.5M8.5 1.5L1.5 8.5"
                      stroke="currentColor"
                      stroke-width="1.6"
                      stroke-linecap="round"
                    />
                  </svg>
                </button>
              </Show>
            </div>
          );
        }}
      </For>
    </div>
  );
}
