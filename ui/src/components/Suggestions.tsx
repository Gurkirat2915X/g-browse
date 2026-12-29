import { For } from "solid-js";
import { History, Star } from "lucide-solid";
import type { SuggestionItem } from "../ipc";

interface SuggestionsProps {
  items: SuggestionItem[];
  selectedIndex: number;
  onPick: (url: string) => void;
}

export function Suggestions(props: SuggestionsProps) {
  return (
    <div class="suggestions">
      <For each={props.items}>
        {(item, idx) => (
          <div
            classList={{
              "suggestion-item": true,
              selected: idx() === props.selectedIndex,
            }}
            onMouseDown={(e) => {
              e.preventDefault();
              props.onPick(item.url);
            }}
          >
            <span
              classList={{
                "suggestion-kind": true,
                history: item.kind === "history",
              }}
            >
              {item.kind === "bookmark" ? (
                <Star size={12} stroke-width={2} fill="currentColor" />
              ) : (
                <History size={12} stroke-width={2} />
              )}
            </span>
            <span class="suggestion-title">{item.title || item.url}</span>
            <span class="suggestion-url">{item.url}</span>
          </div>
        )}
      </For>
    </div>
  );
}
