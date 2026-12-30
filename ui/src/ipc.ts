export interface TabItem {
  id: number;
  title: string;
  url: string;
  favicon?: string | null;
  is_loading: boolean;
  is_playing_audio: boolean;
  is_muted: boolean;
  lazy: boolean;
}

export interface TabsPayload {
  active_id: number;
  tabs: TabItem[];
}

export interface SuggestionItem {
  url: string;
  title: string;
  kind: "bookmark" | "history";
}

export interface DownloadItem {
  id: number;
  filename: string;
  path: string;
  received_bytes: number;
  total_bytes: number;
  speed_bps: number;
  state: "downloading" | "completed" | "failed" | "cancelled";
}

export interface DownloadsPayload {
  active: DownloadItem[];
  recent: DownloadItem[];
}

export interface HistoryItem {
  url: string;
  title: string;
  visits: number;
  last_visited: number;
}

export interface BookmarkItem {
  url: string;
  title: string;
  created_at: number;
}

export interface SettingsData {
  version?: string;
  gblock_enabled?: boolean;
  history: HistoryItem[];
  bookmarks: BookmarkItem[];
  gblock_rules: number;
  downloads_dir: string;
}

export interface UpdateState {
  status: "idle" | "checking" | "up_to_date" | "available" | "installing" | "error";
  tag?: string;
  message?: string;
}

export interface NowPlayingData {
  is_playing: boolean;
  tab_id: number;
  title: string;
  artist: string;
  artwork: string;
  is_muted: boolean;
}

export type OutboundMessage =
  | { type: "navigate"; url: string }
  | { type: "back" }
  | { type: "forward" }
  | { type: "reload" }
  | { type: "stop" }
  | { type: "home" }
  | { type: "new_tab" }
  | { type: "close_active_tab" }
  | { type: "close_tab"; id: number }
  | { type: "select_tab"; id: number }
  | { type: "reopen_tab" }
  | { type: "next_tab" }
  | { type: "prev_tab" }
  | { type: "toggle_bookmark" }
  | { type: "toggle_gblock" }
  | { type: "gblock_popup_toggle" }
  | { type: "gblock_popup_close" }
  | { type: "downloads_popup_toggle" }
  | { type: "downloads_popup_close" }
  | { type: "island_popup_toggle" }
  | { type: "island_popup_close" }
  | { type: "island_media"; cmd: "play" | "pause" | "next" | "prev" }
  | { type: "reveal_download"; id: number }
  | { type: "cancel_download"; id: number }
  | { type: "toggle_mute"; id: number }
  | { type: "reorder_tab"; from_id: number; to_id: number }
  | { type: "zoom_in" }
  | { type: "zoom_out" }
  | { type: "zoom_reset" }
  | { type: "open_settings" }
  | { type: "open_incognito" }
  | { type: "open_downloads_folder" }
  | { type: "clear_history" }
  | { type: "remove_history"; url: string }
  | { type: "remove_bookmark"; url: string }
  | { type: "request_settings_data" }
  | { type: "check_updates" }
  | { type: "install_update" }
  | { type: "toggle_gblock_global" }
  | { type: "open_filters" }
  | { type: "suggest"; query: string }
  | { type: "find"; query: string; backwards: boolean }
  | { type: "toolbar_height"; height: number }
  | { type: "win_minimize" }
  | { type: "win_maximize" }
  | { type: "win_close" }
  | { type: "win_drag" };

declare global {
  interface Window {
    ipc?: {
      postMessage: (msg: string) => void;
    };
    __gbrowseSetTabs?: (payload: TabsPayload) => void;
    __gbrowseSetUrl?: (url: string) => void;
    __gbrowseSetLoading?: (loading: boolean) => void;
    __gbrowseSetBookmarked?: (bookmarked: boolean) => void;
    __gbrowseSetNavState?: (canGoBack: boolean, canGoForward: boolean) => void;
    __gbrowseSetIncognito?: (incognito: boolean) => void;
    __gbrowseSetSettingsData?: (data: SettingsData) => void;
    __gbrowseSetUpdateState?: (state: UpdateState) => void;
    __gbrowseSetNowPlaying?: (data: NowPlayingData) => void;
    __gbrowseSetAudioBands?: (bands: number[]) => void;
    __gbrowseFocusUrl?: () => void;
    __gbrowseOpenFind?: () => void;
    __gbrowseSetSuggestions?: (items: SuggestionItem[]) => void;
    __gbrowseDownloadStatus?: (text: string, done: boolean) => void;
    __gbrowseSetDownloads?: (payload: DownloadsPayload) => void;
    __gbrowseSetActiveDownloads?: (count: number) => void;
    __gblockUpdate?: (
      enabled: boolean,
      count: number,
      host?: string,
      rulesCount?: number
    ) => void;
  }
}

export function postIpc(msg: OutboundMessage): void {
  window.ipc?.postMessage(JSON.stringify(msg));
}
