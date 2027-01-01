import { For } from "solid-js";
import { History, Star } from "lucide-solid";
import type { SuggestionItem } from "../ipc";

/** Shared between the url input (aria-controls/aria-activedescendant) and the
 * dropdown rendered here. */
export const SUGGESTIONS_LISTBOX_ID = "gb-url-suggestions";
export const suggestionOptionId = (index: number) => `${SUGGESTIONS_LISTBOX_ID}-${index}`;

interface SuggestionsProps {
  items: SuggestionItem[];
  selectedIndex: number;
  onPick: (url: string) => void;
}

export function Suggestions(props: SuggestionsProps) {
  return (
    <div
      id={SUGGESTIONS_LISTBOX_ID}
      role="listbox"
      aria-label="Suggestions"
      class="flex flex-col gap-0.5 border-b border-border bg-bg-panel px-2 pt-1 pb-1.5"
    >
      <For each={props.items}>
        {(item, idx) => (
          <div
            id={suggestionOptionId(idx())}
            role="option"
            aria-selected={idx() === props.selectedIndex ? "true" : "false"}
            class="flex h-[30px] cursor-pointer items-center gap-2 rounded-md px-2.5 text-xs transition-colors hover:bg-bg-hover"
            classList={{ "bg-bg-hover": idx() === props.selectedIndex }}
            onMouseDown={(e) => {
              e.preventDefault();
              props.onPick(item.url);
            }}
          >
            <span
              class="flex w-3.5 shrink-0 items-center justify-center"
              classList={{
                "text-yellow-500": item.kind === "bookmark",
                "text-dl-fg": item.kind === "history",
              }}
            >
              {item.kind === "bookmark" ? (
                <Star size={12} stroke-width={2} fill="currentColor" />
              ) : (
                <History size={12} stroke-width={2} />
              )}
            </span>
            <span class="max-w-[42%] truncate font-medium text-text">
              {item.title || item.url}
            </span>
            <span class="flex-1 truncate text-text-dim">{item.url}</span>
          </div>
        )}
      </For>
    </div>
  );
}
