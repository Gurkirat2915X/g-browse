import { For, Show, createMemo, createSignal, onMount } from "solid-js";
import type { Accessor, JSX, Setter } from "solid-js";
import {
  ArrowDownUp,
  Bookmark,
  ChevronLeft,
  ChevronRight,
  Download,
  EyeOff,
  FolderOpen,
  History,
  Lock,
  PanelLeft,
  RefreshCw,
  Search,
  Settings,
  Shield,
  Sparkles,
  Trash2,
} from "lucide-solid";
import { GShieldSettings } from "./components/GShieldSettings";
import { Logo } from "./components/Logo";
import { PermissionsSettings } from "./components/PermissionsSettings";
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
  | "gshield"
  | "permissions"
  | "privacy"
  | "history"
  | "bookmarks"
  | "whatsnew";
const PAGE_SIZE = 20;
const FALLBACK_VERSION = "0.2.1";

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

            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Downloads</span>
                <span class="truncate text-[11px] text-text-muted">
                  {data().downloads_dir || "Default Downloads folder"}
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
            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">Theme</span>
                <span class="text-[11px] text-text-muted">
                  Follows Windows system Light / Dark mode automatically
                </span>
              </div>
              <span class="text-[11px] text-text-muted">System</span>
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
          </div>
          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex items-center justify-between gap-3 px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="text-[13px] font-semibold text-text-strong">
                  Search suggestions
                </span>
                <span class="text-[11px] leading-relaxed text-text-muted">
                  Fetch Google autocomplete suggestions while typing in the address bar.
                  Off by default; local history and bookmark matches always work offline.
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
                    : "Toggle Google search suggestions"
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
            When enabled, partial queries are sent to Google's autocomplete service
            (suggestqueries.google.com). Local bookmark and history suggestions never leave your
            device, and web suggestions are never fetched in Incognito windows.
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
    </div>
  );
}
