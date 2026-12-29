import { Show } from "solid-js";
import {
  ArrowLeft,
  ArrowRight,
  Download,
  Globe,
  Home,
  Lock,
  RotateCw,
  Search,
  Settings,
  Star,
  VenetianMask,
  X,
} from "lucide-solid";
import { GBlockIcon } from "./GBlockIcon";

interface NavBarProps {
  url: string;
  isLoading: boolean;
  isBookmarked: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  gblockEnabled: boolean;
  gblockCount: number;
  activeDownloads: number;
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
  onToggleDownloadsPanel: (e: MouseEvent) => void;
  onToggleFind: () => void;
  onOpenIncognito: () => void;
  onOpenSettings: () => void;
  onDismissDownload: () => void;
}

export function NavBar(props: NavBarProps) {
  const isSecure = () => props.url.startsWith("https://");

  return (
    <div class="navbar">
      <button
        type="button"
        class="icon-btn"
        disabled={!props.canGoBack}
        title="Back (Alt+Left)"
        onClick={props.onBack}
      >
        <ArrowLeft size={16} stroke-width={2} />
      </button>
      <button
        type="button"
        class="icon-btn"
        disabled={!props.canGoForward}
        title="Forward (Alt+Right)"
        onClick={props.onForward}
      >
        <ArrowRight size={16} stroke-width={2} />
      </button>
      <button
        type="button"
        class="icon-btn"
        title={props.isLoading ? "Stop" : "Reload (Ctrl+R)"}
        onClick={props.onReloadOrStop}
      >
        {props.isLoading ? <X size={16} stroke-width={2} /> : <RotateCw size={15} stroke-width={2} />}
      </button>
      <button type="button" class="icon-btn" title="Home" onClick={props.onHome}>
        <Home size={15} stroke-width={2} />
      </button>

      <form
        class="url-form"
        onSubmit={(e) => {
          e.preventDefault();
          props.onUrlSubmit();
        }}
      >
        <Show when={props.url.length > 0}>
          <span
            classList={{ "url-lock": true, secure: isSecure() }}
            title={isSecure() ? "Secure connection (HTTPS)" : "Not HTTPS"}
          >
            {isSecure() ? <Lock size={12} stroke-width={2.2} /> : <Globe size={12} stroke-width={2} />}
          </span>
        </Show>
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
          <Star
            size={14}
            stroke-width={2}
            fill={props.isBookmarked ? "currentColor" : "none"}
          />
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

      <button
        type="button"
        class="icon-btn dl-nav-btn"
        title="Downloads"
        onClick={props.onToggleDownloadsPanel}
      >
        <Download size={15} stroke-width={2} />
        <Show when={props.activeDownloads > 0}>
          <span class="dl-badge">{props.activeDownloads}</span>
        </Show>
      </button>

      <button type="button" class="icon-btn" title="Find in page (Ctrl+F)" onClick={props.onToggleFind}>
        <Search size={15} stroke-width={2} />
      </button>

      <button
        type="button"
        class="icon-btn"
        title="New Incognito window (Ctrl+Shift+N)"
        onClick={props.onOpenIncognito}
      >
        <VenetianMask size={15} stroke-width={2} />
      </button>

      <button type="button" class="icon-btn" title="Settings, History & Bookmarks" onClick={props.onOpenSettings}>
        <Settings size={15} stroke-width={2} />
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
