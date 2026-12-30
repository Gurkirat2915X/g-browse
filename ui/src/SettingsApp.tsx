import { For, Show, createMemo, createSignal, onMount } from "solid-js";
import {
  ArrowDownUp,
  Bookmark,
  ChevronLeft,
  ChevronRight,
  Download,
  FolderOpen,
  History,
  RefreshCw,
  Search,
  Settings,
  Trash2,
} from "lucide-solid";
import { Logo } from "./components/Logo";
import { postIpc, type SettingsData, type UpdateState } from "./ipc";

type Section = "settings" | "history" | "bookmarks";
const PAGE_SIZE = 20;
const RELEASE_API = "https://api.github.com/repos/Gurkirat2915X/g-browse/releases/latest";

function parseSemVer(raw: string): [number, number, number] | null {
  const clean = raw.trim().replace(/^[vV]/, "").split("-")[0].split("+")[0];
  const parts = clean.split(".").map((n) => Number.parseInt(n, 10));
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return null;
  return [parts[0], parts[1], parts[2]];
}

function isNewerVersion(remote: string, local: string): boolean {
  const r = parseSemVer(remote);
  const l = parseSemVer(local);
  if (!r || !l) return false;
  for (let i = 0; i < 3; i++) {
    if (r[i] !== l[i]) return r[i] > l[i];
  }
  return false;
}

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

