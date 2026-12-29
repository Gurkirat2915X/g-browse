import { Show } from "solid-js";
import { GBlockIcon } from "./GBlockIcon";

interface NavBarProps {
  url: string;
  isLoading: boolean;
  isBookmarked: boolean;
  gblockEnabled: boolean;
  gblockCount: number;
  downloadText: string | null;
  downloadDone: boolean;
  setInputRef: (el: HTMLInputElement) => void;
  onUrlInput: (value: string) => void;
  onUrlSubmit: () => void;
  onUrlKeyDown: (e: KeyboardEvent) => void;
  onUrlFocus: () => void;
  onUrlBlur: () => void;
  onBack: () => void;
  onForward: () => void;
  onReloadOrStop: () => void;
  onHome: () => void;
  onToggleBookmark: () => void;
  onToggleGBlockPanel: (e: MouseEvent) => void;
  onToggleFind: () => void;
  onDismissDownload: () => void;
}

export function NavBar(props: NavBarProps) {
  return (
    <div class="navbar">
      <button type="button" class="icon-btn" title="Back (Alt+Left)" onClick={props.onBack}>
        &#8592;
      </button>
      <button type="button" class="icon-btn" title="Forward (Alt+Right)" onClick={props.onForward}>
        &#8594;
      </button>
      <button
        type="button"
        class="icon-btn"
        title={props.isLoading ? "Stop" : "Reload (Ctrl+R)"}
        onClick={props.onReloadOrStop}
      >
        {props.isLoading ? "\u2715" : "\u21BB"}
      </button>
      <button type="button" class="icon-btn" title="Home" onClick={props.onHome}>
        &#8962;
      </button>

      <form
        class="url-form"
        onSubmit={(e) => {
          e.preventDefault();
          props.onUrlSubmit();
        }}
      >
        <input
          ref={props.setInputRef}
          class="url-input"
          type="text"
          value={props.url}
          placeholder="Search Google or enter website URL"
          spellcheck={false}
          autocomplete="off"
          onInput={(e) => props.onUrlInput(e.currentTarget.value)}
          onKeyDown={props.onUrlKeyDown}
          onFocus={props.onUrlFocus}
          onBlur={props.onUrlBlur}
        />
        <button
          type="button"
          classList={{ "icon-btn": true, "star-btn": true, active: props.isBookmarked }}
          title="Bookmark page (Ctrl+D)"
          onClick={props.onToggleBookmark}
        >
          {props.isBookmarked ? "\u2605" : "\u2606"}
        </button>
      </form>

      <button
        type="button"
        classList={{ "gblock-btn": true, off: !props.gblockEnabled }}
        title={
          props.gblockEnabled
            ? `G-block active (${props.gblockCount} blocked) — click for controls`
            : "G-block paused on this site — click for controls"
        }
        onClick={props.onToggleGBlockPanel}
      >
        <GBlockIcon />
        <span>{props.gblockEnabled ? String(props.gblockCount) : "OFF"}</span>
      </button>

      <button type="button" class="icon-btn" title="Find in page (Ctrl+F)" onClick={props.onToggleFind}>
        &#8981;
      </button>

      <Show when={props.downloadText}>
        <span
          classList={{ "dl-pill": true, done: props.downloadDone }}
          title="Click to dismiss"
          onClick={props.onDismissDownload}
        >
          {props.downloadText}
        </span>
      </Show>

      <div classList={{ progress: true, loading: props.isLoading }} />
    </div>
  );
}
