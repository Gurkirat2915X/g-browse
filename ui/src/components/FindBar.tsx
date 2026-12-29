interface FindBarProps {
  query: string;
  setInputRef: (el: HTMLInputElement) => void;
  onInput: (value: string) => void;
  onFind: (backwards: boolean) => void;
  onClose: () => void;
}

export function FindBar(props: FindBarProps) {
  return (
    <div class="find-bar">
      <span class="find-label">Find:</span>
      <input
        ref={props.setInputRef}
        class="find-input"
        type="text"
        value={props.query}
        placeholder="Search in page..."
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
        class="icon-btn"
        title="Previous match"
        onClick={() => props.onFind(true)}
      >
        &#8593;
      </button>
      <button
        type="button"
        class="icon-btn"
        title="Next match"
        onClick={() => props.onFind(false)}
      >
        &#8595;
      </button>
      <button type="button" class="icon-btn" title="Close (Esc)" onClick={props.onClose}>
        &#10005;
      </button>
    </div>
  );
}
