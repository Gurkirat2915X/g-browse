import { For, Show, createEffect, createMemo, createSignal, onMount } from "solid-js";
import type { Accessor, JSX, Setter } from "solid-js";
import {
  ArrowDownUp,
  Bookmark,
  Check,
  ChevronLeft,
  ChevronRight,
  Download,
  EyeOff,
  Fingerprint,
  FolderOpen,
  Globe,
  History,
  Lock,
  PanelLeft,
  RefreshCw,
  Search,
  Settings,
  Shield,
  Sparkles,
  Trash2,
  X,
} from "lucide-solid";
import { GShieldSettings } from "./components/GShieldSettings";
import { Logo } from "./components/Logo";
import { PermissionsSettings } from "./components/PermissionsSettings";
import { SearchSettings } from "./components/SearchSettings";
import { WhatsNewPage } from "./components/WhatsNewPage";
import {
  postIpc,
  type BookmarkItem,
  type GShieldState,
  type HistoryItem,
  type SettingsData,
  type UpdateState,
  type WhatsNewState,
} from "./ipc";

type Section =
  | "settings"
  | "appearance"
  | "search"
  | "gshield"
  | "permissions"
  | "privacy"
  | "history"
  | "bookmarks"
  | "whatsnew";
const PAGE_SIZE = 20;
const FALLBACK_VERSION = "0.2.2";

const btnClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:enabled:bg-bg-hover disabled:cursor-default disabled:opacity-45";
const btnDangerClass = `${btnClass} hover:enabled:border-red-500/35 hover:enabled:bg-red-500/15 hover:enabled:text-red-500`;