export function SettingsApp() {
  const [section, setSection] = createSignal<Section>("settings");
  const [data, setData] = createSignal<SettingsData>({
    version: "0.1.0",
    gblock_enabled: true,
    history: [],
    bookmarks: [],
    gblock_rules: 0,
    downloads_dir: "",
  });
  const [update, setUpdate] = createSignal<UpdateState>({ status: "idle" });
  let updateDownloadUrl = "";
  let updateTimer: ReturnType<typeof setTimeout> | undefined;

  const checkForUpdates = async () => {
    clearTimeout(updateTimer);
    setUpdate({ status: "checking" });
    const controller = new AbortController();
    updateTimer = setTimeout(() => controller.abort(), 10000);
    try {
      const res = await fetch(RELEASE_API, {
        headers: { Accept: "application/vnd.github+json" },
        signal: controller.signal,
      });
      if (res.status === 404) {
        setUpdate({ status: "up_to_date" });
        return;
      }
      if (!res.ok) {
        setUpdate({ status: "error", message: `GitHub API returned HTTP ${res.status}` });
        return;
      }
      const json = await res.json();
      const tag = String(json?.tag_name || "");
      const local = data().version || "0.1.0";
      if (!tag || !isNewerVersion(tag, local)) {
        setUpdate({ status: "up_to_date" });
        return;
      }
      const assets: Array<{ name?: string; browser_download_url?: string }> = Array.isArray(
        json?.assets
      )
        ? json.assets
        : [];
      const installer = assets.find((a) =>
        (a.name || "").toLowerCase().endsWith("-setup-x64.exe")
      );
      const exe = assets.find((a) => (a.name || "").toLowerCase() === "g-browse.exe");
      updateDownloadUrl =
        installer?.browser_download_url ||
        exe?.browser_download_url ||
        String(json?.html_url || "");
      setUpdate({ status: "available", tag });
    } catch (err) {
      const aborted = err instanceof DOMException && err.name === "AbortError";
      setUpdate({
        status: "error",
        message: aborted ? "Update check timed out" : "Could not reach GitHub",
      });
    } finally {
      clearTimeout(updateTimer);
    }
  };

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

  const totalPages = createMemo(() =>
    Math.max(1, Math.ceil(filteredHistory().length / PAGE_SIZE))
  );

  const pagedHistory = createMemo(() => {
    const page = Math.min(historyPage(), totalPages());
    const start = (page - 1) * PAGE_SIZE;
    return filteredHistory().slice(start, start + PAGE_SIZE);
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

  const bookmarkTotalPages = createMemo(() =>
    Math.max(1, Math.ceil(filteredBookmarks().length / PAGE_SIZE))
  );

  const pagedBookmarks = createMemo(() => {
    const page = Math.min(bookmarkPage(), bookmarkTotalPages());
    const start = (page - 1) * PAGE_SIZE;
    return filteredBookmarks().slice(start, start + PAGE_SIZE);
  });

  onMount(() => {
    window.__gbrowseSetSettingsData = (payload) => {
      if (payload) setData(payload);
    };
    window.__gbrowseSetUpdateState = (state) => {
      clearTimeout(updateTimer);
      if (state) setUpdate(state);
    };
    postIpc({ type: "request_settings_data" });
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
        <button type="button" class={navBtnClass(section() === "history")} onClick={() => setSection("history")}>
          <History size={15} stroke-width={2} />
          History
        </button>
        <button type="button" class={navBtnClass(section() === "bookmarks")} onClick={() => setSection("bookmarks")}>
          <Bookmark size={15} stroke-width={2} />
          Bookmarks
        </button>
      </aside>

      <main class="flex max-w-[820px] flex-1 flex-col gap-[18px] px-9 py-7">
        <Show when={section() === "settings"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">Settings</h1>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5">
              <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                <span class="truncate text-[13px] font-semibold text-text-strong">
                  G-browse v{data().version || "0.1.0"}
                </span>
                <span class="truncate text-[11px] text-text-muted">
                  {update().status === "checking"
                    ? "Checking GitHub Releases..."
                    : update().status === "up_to_date"
                      ? "You're up to date!"
                      : update().status === "available"
                        ? `Update available: ${update().tag}`
                        : update().status === "installing"
                          ? "Downloading update & restarting..."
                          : update().status === "error"
                            ? update().message || "Update check failed"
                            : "Checks Gurkirat2915X/g-browse releases"}
                </span>
              </div>
              <Show
                when={update().status === "available"}
                fallback={
                  <button
                    type="button"
                    class={btnClass}
                    disabled={update().status === "checking" || update().status === "installing"}
                    onClick={checkForUpdates}
                  >
                    <RefreshCw size={14} stroke-width={2} />
                    Check updates
                  </button>
                }
              >
                <button
                  type="button"
                  class={btnClass}
                  onClick={() => {
                    if (updateDownloadUrl) {
                      setUpdate({ status: "installing", tag: update().tag });
                      window.location.href = updateDownloadUrl;
                    } else {
                      postIpc({ type: "install_update" });
                    }
                  }}
                >
                  <Download size={14} stroke-width={2} />
                  Update now
                </button>
              </Show>
            </div>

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
                <span class="text-[13px] font-semibold text-text-strong">G-block Shield</span>
                <span class="text-[11px] text-text-muted">
                  {data().gblock_enabled !== false
                    ? `Enabled · ${data().gblock_rules} active rules`
                    : "Disabled globally"}
                </span>
              </div>
              <button
                type="button"
                class="relative h-6 w-11 shrink-0 cursor-pointer rounded-full border-none transition-colors after:absolute after:top-[3px] after:h-[18px] after:w-[18px] after:rounded-full after:bg-white after:shadow after:transition-[left] after:content-['']"
                classList={{
                  "bg-shield-on after:left-[23px]": data().gblock_enabled !== false,
                  "bg-border-input after:left-[3px]": data().gblock_enabled === false,
                }}
                title="Toggle G-block Shield globally"
                onClick={() => {
                  setData((prev) => ({
                    ...prev,
                    gblock_enabled: prev.gblock_enabled === false,
                  }));
                  postIpc({ type: "toggle_gblock_global" });
                }}
              />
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

        <Show when={section() === "history"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">History</h1>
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
          </div>

          <div class="flex items-center gap-2.5">
            <div class="flex h-[34px] flex-1 items-center gap-2 rounded-lg border border-border-input bg-bg-input px-3 text-text-dim focus-within:border-accent">
              <Search size={14} stroke-width={2} />
              <input
                type="text"
                class="flex-1 bg-transparent text-[13px] text-text outline-none"
                value={historyQuery()}
                placeholder="Search history by title or URL…"
                onInput={(e) => {
                  setHistoryQuery(e.currentTarget.value);
                  setHistoryPage(1);
                }}
              />
            </div>
            <button
              type="button"
              class={btnClass}
              onClick={() => {
                setNewestFirst((v) => !v);
                setHistoryPage(1);
              }}
            >
              <ArrowDownUp size={14} stroke-width={2} />
              {newestFirst() ? "Newest first" : "Oldest first"}
            </button>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <Show
              when={pagedHistory().length > 0}
              fallback={
                <div class="px-4 py-8 text-center text-[13px] text-text-dim">
                  {historyQuery().trim()
                    ? "No matching history entries"
                    : "No browsing history yet"}
                </div>
              }
            >
              <For each={pagedHistory()}>
                {(item) => (
                  <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0">
                    <a class="group min-w-0 flex-1 no-underline" href={item.url}>
                      <div class="truncate text-[13px] font-semibold text-text-strong transition-colors group-hover:text-accent">
                        {item.title || item.url}
                      </div>
                      <div class="truncate text-[11px] text-text-muted">{item.url}</div>
                    </a>
                    <div class="flex shrink-0 items-center gap-2.5">
                      <span class="text-[11px] whitespace-nowrap tabular-nums text-text-dim">
                        {formatVisited(item.last_visited)}
                      </span>
                      <span class="text-[11px] text-text-muted">{item.visits}×</span>
                      <button
                        type="button"
                        class="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md bg-transparent text-text-dim transition-colors hover:bg-red-500/15 hover:text-red-500"
                        title="Delete entry"
                        onClick={() => {
                          setData((prev) => ({
                            ...prev,
                            history: prev.history.filter((h) => h.url !== item.url),
                          }));
                          postIpc({ type: "remove_history", url: item.url });
                        }}
                      >
                        <Trash2 size={14} stroke-width={2} />
                      </button>
                    </div>
                  </div>
                )}
              </For>
            </Show>
          </div>

          <Show when={filteredHistory().length > PAGE_SIZE}>
            <div class="flex items-center justify-between px-0.5 pt-0.5 text-xs text-text-muted">
              <span>
                Showing {(Math.min(historyPage(), totalPages()) - 1) * PAGE_SIZE + 1}–
                {Math.min(
                  Math.min(historyPage(), totalPages()) * PAGE_SIZE,
                  filteredHistory().length
                )}{" "}
                of {filteredHistory().length}
              </span>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class={btnClass}
                  disabled={historyPage() <= 1}
                  onClick={() => setHistoryPage((p) => Math.max(1, p - 1))}
                >
                  <ChevronLeft size={14} stroke-width={2} />
                  Prev
                </button>
                <span>
                  Page {Math.min(historyPage(), totalPages())} / {totalPages()}
                </span>
                <button
                  type="button"
                  class={btnClass}
                  disabled={historyPage() >= totalPages()}
                  onClick={() => setHistoryPage((p) => Math.min(totalPages(), p + 1))}
                >
                  Next
                  <ChevronRight size={14} stroke-width={2} />
                </button>
              </div>
            </div>
          </Show>
        </Show>

        <Show when={section() === "bookmarks"}>
          <div class="flex items-center justify-between gap-3">
            <h1 class="text-[22px] font-bold text-text-strong">Bookmarks</h1>
          </div>

          <div class="flex items-center gap-2.5">
            <div class="flex h-[34px] flex-1 items-center gap-2 rounded-lg border border-border-input bg-bg-input px-3 text-text-dim focus-within:border-accent">
              <Search size={14} stroke-width={2} />
              <input
                type="text"
                class="flex-1 bg-transparent text-[13px] text-text outline-none"
                value={bookmarkQuery()}
                placeholder="Search bookmarks by title or URL…"
                onInput={(e) => {
                  setBookmarkQuery(e.currentTarget.value);
                  setBookmarkPage(1);
                }}
              />
            </div>
            <button
              type="button"
              class={btnClass}
              onClick={() => {
                setBookmarksNewestFirst((v) => !v);
                setBookmarkPage(1);
              }}
            >
              <ArrowDownUp size={14} stroke-width={2} />
              {bookmarksNewestFirst() ? "Newest first" : "Oldest first"}
            </button>
          </div>

          <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
            <Show
              when={pagedBookmarks().length > 0}
              fallback={
                <div class="px-4 py-8 text-center text-[13px] text-text-dim">
                  {bookmarkQuery().trim()
                    ? "No matching bookmarks"
                    : "No bookmarks saved yet — click ★ in the URL bar"}
                </div>
              }
            >
              <For each={pagedBookmarks()}>
                {(item) => (
                  <div class="flex items-center justify-between gap-3 border-b border-border-soft px-4 py-3.5 last:border-b-0">
                    <a class="group min-w-0 flex-1 no-underline" href={item.url}>
                      <div class="truncate text-[13px] font-semibold text-text-strong transition-colors group-hover:text-accent">
                        {item.title || item.url}
                      </div>
                      <div class="truncate text-[11px] text-text-muted">{item.url}</div>
                    </a>
                    <div class="flex shrink-0 items-center gap-2.5">
                      <span class="text-[11px] whitespace-nowrap tabular-nums text-text-dim">
                        {formatVisited(item.created_at)}
                      </span>
                      <button
                        type="button"
                        class={btnDangerClass}
                        onClick={() => {
                          setData((prev) => ({
                            ...prev,
                            bookmarks: prev.bookmarks.filter((b) => b.url !== item.url),
                          }));
                          postIpc({ type: "remove_bookmark", url: item.url });
                        }}
                      >
                        <Trash2 size={14} stroke-width={2} />
                        Remove
                      </button>
                    </div>
                  </div>
                )}
              </For>
            </Show>
          </div>

          <Show when={filteredBookmarks().length > PAGE_SIZE}>
            <div class="flex items-center justify-between px-0.5 pt-0.5 text-xs text-text-muted">
              <span>
                Showing {(Math.min(bookmarkPage(), bookmarkTotalPages()) - 1) * PAGE_SIZE + 1}–
                {Math.min(
                  Math.min(bookmarkPage(), bookmarkTotalPages()) * PAGE_SIZE,
                  filteredBookmarks().length
                )}{" "}
                of {filteredBookmarks().length}
              </span>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class={btnClass}
                  disabled={bookmarkPage() <= 1}
                  onClick={() => setBookmarkPage((p) => Math.max(1, p - 1))}
                >
                  <ChevronLeft size={14} stroke-width={2} />
                  Prev
                </button>
                <span>
                  Page {Math.min(bookmarkPage(), bookmarkTotalPages())} / {bookmarkTotalPages()}
                </span>
                <button
                  type="button"
                  class={btnClass}
                  disabled={bookmarkPage() >= bookmarkTotalPages()}
                  onClick={() => setBookmarkPage((p) => Math.min(bookmarkTotalPages(), p + 1))}
                >
                  Next
                  <ChevronRight size={14} stroke-width={2} />
                </button>
              </div>
            </div>
          </Show>
        </Show>
      </main>
    </div>
  );
}
