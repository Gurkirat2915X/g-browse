import { For, Show, createSignal, onMount } from "solid-js";
import { Bookmark, Download, FolderOpen, History, RefreshCw, Shield, Settings, Trash2 } from "lucide-solid";
import { Logo } from "./components/Logo";
import { postIpc, type SettingsData, type UpdateState } from "./ipc";

type Section = "settings" | "history" | "bookmarks";

export function SettingsApp() {
  const [section, setSection] = createSignal<Section>("settings");
  const [data, setData] = createSignal<SettingsData>({
    version: "0.1.0",
    history: [],
    bookmarks: [],
    gblock_rules: 0,
    downloads_dir: "",
  });
  const [update, setUpdate] = createSignal<UpdateState>({ status: "idle" });

  onMount(() => {
    window.__gbrowseSetSettingsData = (payload) => {
      if (payload) setData(payload);
    };
    window.__gbrowseSetUpdateState = (state) => {
      if (state) setUpdate(state);
    };
    postIpc({ type: "request_settings_data" });
  });

  return (
    <div class="settings-layout">
      <aside class="settings-sidebar">
        <div class="settings-brand">
          <Logo />
          <span>G-browse</span>
        </div>

        <button
          type="button"
          classList={{ "nav-item": true, active: section() === "settings" }}
          onClick={() => setSection("settings")}
        >
          <Settings size={15} stroke-width={2} />
          Settings
        </button>
        <button
          type="button"
          classList={{ "nav-item": true, active: section() === "history" }}
          onClick={() => setSection("history")}
        >
          <History size={15} stroke-width={2} />
          History
        </button>
        <button
          type="button"
          classList={{ "nav-item": true, active: section() === "bookmarks" }}
          onClick={() => setSection("bookmarks")}
        >
          <Bookmark size={15} stroke-width={2} />
          Bookmarks
        </button>
      </aside>

      <main class="settings-main">
        <Show when={section() === "settings"}>
          <div class="page-head">
            <h1 class="page-title">Settings</h1>
          </div>

          <div class="card">
            <div class="row">
              <div class="row-info">
                <span class="row-title">G-browse v{data().version || "0.1.0"}</span>
                <span class="row-sub">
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
                    class="btn"
                    disabled={update().status === "checking" || update().status === "installing"}
                    onClick={() => {
                      setUpdate({ status: "checking" });
                      postIpc({ type: "check_updates" });
                    }}
                  >
                    <RefreshCw size={14} stroke-width={2} />
                    Check updates
                  </button>
                }
              >
                <button
                  type="button"
                  class="btn"
                  onClick={() => {
                    setUpdate({ status: "installing", tag: update().tag });
                    postIpc({ type: "install_update" });
                  }}
                >
                  <Download size={14} stroke-width={2} />
                  Update now
                </button>
              </Show>
            </div>

            <div class="row">
              <div class="row-info">
                <span class="row-title">Theme</span>
                <span class="row-sub">Follows Windows system Light / Dark mode automatically</span>
              </div>
              <span class="row-sub">System</span>
            </div>

            <div class="row">
              <div class="row-info">
                <span class="row-title">G-block Shield</span>
                <span class="row-sub">{data().gblock_rules} active blocking rules loaded</span>
              </div>
              <button
                type="button"
                class="btn"
                onClick={() => postIpc({ type: "open_filters" })}
              >
                <Shield size={14} stroke-width={2} />
                Edit filters
              </button>
            </div>

            <div class="row">
              <div class="row-info">
                <span class="row-title">Downloads</span>
                <span class="row-sub">{data().downloads_dir || "Default Downloads folder"}</span>
              </div>
              <button
                type="button"
                class="btn"
                onClick={() => postIpc({ type: "open_downloads_folder" })}
              >
                <FolderOpen size={14} stroke-width={2} />
                Open folder
              </button>
            </div>

            <div class="row">
              <div class="row-info">
                <span class="row-title">Tab Hibernation</span>
                <span class="row-sub">Silent inactive tabs unload after 30 minutes to save RAM</span>
              </div>
              <span class="row-sub">On</span>
            </div>
          </div>
        </Show>

        <Show when={section() === "history"}>
          <div class="page-head">
            <h1 class="page-title">History</h1>
            <button
              type="button"
              class="btn danger"
              onClick={() => postIpc({ type: "clear_history" })}
            >
              <Trash2 size={14} stroke-width={2} />
              Clear history
            </button>
          </div>

          <div class="card">
            <Show
              when={data().history.length > 0}
              fallback={<div class="empty">No browsing history yet</div>}
            >
              <For each={data().history}>
                {(item) => (
                  <div class="row">
                    <a class="row-link" href={item.url}>
                      <div class="row-title">{item.title || item.url}</div>
                      <div class="row-sub">{item.url}</div>
                    </a>
                    <span class="row-sub">{item.visits}×</span>
                  </div>
                )}
              </For>
            </Show>
          </div>
        </Show>

        <Show when={section() === "bookmarks"}>
          <div class="page-head">
            <h1 class="page-title">Bookmarks</h1>
          </div>

          <div class="card">
            <Show
              when={data().bookmarks.length > 0}
              fallback={<div class="empty">No bookmarks saved yet — click ★ in the URL bar</div>}
            >
              <For each={data().bookmarks}>
                {(item) => (
                  <div class="row">
                    <a class="row-link" href={item.url}>
                      <div class="row-title">{item.title || item.url}</div>
                      <div class="row-sub">{item.url}</div>
                    </a>
                    <button
                      type="button"
                      class="btn danger"
                      onClick={() => postIpc({ type: "remove_bookmark", url: item.url })}
                    >
                      <Trash2 size={14} stroke-width={2} />
                      Remove
                    </button>
                  </div>
                )}
              </For>
            </Show>
          </div>
        </Show>
      </main>
    </div>
  );
}
