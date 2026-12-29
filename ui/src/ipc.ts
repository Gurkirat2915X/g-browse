export interface TabItem {
  id: number;
  title: string;
  url: string;
  is_loading: boolean;
  is_playing_audio: boolean;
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
    __gbrowseFocusUrl?: () => void;
    __gbrowseOpenFind?: () => void;
    __gbrowseSetSuggestions?: (items: SuggestionItem[]) => void;
    __gbrowseDownloadStatus?: (text: string, done: boolean) => void;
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
