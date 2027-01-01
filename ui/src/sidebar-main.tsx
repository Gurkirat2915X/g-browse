import "./theme";
import { createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { Sidebar } from "./components/Sidebar";
import { postIpc, type TabItem, type TabRecord, type TabsPayload } from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

function createTabRecord(tab: TabItem): TabRecord {
  const [title, setTitle] = createSignal(tab.title);
  const [url, setUrl] = createSignal(tab.url);
  const [favicon, setFavicon] = createSignal<string | null | undefined>(tab.favicon);
  const [isLoading, setIsLoading] = createSignal(tab.is_loading);
  const [isPlayingAudio, setIsPlayingAudio] = createSignal(tab.is_playing_audio);
  const [isMuted, setIsMuted] = createSignal(tab.is_muted);
  const [lazy, setLazy] = createSignal(tab.lazy);
  return {
    id: tab.id,
    title,
    setTitle,
    url,
    favicon,
    is_loading: isLoading,
    is_playing_audio: isPlayingAudio,
    is_muted: isMuted,
    lazy,
    update(next) {
      setTitle(next.title);
      setUrl(next.url);
      setFavicon(next.favicon);
      setIsLoading(next.is_loading);
      setIsPlayingAudio(next.is_playing_audio);
      setIsMuted(next.is_muted);
      setLazy(next.lazy);
    },
  };
}

const [tabs, setTabs] = createSignal<TabRecord[]>([]);
const [activeId, setActiveId] = createSignal(0);
const [incognito, setIncognito] = createSignal(false);
const tabRecords = new Map<number, TabRecord>();

window.__gbrowseSetTabs = (payload) => {
  if (!payload || !Array.isArray(payload.tabs)) return;
  const ordered: TabRecord[] = [];
  for (const tab of payload.tabs) {
    let record = tabRecords.get(tab.id);
    if (!record) {
      record = createTabRecord(tab);
      tabRecords.set(tab.id, record);
    } else {
      record.update(tab);
    }
    ordered.push(record);
  }
  const present = new Set(payload.tabs.map((tab) => tab.id));
  for (const id of [...tabRecords.keys()]) {
    if (!present.has(id)) tabRecords.delete(id);
  }
  setTabs(ordered);
  setActiveId(payload.active_id);
};

window.__gbrowseSetTabTitle = (id, title) => {
  tabRecords.get(id)?.setTitle(title);
};

window.__gbrowseSetIncognito = (on) => {
  const enabled = Boolean(on);
  setIncognito(enabled);
  if (enabled) {
    document.documentElement.dataset.incognito = "true";
  } else {
    delete document.documentElement.dataset.incognito;
  }
};

function SidebarRoot() {
  onMount(() => {
    postIpc({ type: "request_sidebar_state" });
  });

  return (
    <Sidebar
      tabs={tabs()}
      activeId={activeId()}
      incognito={incognito()}
      onSelect={(id) => postIpc({ type: "select_tab", id })}
      onClose={(id) => postIpc({ type: "close_tab", id })}
      onToggleMute={(id) => postIpc({ type: "toggle_mute", id })}
      onReorder={(from_id, to_id) => postIpc({ type: "reorder_tab", from_id, to_id })}
      onNewTab={() => postIpc({ type: "new_tab" })}
      onDragStart={() => postIpc({ type: "win_drag" })}
      onMaximize={() => postIpc({ type: "win_maximize" })}
    />
  );
}

window.addEventListener("keydown", (e) => {
  if (!e.isTrusted) return;
  if (e.ctrlKey && e.shiftKey && !e.altKey) {
    const key = e.key.toLowerCase();
    if (key === "a") {
      e.preventDefault();
      postIpc({ type: "open_tab_search" });
    } else if (key === "delete") {
      e.preventDefault();
      postIpc({ type: "open_clear_data" });
    }
  }
});

const root = document.getElementById("root");
if (root) {
  render(() => <SidebarRoot />, root);
}
