import { ChevronDown, ChevronUp, X } from "lucide-solid";

interface FindBarProps {
  query: string;
  setInputRef: (el: HTMLInputElement) => void;
  onInput: (value: string) => void;
  onFind: (backwards: boolean) => void;
  onClose: () => void;
}

const btnClass =
  "inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-icon transition-colors hover:bg-bg-hover hover:text-text-strong";

export function FindBar(props: FindBarProps) {
  return (
    <div class="flex h-[38px] items-center gap-1.5 border-b border-border bg-bg-panel px-2.5">
      <span class="text-xs text-text-muted">Find:</span>
      <input
        ref={props.setInputRef}
        class="h-[26px] w-[240px] rounded-md border border-border-input bg-bg-input px-2.5 text-xs text-text outline-none select-text focus:border-accent"
        type="text"
        value={props.query}
        placeholder="Search in page..."
        aria-label="Find in page"
        autocomplete="off"
        onInput={(e) => props.onInput(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            props.onFind(e.shiftKey);
          } else if (e.key === "Escape") {
            props.onClose();
          }
        }}
      />
      <button
        type="button"
        class={btnClass}
        title="Previous match"
        aria-label="Previous match"
        onClick={() => props.onFind(true)}
      >
        <ChevronUp size={15} stroke-width={2} />
      </button>
      <button
        type="button"
        class={btnClass}
        title="Next match"
        aria-label="Next match"
        onClick={() => props.onFind(false)}
      >
        <ChevronDown size={15} stroke-width={2} />
      </button>
      <button
        type="button"
        class={btnClass}
        title="Close (Esc)"
        aria-label="Close find bar"
        onClick={props.onClose}
      >
        <X size={15} stroke-width={2} />
      </button>
    </div>
  );
}