function formatVisited(tsSecs: number): string {
  if (!tsSecs) return "";
  const nowSecs = Math.floor(Date.now() / 1000);
  const diff = Math.max(0, nowSecs - tsSecs);
  if (diff < 60) return "Just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  const d = new Date(tsSecs * 1000);
  return d.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

interface PagedListProps<T> {
  heading: string;
  headerAction?: JSX.Element;
  searchPlaceholder: string;
  emptyFilteredText: string;
  emptyText: string;
  items: Accessor<T[]>;
  pageSize?: number;
  query: Accessor<string>;
  setQuery: Setter<string>;
  descending: Accessor<boolean>;
  setDescending: Setter<boolean>;
  page: Accessor<number>;
  setPage: Setter<number>;
  onRemove: (item: T) => void;
  row: (item: T, remove: () => void) => JSX.Element;
}

function PagedList<T>(props: PagedListProps<T>) {
  const size = () => props.pageSize ?? PAGE_SIZE;
  const totalPages = createMemo(() =>
    Math.max(1, Math.ceil(props.items().length / size()))
  );
  const pagedItems = createMemo(() => {
    const page = Math.min(props.page(), totalPages());
    const start = (page - 1) * size();
    return props.items().slice(start, start + size());
  });

  return (
    <>
      <div class="flex items-center justify-between gap-3">
        <h1 class="text-[22px] font-bold text-text-strong">{props.heading}</h1>
        {props.headerAction}
      </div>

      <div class="flex items-center gap-2.5">
        <div class="flex h-[34px] flex-1 items-center gap-2 rounded-lg border border-border-input bg-bg-input px-3 text-text-dim focus-within:border-accent">
          <Search size={14} stroke-width={2} />
          <input
            type="text"
            class="flex-1 bg-transparent text-[13px] text-text outline-none"
            value={props.query()}
            placeholder={props.searchPlaceholder}
            onInput={(e) => {
              props.setQuery(e.currentTarget.value);
              props.setPage(1);
            }}
          />
        </div>
        <button
          type="button"
          class={btnClass}
          onClick={() => {
            props.setDescending((v) => !v);
            props.setPage(1);
          }}
        >
          <ArrowDownUp size={14} stroke-width={2} />
          {props.descending() ? "Newest first" : "Oldest first"}
        </button>
      </div>

      <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
        <Show
          when={pagedItems().length > 0}
          fallback={
            <div class="px-4 py-8 text-center text-[13px] text-text-dim">
              {props.query().trim() ? props.emptyFilteredText : props.emptyText}
            </div>
          }
        >
          <For each={pagedItems()}>
            {(item) => props.row(item, () => props.onRemove(item))}
          </For>
        </Show>
      </div>

      <Show when={props.items().length > size()}>
        <div class="flex items-center justify-between px-0.5 pt-0.5 text-xs text-text-muted">
          <span>
            Showing {(Math.min(props.page(), totalPages()) - 1) * size() + 1}–
            {Math.min(
              Math.min(props.page(), totalPages()) * size(),
              props.items().length
            )}{" "}
            of {props.items().length}
          </span>
          <div class="flex items-center gap-2">
            <button
              type="button"
              class={btnClass}
              disabled={props.page() <= 1}
              onClick={() => props.setPage((p) => Math.max(1, p - 1))}
            >
              <ChevronLeft size={14} stroke-width={2} />
              Prev
            </button>
            <span>
              Page {Math.min(props.page(), totalPages())} / {totalPages()}
            </span>
            <button
              type="button"
              class={btnClass}
              disabled={props.page() >= totalPages()}
              onClick={() => props.setPage((p) => Math.min(totalPages(), p + 1))}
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

interface HistoryRowProps {
  item: HistoryItem;
  onRemove: () => void;
}

function HistoryRow(props: HistoryRowProps) {
  return (
    <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0">
      <a class="group min-w-0 flex-1 no-underline" href={props.item.url}>
        <div class="truncate text-[13px] font-semibold text-text-strong transition-colors group-hover:text-accent">
          {props.item.title || props.item.url}
        </div>
        <div class="truncate text-[11px] text-text-muted">{props.item.url}</div>
      </a>
      <div class="flex shrink-0 items-center gap-2.5">
        <span class="text-[11px] whitespace-nowrap tabular-nums text-text-dim">
          {formatVisited(props.item.last_visited)}
        </span>
        <span class="text-[11px] text-text-muted">{props.item.visits}×</span>
        <button
          type="button"
          class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim transition-colors hover:bg-red-500/15 hover:text-red-500"
          title="Delete entry"
          onClick={props.onRemove}
        >
          <Trash2 size={14} stroke-width={2} />
        </button>
      </div>
    </div>
  );
}

interface BookmarkRowProps {
  item: BookmarkItem;
  onRemove: () => void;
}

function BookmarkRow(props: BookmarkRowProps) {
  return (
    <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0">
      <a class="group min-w-0 flex-1 no-underline" href={props.item.url}>
        <div class="truncate text-[13px] font-semibold text-text-strong transition-colors group-hover:text-accent">
          {props.item.title || props.item.url}
        </div>
        <div class="truncate text-[11px] text-text-muted">{props.item.url}</div>
      </a>
      <div class="flex shrink-0 items-center gap-2.5">
        <span class="text-[11px] whitespace-nowrap tabular-nums text-text-dim">
          {formatVisited(props.item.created_at)}
        </span>
        <button type="button" class={btnDangerClass} onClick={props.onRemove}>
          <Trash2 size={14} stroke-width={2} />
          Remove
        </button>
      </div>
    </div>
  );
}

export function SettingsApp() {
  const [section, setSection] = createSignal<Section>("settings");
  const [data, setData] = createSignal<SettingsData>({
    version: FALLBACK_VERSION,
    gshield_enabled: true,
    history: [],
    bookmarks: [],
    permissions: [],
    gshield_rules: 0,
    downloads_dir: "",
    search_suggestions: false,
    vertical_tabs: false,
    vertical_tabs_auto_collapse: true,
  });
  const incognito = () => document.documentElement.dataset.incognito === "true";
  const toggleSearchSuggestions = () => {
    if (incognito()) return;
    const enabled = !(data().search_suggestions ?? false);
    setData((prev) => ({ ...prev, search_suggestions: enabled }));
    postIpc({ type: "set_search_suggestions", enabled });
  };
  const toggleVerticalTabs = () => {
    const enabled = !(data().vertical_tabs ?? false);
    setData((prev) => ({ ...prev, vertical_tabs: enabled }));
    postIpc({ type: "set_vertical_tabs", enabled });
  };
  const toggleVerticalTabsAutoCollapse = () => {
    if (!(data().vertical_tabs ?? false)) return;
    const enabled = !(data().vertical_tabs_auto_collapse ?? true);
    setData((prev) => ({ ...prev, vertical_tabs_auto_collapse: enabled }));
    postIpc({ type: "set_vertical_tabs_auto_collapse", enabled });
  };

  const setAppearanceMode = (mode: "system" | "light" | "dark") => {
    setData((prev) => ({
      ...prev,
      appearance: prev.appearance ? { ...prev.appearance, mode } : prev.appearance,
    }));
    postIpc({ type: "set_appearance_mode", mode });
  };

  const setColorTheme = (skin: string) => {
    setData((prev) => ({
      ...prev,
      appearance: prev.appearance ? { ...prev.appearance, skin } : prev.appearance,
    }));
    postIpc({ type: "set_color_theme", skin });
  };

  const setFingerprintMode = (mode: "off" | "standard" | "strict") => {
    setData((prev) => ({
      ...prev,
      fingerprint: { mode, exceptions: prev.fingerprint?.exceptions ?? [] },
    }));
    postIpc({ type: "set_fingerprint_mode", mode });
  };

  const [dnsMode, setDnsMode] = createSignal<"system" | "secure">("system");
  const [dnsProvider, setDnsProvider] = createSignal("cloudflare");
  const [dnsCustomUrl, setDnsCustomUrl] = createSignal("");
  const [dnsFallback, setDnsFallback] = createSignal(false);
  const [dnsError, setDnsError] = createSignal<string | null>(null);
  const [dnsSaved, setDnsSaved] = createSignal(false);
  createEffect(() => {
    const d = data().dns;
    if (!d) return;
    setDnsMode(d.mode);
    setDnsProvider(d.provider);
    setDnsCustomUrl(d.custom_url || "");
    setDnsFallback(Boolean(d.fallback));
  });
  const saveDns = () => {
    setDnsError(null);
    setDnsSaved(false);
    if (
      dnsMode() === "secure" &&
      dnsProvider() === "custom" &&
      !/^https:\/\//i.test(dnsCustomUrl().trim())
    ) {
      setDnsError("Custom DoH URL must use HTTPS");
      return;
    }
    postIpc({
      type: "set_dns_settings",
      mode: dnsMode(),
      provider: dnsProvider(),
      custom_url: dnsCustomUrl().trim(),
      fallback: dnsFallback(),
    });
    setDnsSaved(true);
  };

  const [clearOpen, setClearOpen] = createSignal(false);
  const [clearRange, setClearRange] = createSignal(3600);
  const [clearHistory, setClearHistory] = createSignal(true);
  const [clearCookies, setClearCookies] = createSignal(true);
  const [clearCache, setClearCache] = createSignal(true);
  const [clearDownloads, setClearDownloads] = createSignal(true);
  const [clearPermissions, setClearPermissions] = createSignal(false);
  const [clearBusy, setClearBusy] = createSignal(false);
  const [clearResult, setClearResult] = createSignal<any | null>(null);
  const submitClearData = () => {
    setClearBusy(true);
    setClearResult(null);
    postIpc({
      type: "clear_browsing_data",
      range_secs: clearRange(),
      history: clearHistory(),
      cookies: clearCookies(),
      cache: clearCache(),
      downloads: clearDownloads(),
      permissions: clearPermissions(),
    });
  };
  const [update, setUpdate] = createSignal<UpdateState>({ status: "idle" });
  const [gshieldState, setGShieldState] = createSignal<GShieldState | null>(null);
  const [whatsNew, setWhatsNew] = createSignal<WhatsNewState | null>(null);
  let updateTimer: ReturnType<typeof setTimeout> | undefined;
  let autoOpenedWhatsNew = false;

  const [historyQuery, setHistoryQuery] = createSignal("");
  const [newestFirst, setNewestFirst] = createSignal(true);
  const [historyPage, setHistoryPage] = createSignal(1);

  const [bookmarkQuery, setBookmarkQuery] = createSignal("");
  const [bookmarksNewestFirst, setBookmarksNewestFirst] = createSignal(true);
  const [bookmarkPage, setBookmarkPage] = createSignal(1);

  const filteredHistory = createMemo(() => {
    const q = historyQuery().trim().toLowerCase();
    const list = q
      ? data().history.filter(
          (item) =>
            item.title.toLowerCase().includes(q) || item.url.toLowerCase().includes(q)
        )
      : [...data().history];
    list.sort((a, b) =>
      newestFirst() ? b.last_visited - a.last_visited : a.last_visited - b.last_visited
    );
    return list;
  });

  const filteredBookmarks = createMemo(() => {
    const q = bookmarkQuery().trim().toLowerCase();
    const list = q
      ? data().bookmarks.filter(
          (item) =>
            item.title.toLowerCase().includes(q) || item.url.toLowerCase().includes(q)
        )
      : [...data().bookmarks];
    list.sort((a, b) =>
      bookmarksNewestFirst() ? b.created_at - a.created_at : a.created_at - b.created_at
    );
    return list;
  });

  onMount(() => {
    window.__gbrowseSetSettingsData = (payload) => {
      if (payload) setData(payload);
    };
    window.__gbrowseSetGShieldState = (state) => {
      if (state) setGShieldState(state);
    };
    window.__gbrowseSetWhatsNew = (state) => {
      if (!state) return;
      setWhatsNew(state);
      if (state.is_new && !autoOpenedWhatsNew) {
        autoOpenedWhatsNew = true;
        setSection("whatsnew");
      }
    };
    window.__gbrowseSetUpdateState = (state) => {
      clearTimeout(updateTimer);
      if (state) setUpdate(state);
    };
    window.__gbrowseSetSettingsSection = (next) => {
      if (
        next === "settings" ||
        next === "appearance" ||
        next === "search" ||
        next === "gshield" ||
        next === "permissions" ||
        next === "privacy" ||
        next === "history" ||
        next === "bookmarks" ||
        next === "whatsnew"
      ) {
        setSection(next);
      }
    };
    window.__gbrowseOpenClearData = () => {
      setSection("privacy");
      setClearOpen(true);
    };
    window.__gbrowseClearDataResult = (result) => {
      setClearBusy(false);
      setClearResult(result);
    };
    window.__gbrowseDnsResult = (result) => {
      if (!result?.ok) {
        setDnsError(result?.error || "Could not save DNS settings");
        setDnsSaved(false);
      } else {
        setDnsError(null);
        setDnsSaved(true);
      }
    };
    postIpc({ type: "request_settings_data" });
    postIpc({ type: "request_whats_new" });
  });

  const navBtnClass = (active: boolean) =>
    `flex cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] transition-colors ${
      active
        ? "bg-bg-nav font-semibold text-accent"
        : "bg-transparent font-medium text-text-muted hover:bg-bg-hover hover:text-text-strong"
    }`;

  return (
    <div class="flex min-h-screen bg-bg-base text-text">
      <aside class="flex w-[220px] shrink-0 flex-col gap-1.5 border-r border-border bg-bg-strip px-3 py-5">
        <div class="flex items-center gap-2.5 px-2 pb-4 text-base font-bold text-text-strong [&_svg]:h-7 [&_svg]:w-7">
          <Logo />
          <span>G-browse</span>
        </div>

        <button type="button" class={navBtnClass(section() === "settings")} onClick={() => setSection("settings")}>
          <Settings size={15} stroke-width={2} />
          Settings
        </button>
        <button type="button" class={navBtnClass(section() === "appearance")} onClick={() => setSection("appearance")}>
          <PanelLeft size={15} stroke-width={2} />
          Appearance
        </button>
        <button type="button" class={navBtnClass(section() === "search")} onClick={() => setSection("search")}>
          <Search size={15} stroke-width={2} />
          Search
        </button>
        <button type="button" class={navBtnClass(section() === "gshield")} onClick={() => setSection("gshield")}>
          <Shield size={15} stroke-width={2} />
          G-Shield
        </button>
        <button type="button" class={navBtnClass(section() === "permissions")} onClick={() => setSection("permissions")}>
          <Lock size={15} stroke-width={2} />
          Permissions
        </button>
        <button type="button" class={navBtnClass(section() === "privacy")} onClick={() => setSection("privacy")}>
          <EyeOff size={15} stroke-width={2} />
          Privacy
        </button>
        <button type="button" class={navBtnClass(section() === "history")} onClick={() => setSection("history")}>
          <History size={15} stroke-width={2} />
          History
        </button>
        <button type="button" class={navBtnClass(section() === "bookmarks")} onClick={() => setSection("bookmarks")}>
          <Bookmark size={15} stroke-width={2} />
          Bookmarks
        </button>
        <button type="button" class={navBtnClass(section() === "whatsnew")} onClick={() => setSection("whatsnew")}>
          <Sparkles size={15} stroke-width={2} />
          <span class="flex-1 text-left">What's New</span>
          <Show when={whatsNew()?.is_new}>
            <span class="h-2 w-2 rounded-full bg-accent" title="New in this version" />
          </Show>
        </button>
      </aside>

      <main class="flex min-w-0 flex-1 justify-center px-9 py-7">
        <div class="settings-content flex w-full max-w-[820px] flex-col gap-[18px]">
        <Show when={section() === "settings"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">Settings</h1>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="truncate text-[13px] font-semibold text-text-strong">
                  G-browse v{data().version || FALLBACK_VERSION}
                </span>
                <span class="truncate text-[11px] text-text-muted">
                  {update().status === "checking"
                    ? "Checking GitHub Releases..."
                    : update().status === "up_to_date"
                      ? "You're up to date!"
                      : update().status === "downloading"
                        ? `Downloading ${update().tag || "update"} in background...`
                        : update().status === "ready"
                          ? `Update ready (${update().tag}) — will apply automatically on close`
                          : update().status === "error"
                            ? update().message || "Update check failed"
                            : "Checks for updates once a day in the background"}
                </span>
              </div>
              <Show
                when={update().status === "ready"}
                fallback={
                  <button
                    type="button"
                    class={btnClass}
                    disabled={update().status === "checking" || update().status === "downloading"}
                    onClick={() => {
                      clearTimeout(updateTimer);
                      setUpdate({ status: "checking" });
                      postIpc({ type: "check_updates" });
                      updateTimer = setTimeout(() => {
                        if (update().status === "checking") {
                          setUpdate({ status: "error", message: "Update check timed out" });
                        }
                      }, 15000);
                    }}
                  >
                    <RefreshCw size={14} stroke-width={2} />
                    Check updates
                  </button>
                }
              >
                <button
                  type="button"
                  class={btnClass}
                  onClick={() => postIpc({ type: "restart_to_update" })}
                >
                  <Download size={14} stroke-width={2} />
                  Restart to update
                </button>
              </Show>
            </div>

            <div
              class="flex flex-col gap-3 border-b border-border-soft px-4 py-3.5"
              data-download-settings="true"
            >
              <div class="flex items-center justify-between gap-3">
                <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span class="text-[13px] font-semibold text-text-strong">Downloads</span>
                  <span class="text-[11px] text-text-muted">
                    Ask for a location each time, or save automatically into a default folder.
                  </span>
                </div>
                <button
                  type="button"
                  class={btnClass}
                  onClick={() => postIpc({ type: "open_downloads_folder" })}
                >
                  <FolderOpen size={14} stroke-width={2} />
                  Open folder
                </button>
              </div>

              <div
                class="grid grid-cols-2 gap-2"
                role="group"
                aria-label="Download location behavior"
              >
                <For each={[
                  {
                    id: "ask" as const,
                    label: "Ask every time",
                    desc: "Show the Save As dialog for every download",
                  },
                  {
                    id: "folder" as const,
                    label: "Save to default folder",
                    desc: "Skip Save As and save directly here",
                  },
                ]}>
                  {(option) => {
                    const active = () => (data().downloads?.mode ?? "ask") === option.id;
                    return (
                      <button
                        type="button"
                        data-download-mode={option.id}
                        aria-pressed={active() ? "true" : "false"}
                        class="flex cursor-pointer flex-col items-start gap-0.5 rounded-lg border px-3 py-2 text-left transition-colors"
                        classList={{
                          "border-accent bg-accent/10 text-accent": active(),
                          "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                            !active(),
                        }}
                        onClick={() => {
                          setData((prev) => ({
                            ...prev,
                            downloads: prev.downloads
                              ? { ...prev.downloads, mode: option.id }
                              : prev.downloads,
                          }));
                          postIpc({ type: "set_download_mode", mode: option.id });
                        }}
                      >
                        <span class="flex items-center gap-1.5 text-[12px] font-semibold">
                          <Show when={active()}>
                            <Check size={13} stroke-width={2.6} />
                          </Show>
                          {option.label}
                        </span>
                        <span class="text-[10px] font-normal text-text-dim">{option.desc}</span>
                      </button>
                    );
                  }}
                </For>
              </div>

              <div class="flex flex-col gap-2 rounded-xl border border-border-soft bg-bg-input px-3 py-2.5">
                <div class="flex items-start justify-between gap-2">
                  <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <div class="flex items-center gap-2">
                      <span class="text-[11.5px] font-semibold text-text-strong">
                        Default folder
                      </span>
                      <span
                        class="rounded-full px-1.5 py-0.5 text-[9px] font-semibold tracking-wide uppercase"
                        classList={{
                          "bg-accent/15 text-accent": data().downloads?.custom,
                          "bg-bg-hover text-text-muted": !data().downloads?.custom,
                        }}
                      >
                        {data().downloads?.custom ? "Custom" : "System Downloads"}
                      </span>
                    </div>
                    <span
                      class="truncate text-[11px] text-text-muted"
                      title={data().downloads?.folder || data().downloads_dir}
                      data-download-folder-path="true"
                    >
                      {data().downloads?.folder || data().downloads_dir || "Default Downloads folder"}
                    </span>
                  </div>
                  <div class="flex shrink-0 flex-wrap justify-end gap-1.5">
                    <button
                      type="button"
                      data-choose-download-folder="true"
                      class={btnClass}
                      onClick={() => postIpc({ type: "choose_download_folder" })}
                    >
                      Change folder...
                    </button>
                    <Show when={data().downloads?.custom}>
                      <button
                        type="button"
                        data-reset-download-folder="true"
                        class={btnClass}
                        onClick={() => {
                          setData((prev) => ({
                            ...prev,
                            downloads: prev.downloads
                              ? {
                                  ...prev.downloads,
                                  custom: false,
                                  folder: prev.downloads.system_default,
                                }
                              : prev.downloads,
                          }));
                          postIpc({ type: "reset_download_folder" });
                        }}
                      >
                        Reset
                      </button>
                    </Show>
                  </div>
                </div>
                <span class="text-[10px] leading-relaxed text-text-dim">
                  {data().downloads?.mode === "folder"
                    ? "Downloads save here automatically. Existing filenames are not overwritten; they get (1), (2), and so on."
                    : "Save As starts in this folder. Switch to Save to default folder to skip the dialog."}
                </span>
              </div>
            </div>

            <div class="flex items-center justify-between gap-3 px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Tab Hibernation</span>
                <span class="text-[11px] text-text-muted">
                  Silent inactive tabs unload after 30 minutes to save RAM
                </span>
              </div>
              <span class="text-[11px] text-text-muted">On</span>
            </div>
          </div>
        </Show>

        <Show when={section() === "appearance"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">Appearance</h1>
          </div>
          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex flex-col gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex items-center justify-between gap-3">
                <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span class="text-[13px] font-semibold text-text-strong">Theme</span>
                  <span class="text-[11px] text-text-muted">
                    System follows Windows Light / Dark mode automatically
                  </span>
                </div>
              </div>
              <div class="grid grid-cols-3 gap-2" role="group" aria-label="Theme mode">
                <For each={data().appearance?.modes ?? [
                  { id: "system" as const, label: "System" },
                  { id: "light" as const, label: "Light" },
                  { id: "dark" as const, label: "Dark" },
                ]}>
                  {(mode) => {
                    const active = () => (data().appearance?.mode ?? "system") === mode.id;
                    return (
                      <button
                        type="button"
                        data-theme-mode={mode.id}
                        aria-pressed={active() ? "true" : "false"}
                        class="flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-[12px] font-semibold transition-colors"
                        classList={{
                          "border-accent bg-accent/10 text-accent": active(),
                          "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                            !active(),
                        }}
                        onClick={() => setAppearanceMode(mode.id)}
                      >
                        <Show when={active()}>
                          <Check size={13} stroke-width={2.6} />
                        </Show>
                        {mode.label}
                      </button>
                    );
                  }}
                </For>
              </div>
            </div>

            <div class="flex flex-col gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Color theme</span>
                <span class="text-[11px] text-text-muted">
                  Choose a color skin. Works with System, Light, and Dark mode and applies in
                  Incognito windows too.
                </span>
              </div>
              <div class="grid grid-cols-2 gap-2 sm:grid-cols-4" role="group" aria-label="Color theme">
                <For each={data().appearance?.skins ?? []}>
                  {(skin) => {
                    const active = () => data().appearance?.skin === skin.id;
                    const swatch = () => {
                      const l = skin.light || {};
                      const d = skin.dark || {};
                      return `linear-gradient(135deg, ${l["--bg-base"] || "#f4f6f9"} 0 48%, ${l["--accent"] || "#2563eb"} 48% 50%, ${d["--bg-base"] || "#111318"} 50% 100%)`;
                    };
                    return (
                      <button
                        type="button"
                        data-color-theme={skin.id}
                        aria-pressed={active() ? "true" : "false"}
                        title={skin.label}
                        class="flex cursor-pointer flex-col items-stretch gap-1.5 rounded-xl border p-2 text-left transition-colors"
                        classList={{
                          "border-accent bg-accent/10": active(),
                          "border-border-input bg-bg-input hover:bg-bg-hover": !active(),
                        }}
                        onClick={() => setColorTheme(skin.id)}
                      >
                        <span
                          class="h-9 w-full rounded-lg border border-border-soft"
                          style={{ background: swatch() }}
                        />
                        <span class="flex items-center justify-between gap-1 px-0.5">
                          <span class="truncate text-[11.5px] font-semibold text-text-strong">
                            {skin.label}
                          </span>
                          <Show when={active()}>
                            <Check size={13} stroke-width={2.6} class="shrink-0 text-accent" />
                          </Show>
                        </span>
                      </button>
                    );
                  }}
                </For>
              </div>
            </div>

            <div class="flex items-center justify-between gap-4 border-b border-border-soft px-4 py-3.5" data-home-background-row="true">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Home background</span>
                <span class="text-[11px] text-text-muted">
                  Show a custom image behind the home page search box. PNG, JPG, WebP, GIF,
                  or BMP up to 30 MB.
                </span>
              </div>
              <div class="flex shrink-0 items-center gap-2">
                <Show when={data().appearance?.home_background}>
                  <span
                    class="flex h-11 w-16 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-border-soft bg-bg-input text-[9px] font-semibold text-text-dim"
                  >
                    <Show
                      when={data().appearance?.home_background_preview}
                      fallback="Image set"
                    >
                      <img
                        src={data().appearance!.home_background_preview!}
                        alt="Home background preview"
                        data-home-bg-preview="true"
                        class="h-full w-full object-cover"
                      />
                    </Show>
                  </span>
                </Show>
                <button
                  type="button"
                  data-choose-home-bg="true"
                  class={btnClass}
                  onClick={() => postIpc({ type: "choose_home_background" })}
                >
                  Choose image
                </button>
                <Show when={data().appearance?.home_background}>
                  <button
                    type="button"
                    data-clear-home-bg="true"
                    class={btnClass}
                    onClick={() => postIpc({ type: "clear_home_background" })}
                  >
                    Reset
                  </button>
                </Show>
              </div>
            </div>

            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Vertical tabs</span>
                <span class="text-[11px] text-text-muted">
                  Show tabs in a left sidebar instead of the top tab strip. Applies to
                  Incognito windows too.
                </span>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={data().vertical_tabs ? "true" : "false"}
                aria-label="Vertical tabs"
                title="Toggle vertical tabs sidebar"
                class="site-switch relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none p-0"
                onClick={toggleVerticalTabs}
              >
                <span
                  class="motion-switch-knob absolute top-[3px] left-[3px] h-[18px] w-[18px] rounded-full bg-white shadow"
                  style={{ "--switch-travel": "20px" }}
                />
              </button>
            </div>

            <div
              class="flex items-center justify-between gap-3 px-4 py-3.5"
              classList={{ "opacity-55": !data().vertical_tabs }}
            >
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">
                  Collapse sidebar until hovered
                </span>
                <span class="text-[11px] text-text-muted">
                  Show only site icons when the pointer is away from the sidebar; expand on
                  hover to reveal full tab titles.
                </span>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={
                  data().vertical_tabs && (data().vertical_tabs_auto_collapse ?? true)
                    ? "true"
                    : "false"
                }
                aria-label="Collapse vertical tabs until hovered"
                title={
                  data().vertical_tabs
                    ? "Toggle sidebar auto-collapse"
                    : "Enable vertical tabs first"
                }
                disabled={!data().vertical_tabs}
                class="site-switch relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none p-0 disabled:cursor-default"
                onClick={toggleVerticalTabsAutoCollapse}
              >
                <span
                  class="motion-switch-knob absolute top-[3px] left-[3px] h-[18px] w-[18px] rounded-full bg-white shadow"
                  style={{ "--switch-travel": "20px" }}
                />
              </button>
            </div>
          </div>
        </Show>

        <Show when={section() === "search"}>
          <SearchSettings data={data} setData={setData} />
        </Show>

        <Show when={section() === "gshield"}>
          <GShieldSettings state={gshieldState} />
        </Show>

        <Show when={section() === "permissions"}>
          <PermissionsSettings
            entries={data().permissions ?? []}
            onRemove={(origin, kind) => {
              setData((prev) => ({
                ...prev,
                permissions: (prev.permissions ?? []).filter(
                  (entry) => !(entry.origin === origin && entry.kind === kind)
                ),
              }));
              postIpc({ type: "remove_permission", origin, kind });
            }}
            onClear={() => {
              setData((prev) => ({ ...prev, permissions: [] }));
              postIpc({ type: "clear_permissions" });
            }}
          />
        </Show>

        <Show when={section() === "whatsnew"}>
          <WhatsNewPage state={whatsNew} />
        </Show>

        <Show when={section() === "privacy"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">Privacy</h1>
            <button
              type="button"
              data-open-clear-data="true"
              class={btnDangerClass}
              onClick={() => setClearOpen(true)}
            >
              <Trash2 size={14} stroke-width={2} />
              Clear browsing data...
            </button>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">
                  Fingerprint protection
                </span>
                <span class="text-[11px] leading-relaxed text-text-muted">
                  Blocks canvas/audio/WebGL fingerprinting, normalizes hardware & client hints,
                  and reduces WebRTC local-IP leaks. Strict may break some sites; use the lock
                  menu to allow exceptions per site. Applies in Incognito too.
                </span>
              </div>
            </div>
            <div class="grid grid-cols-3 gap-2 p-3" role="group" aria-label="Fingerprint protection mode">
              <For each={[
                { id: "off" as const, label: "Off" },
                { id: "standard" as const, label: "Standard" },
                { id: "strict" as const, label: "Strict" },
              ]}>
                {(mode) => {
                  const active = () => (data().fingerprint?.mode ?? "standard") === mode.id;
                  return (
                    <button
                      type="button"
                      data-fingerprint-mode={mode.id}
                      aria-pressed={active() ? "true" : "false"}
                      class="flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-[12px] font-semibold transition-colors"
                      classList={{
                        "border-accent bg-accent/10 text-accent": active(),
                        "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                          !active(),
                      }}
                      onClick={() => setFingerprintMode(mode.id)}
                    >
                      <Show when={active()}>
                        <Check size={13} stroke-width={2.6} />
                      </Show>
                      {mode.label}
                    </button>
                  );
                }}
              </For>
            </div>
            <Show when={(data().fingerprint?.exceptions?.length ?? 0) > 0}>
              <div class="border-t border-border-soft px-4 py-2.5 text-[11px] text-text-muted">
                Per-site exceptions:{" "}
                <span class="font-medium text-text-strong">
                  {(data().fingerprint?.exceptions ?? []).join(", ")}
                </span>
              </div>
            </Show>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex flex-col gap-3 px-4 py-3.5">
              <div class="flex items-center gap-2">
                <Globe size={15} stroke-width={2} class="text-accent" />
                <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span class="text-[13px] font-semibold text-text-strong">Secure DNS</span>
                  <span class="text-[11px] leading-relaxed text-text-muted">
                    Encrypt DNS lookups with DNS-over-HTTPS for G-browse traffic only. Does not
                    change system-wide DNS.
                  </span>
                </div>
              </div>
              <div class="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  data-dns-mode="system"
                  aria-pressed={dnsMode() === "system" ? "true" : "false"}
                  class="cursor-pointer rounded-lg border px-3 py-2 text-[12px] font-semibold transition-colors"
                  classList={{
                    "border-accent bg-accent/10 text-accent": dnsMode() === "system",
                    "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                      dnsMode() !== "system",
                  }}
                  onClick={() => setDnsMode("system")}
                >
                  System default
                </button>
                <button
                  type="button"
                  data-dns-mode="secure"
                  aria-pressed={dnsMode() === "secure" ? "true" : "false"}
                  class="cursor-pointer rounded-lg border px-3 py-2 text-[12px] font-semibold transition-colors"
                  classList={{
                    "border-accent bg-accent/10 text-accent": dnsMode() === "secure",
                    "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                      dnsMode() !== "secure",
                  }}
                  onClick={() => setDnsMode("secure")}
                >
                  Secure DNS (DoH)
                </button>
              </div>
              <Show when={dnsMode() === "secure"}>
                <div class="flex flex-col gap-2">
                  <label class="flex flex-col gap-1">
                    <span class="text-[11px] font-semibold text-text-muted">Provider</span>
                    <select
                      data-dns-provider="true"
                      class="h-8 rounded-lg border border-border-input bg-bg-input px-2.5 text-[12px] text-text outline-none focus:border-accent"
                      value={dnsProvider()}
                      onChange={(e) => setDnsProvider(e.currentTarget.value)}
                    >
                      <For each={data().dns?.providers ?? []}>
                        {(provider) => <option value={provider.id}>{provider.name}</option>}
                      </For>
                      <option value="custom">Custom DoH URL</option>
                    </select>
                  </label>
                  <Show when={dnsProvider() === "custom"}>
                    <label class="flex flex-col gap-1">
                      <span class="text-[11px] font-semibold text-text-muted">
                        Custom DoH URL (HTTPS)
                      </span>
                      <input
                        type="text"
                        data-dns-custom-url="true"
                        class="h-8 rounded-lg border border-border-input bg-bg-input px-2.5 text-[12px] text-text outline-none placeholder:text-text-dim focus:border-accent"
                        placeholder="https://dns.example/dns-query"
                        value={dnsCustomUrl()}
                        onInput={(e) => setDnsCustomUrl(e.currentTarget.value)}
                      />
                    </label>
                  </Show>
                  <label class="flex cursor-pointer items-center gap-2 text-[11.5px] text-text-muted">
                    <input
                      type="checkbox"
                      data-dns-fallback="true"
                      checked={dnsFallback()}
                      onChange={(e) => setDnsFallback(e.currentTarget.checked)}
                    />
                    Fall back to system DNS if DoH is unavailable
                  </label>
                </div>
              </Show>
              <Show when={dnsError()}>
                <span class="text-[11px] font-medium text-red-400" role="alert">
                  {dnsError()}
                </span>
              </Show>
              <div class="flex items-center justify-between gap-2">
                <Show when={data().dns?.restart_required}>
                  <span class="text-[11px] font-medium text-amber-400">
                    Restart required to apply DNS changes
                  </span>
                </Show>
                <Show when={dnsSaved() && !data().dns?.restart_required}>
                  <span class="text-[11px] font-medium text-shield-on">Saved</span>
                </Show>
                <div class="ml-auto flex items-center gap-2">
                  <Show when={data().dns?.restart_required}>
                    <button
                      type="button"
                      data-restart-app="true"
                      class={btnClass}
                      onClick={() => postIpc({ type: "restart_app" })}
                    >
                      <RefreshCw size={13} stroke-width={2} />
                      Restart G-browse
                    </button>
                  </Show>
                  <button type="button" data-save-dns="true" class={btnClass} onClick={saveDns}>
                    Save DNS
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex items-center justify-between gap-3 px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">
                  Search suggestions
                </span>
                <span class="text-[11px] leading-relaxed text-text-muted">
                  Fetch autocomplete suggestions from {data().search?.engine.name || "Google"} while
                  typing in the address bar. Off by default; local history and bookmark matches
                  always work offline.
                  {incognito() ? " Disabled in Incognito windows." : ""}
                </span>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={data().search_suggestions ? "true" : "false"}
                aria-label="Web search suggestions"
                title={
                  incognito()
                    ? "Unavailable in Incognito"
                    : "Toggle search suggestions"
                }
                disabled={incognito()}
                class="site-switch relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none p-0 disabled:cursor-default disabled:opacity-45"
                onClick={toggleSearchSuggestions}
              >
                <span
                  class="motion-switch-knob absolute top-[3px] left-[3px] h-[18px] w-[18px] rounded-full bg-white shadow"
                  style={{ "--switch-travel": "20px" }}
                />
              </button>
            </div>
          </div>
          <div class="rounded-xl border border-border bg-bg-panel px-4 py-3.5 text-[11px] leading-relaxed text-text-muted">
            When enabled, partial queries are sent to the selected search engine's autocomplete
            service. Local bookmark and history suggestions never leave your device, and web
            suggestions are never fetched in Incognito windows.
            {data().search?.engine.supports_suggestions === false
              ? ` ${data().search?.engine.name || "This engine"} does not provide autocomplete; local suggestions still work.`
              : ""}
          </div>
        </Show>

        <Show when={section() === "history"}>
          <PagedList
            heading="History"
            headerAction={
              <button
                type="button"
                class={btnDangerClass}
                onClick={() => {
                  setData((prev) => ({ ...prev, history: [] }));
                  setHistoryPage(1);
                  postIpc({ type: "clear_history" });
                }}
              >
                <Trash2 size={14} stroke-width={2} />
                Clear history
              </button>
            }
            searchPlaceholder="Search history by title or URL…"
            emptyFilteredText="No matching history entries"
            emptyText="No browsing history yet"
            items={filteredHistory}
            query={historyQuery}
            setQuery={setHistoryQuery}
            descending={newestFirst}
            setDescending={setNewestFirst}
            page={historyPage}
            setPage={setHistoryPage}
            onRemove={(item) => {
              setData((prev) => ({
                ...prev,
                history: prev.history.filter((h) => h.url !== item.url),
              }));
              postIpc({ type: "remove_history", url: item.url });
            }}
            row={(item, remove) => <HistoryRow item={item} onRemove={remove} />}
          />
        </Show>

        <Show when={section() === "bookmarks"}>
          <PagedList
            heading="Bookmarks"
            searchPlaceholder="Search bookmarks by title or URL…"
            emptyFilteredText="No matching bookmarks"
            emptyText="No bookmarks saved yet — click ★ in the URL bar"
            items={filteredBookmarks}
            query={bookmarkQuery}
            setQuery={setBookmarkQuery}
            descending={bookmarksNewestFirst}
            setDescending={setBookmarksNewestFirst}
            page={bookmarkPage}
            setPage={setBookmarkPage}
            onRemove={(item) => {
              setData((prev) => ({
                ...prev,
                bookmarks: prev.bookmarks.filter((b) => b.url !== item.url),
              }));
              postIpc({ type: "remove_bookmark", url: item.url });
            }}
            row={(item, remove) => <BookmarkRow item={item} onRemove={remove} />}
          />
        </Show>
        </div>
      </main>

      <Show when={clearOpen()}>
        <div
          class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4"
          onClick={(e) => {
            if (e.target === e.currentTarget && !clearBusy()) setClearOpen(false);
          }}
        >
          <div
            class="flex w-full max-w-[500px] flex-col overflow-hidden rounded-2xl border border-border bg-bg-panel text-text shadow-2xl"
            role="dialog"
            aria-modal="true"
            aria-label="Clear browsing data"
            data-clear-dialog="true"
          >
            <div class="flex items-start justify-between gap-3 border-b border-border-soft px-5 py-4">
              <div>
                <h2 class="text-[16px] font-bold text-text-strong">Clear browsing data</h2>
                <p class="mt-0.5 text-[11.5px] text-text-muted">
                  {incognito()
                    ? "Incognito: only this private session is affected. Normal history and settings stay untouched."
                    : "Your bookmarks, G-Shield rules, preferences, theme, and search engine are kept."}
                </p>
              </div>
              <button
                type="button"
                class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim hover:bg-bg-hover hover:text-text-strong"
                title="Close"
                aria-label="Close clear browsing data"
                disabled={clearBusy()}
                onClick={() => setClearOpen(false)}
              >
                <X size={15} stroke-width={2} />
              </button>
            </div>

            <div class="flex flex-col gap-4 px-5 py-4">
              <div class="flex flex-col gap-1.5">
                <span class="text-[11px] font-bold tracking-wide text-text-dim uppercase">
                  Time range
                </span>
                <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
                  <For each={[
                    { value: 3600, label: "Last hour" },
                    { value: 86400, label: "Last 24 hours" },
                    { value: 604800, label: "Last 7 days" },
                    { value: 0, label: "All time" },
                  ]}>
                    {(option) => (
                      <button
                        type="button"
                        data-clear-range={String(option.value)}
                        aria-pressed={clearRange() === option.value ? "true" : "false"}
                        class="cursor-pointer rounded-lg border px-2 py-2 text-[11.5px] font-semibold transition-colors"
                        classList={{
                          "border-accent bg-accent/10 text-accent": clearRange() === option.value,
                          "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                            clearRange() !== option.value,
                        }}
                        onClick={() => setClearRange(option.value)}
                      >
                        {option.label}
                      </button>
                    )}
                  </For>
                </div>
              </div>

              <div class="flex flex-col gap-1.5">
                <span class="text-[11px] font-bold tracking-wide text-text-dim uppercase">
                  Categories
                </span>
                <div class="flex flex-col overflow-hidden rounded-xl border border-border-soft bg-bg-input">
                  <label class="flex cursor-pointer items-start gap-2.5 border-b border-border-soft px-3 py-2.5">
                    <input
                      type="checkbox"
                      data-clear-category="history"
                      class="mt-0.5"
                      checked={clearHistory()}
                      onChange={(e) => setClearHistory(e.currentTarget.checked)}
                    />
                    <span>
                      <span class="block text-[12.5px] font-semibold text-text-strong">
                        Browsing history
                      </span>
                      <span class="block text-[10.5px] text-text-muted">
                        Also clears recently closed tabs when history is selected.
                      </span>
                    </span>
                  </label>
                  <label class="flex cursor-pointer items-start gap-2.5 border-b border-border-soft px-3 py-2.5">
                    <input
                      type="checkbox"
                      data-clear-category="cookies"
                      class="mt-0.5"
                      checked={clearCookies()}
                      onChange={(e) => setClearCookies(e.currentTarget.checked)}
                    />
                    <span>
                      <span class="block text-[12.5px] font-semibold text-text-strong">
                        Cookies and site data
                      </span>
                      <span class="block text-[10.5px] text-text-muted">
                        Signs you out of sites and removes local storage/IndexedDB.
                      </span>
                    </span>
                  </label>
                  <label class="flex cursor-pointer items-start gap-2.5 border-b border-border-soft px-3 py-2.5">
                    <input
                      type="checkbox"
                      data-clear-category="cache"
                      class="mt-0.5"
                      checked={clearCache()}
                      onChange={(e) => setClearCache(e.currentTarget.checked)}
                    />
                    <span>
                      <span class="block text-[12.5px] font-semibold text-text-strong">
                        Cached files and images
                      </span>
                      <span class="block text-[10.5px] text-text-muted">
                        Frees cached HTTP data; sites may load slightly slower once.
                      </span>
                    </span>
                  </label>
                  <label class="flex cursor-pointer items-start gap-2.5 border-b border-border-soft px-3 py-2.5">
                    <input
                      type="checkbox"
                      data-clear-category="downloads"
                      class="mt-0.5"
                      checked={clearDownloads()}
                      onChange={(e) => setClearDownloads(e.currentTarget.checked)}
                    />
                    <span>
                      <span class="block text-[12.5px] font-semibold text-text-strong">
                        Download history
                      </span>
                      <span class="block text-[10.5px] text-text-muted">
                        Clears the list only. Files in your Downloads folder are not deleted, and
                        active downloads are not cancelled.
                      </span>
                    </span>
                  </label>
                  <label class="flex cursor-pointer items-start gap-2.5 px-3 py-2.5">
                    <input
                      type="checkbox"
                      data-clear-category="permissions"
                      class="mt-0.5"
                      checked={clearPermissions()}
                      onChange={(e) => setClearPermissions(e.currentTarget.checked)}
                    />
                    <span>
                      <span class="block text-[12.5px] font-semibold text-text-strong">
                        Site permissions
                      </span>
                      <span class="block text-[10.5px] text-text-muted">
                        Unchecked by default, so remembered camera/mic/location decisions are
                        preserved unless you opt in.
                      </span>
                    </span>
                  </label>
                </div>
              </div>

              <Show when={clearResult()}>
                <div
                  class="rounded-lg border border-border-soft bg-bg-input px-3 py-2 text-[11.5px] text-text-muted"
                  data-clear-result="true"
                >
                  Cleared
                  <Show when={(clearResult().history ?? 0) > 0}>
                    {" "}
                    {clearResult().history} history entries
                  </Show>
                  <Show when={clearResult().cookies}>{", cookies & site data"}</Show>
                  <Show when={clearResult().cache}>{", cached files"}</Show>
                  <Show when={(clearResult().downloads ?? 0) > 0}>
                    {", "}
                    {clearResult().downloads} download entries
                  </Show>
                  <Show when={clearResult().permissions}>
                    {", site permissions"}
                  </Show>
                  .
                </div>
              </Show>
            </div>

            <div class="flex items-center justify-end gap-2 border-t border-border-soft px-5 py-3">
              <button
                type="button"
                class={btnClass}
                disabled={clearBusy()}
                onClick={() => setClearOpen(false)}
              >
                {clearResult() ? "Done" : "Cancel"}
              </button>
              <button
                type="button"
                data-confirm-clear-data="true"
                class={btnDangerClass}
                disabled={
                  clearBusy() ||
                  (!clearHistory() &&
                    !clearCookies() &&
                    !clearCache() &&
                    !clearDownloads() &&
                    !clearPermissions())
                }
                onClick={submitClearData}
              >
                <Trash2 size={13} stroke-width={2} />
                {clearBusy() ? "Clearing..." : "Clear data"}
              </button>
            </div>
          </div>
        </div>
      </Show>
    </div>
  );
}
