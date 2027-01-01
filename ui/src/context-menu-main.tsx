import "./theme";
import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import {
  ArrowLeft,
  ArrowRight,
  ClipboardPaste,
  Copy,
  ExternalLink,
  Image as ImageIcon,
  Link2,
  RotateCw,
  Save,
  Scissors,
  Search,
  SquarePlus,
  TextSelect,
  Trash2,
} from "lucide-solid";
import type { ContextMenuData } from "./ipc";
import { postIpc } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

interface MenuItem {
  action: string;
  label: string;
  icon: any;
  disabled?: boolean;
  danger?: boolean;
  separatorBefore?: boolean;
}

function truncate(value: string, max = 24): string {
  const clean = value.replace(/\s+/g, " ").trim();
  return clean.length > max ? `${clean.slice(0, max - 1)}…` : clean;
}

function ContextMenuPopup() {
  const [data, setData] = createSignal<ContextMenuData | null>(null);
  const [selected, setSelected] = createSignal(0);
  let menuEl: HTMLDivElement | undefined;

  createPopupShell({
    closeMessage: { type: "context_menu_close" },
    registerIncognito: true,
    closeOnBlur: true,
  });

  const items = createMemo<MenuItem[]>(() => {
    const d = data();
    if (!d) return [];
    const list: MenuItem[] = [];
    const selection = d.selection_text.trim();
    list.push({
      action: "back",
      label: "Back",
      icon: ArrowLeft,
      disabled: !d.can_go_back,
    });
    list.push({
      action: "forward",
      label: "Forward",
      icon: ArrowRight,
      disabled: !d.can_go_forward,
    });
    list.push({ action: "reload", label: "Reload", icon: RotateCw });

    if (selection) {
      list.push({
        action: "search",
        label: `Search "${truncate(selection)}" with ${d.engine_name}`,
        icon: Search,
        separatorBefore: true,
      });
    }
    if (selection || d.is_editable) {
      list.push({
        action: "copy",
        label: "Copy",
        icon: Copy,
        disabled: !selection,
        separatorBefore: !selection,
      });
    }
    if (d.is_editable) {
      list.push({
        action: "cut",
        label: "Cut",
        icon: Scissors,
        disabled: !selection,
      });
      list.push({ action: "paste", label: "Paste", icon: ClipboardPaste });
      list.push({ action: "select_all", label: "Select all", icon: TextSelect });
    }
    if (d.link_url) {
      list.push({
        action: "open_link_new_tab",
        label: "Open link in new tab",
        icon: ExternalLink,
        separatorBefore: true,
      });
      list.push({
        action: "open_link_new_window",
        label: "Open link in new window",
        icon: SquarePlus,
      });
      list.push({ action: "copy_link", label: "Copy link address", icon: Link2 });
    }
    if (d.image_url) {
      list.push({
        action: "open_image_new_tab",
        label: "Open image in new tab",
        icon: ImageIcon,
        separatorBefore: !d.link_url,
      });
      list.push({ action: "copy_image", label: "Copy image address", icon: Link2 });
      list.push({ action: "save_image", label: "Save image as…", icon: Save });
    }
    return list;
  });

  const enabledIndexes = () =>
    items()
      .map((item, index) => (item.disabled ? -1 : index))
      .filter((i) => i >= 0);

  const moveSelection = (delta: number) => {
    const enabled = enabledIndexes();
    if (enabled.length === 0) return;
    const current = enabled.indexOf(selected());
    const next = enabled[(current + delta + enabled.length) % enabled.length];
    setSelected(next);
  };

  const run = (item: MenuItem | undefined) => {
    if (!item || item.disabled) return;
    postIpc({ type: "context_menu_action", action: item.action });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      moveSelection(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      moveSelection(-1);
    } else if (e.key === "Home") {
      e.preventDefault();
      const enabled = enabledIndexes();
      if (enabled.length) setSelected(enabled[0]);
    } else if (e.key === "End") {
      e.preventDefault();
      const enabled = enabledIndexes();
      if (enabled.length) setSelected(enabled[enabled.length - 1]);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      run(items()[selected()]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      postIpc({ type: "context_menu_close" });
    }
  };

  onMount(() => {
    window.__gbrowseSetContextMenu = (next) => {
      if (!next) return;
      setData(next);
      setSelected(0);
      const first = next.can_go_back
        ? 0
        : next.can_go_forward
          ? 1
          : 2;
      setSelected(first);
      if (next.incognito) document.documentElement.dataset.incognito = "true";
      else if (!window.__gbrowseInitialIncognito) delete document.documentElement.dataset.incognito;
      window.addEventListener("keydown", onKeyDown);
      queueMicrotask(() => {
        const enabled = enabledIndexes();
        if (enabled.length && !enabled.includes(selected())) setSelected(enabled[0]);
        menuEl?.focus();
        reportHeight();
      });
    };
    const onResize = () => reportHeight();
    window.addEventListener("resize", onResize);
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onResize);
    });
  });

  createEffect(() => {
    items();
    data();
    requestAnimationFrame(reportHeight);
  });

  function reportHeight() {
    requestAnimationFrame(() => {
      const height = menuEl?.getBoundingClientRect().height ?? 200;
      postIpc({ type: "context_menu_resize", height: Math.ceil(height) + 4 });
    });
  }

  return (
    <Show when={data()}>
      {(d) => (
        <div
          ref={menuEl}
          tabIndex={-1}
          class="popup-surface flex w-full flex-col overflow-hidden rounded-[10px] border border-border bg-bg-panel py-1 text-text outline-none shadow-2xl"
          role="menu"
          aria-label="Page context menu"
          data-context-menu="true"
          onContextMenu={(e) => e.preventDefault()}
        >
          <For each={items()}>
            {(item, idx) => (
              <>
                <Show when={item.separatorBefore && idx() > 0}>
                  <div class="mx-2 my-1 h-px bg-border-soft" role="separator" />
                </Show>
                <button
                  type="button"
                  role="menuitem"
                  data-context-action={item.action}
                  disabled={item.disabled}
                  class="mx-1 flex h-8 w-[calc(100%-8px)] shrink-0 cursor-pointer items-center gap-2.5 rounded-md border-none px-2.5 text-left text-[12px] font-medium transition-colors disabled:cursor-default disabled:opacity-40"
                  classList={{
                    "bg-bg-hover text-text-strong": selected() === idx() && !item.disabled,
                    "text-text": selected() !== idx(),
                  }}
                  onMouseEnter={() => {
                    if (!item.disabled) setSelected(idx());
                  }}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => run(item)}
                >
                  <item.icon size={14} stroke-width={2} class="shrink-0 text-text-muted" />
                  <span class="truncate">{item.label}</span>
                </button>
              </>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <ContextMenuPopup />, root);
}
