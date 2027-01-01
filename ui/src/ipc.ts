import type { Accessor } from "solid-js";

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

/**
 * UI-side, stable-identity form of TabItem. Rust re-serializes the whole tab
 * list on every push, so the toolbar reconciles TabItems into records keyed by
 * id whose object identity survives syncs; each mutable field is exposed as a
 * Solid signal accessor so <For> reuses DOM nodes between pushes.
 */
export interface TabRecord {
  id: number;
  title: Accessor<string>;
  setTitle: (title: string) => void;
  url: Accessor<string>;
  favicon: Accessor<string | null | undefined>;
  is_loading: Accessor<boolean>;
  is_playing_audio: Accessor<boolean>;
  is_muted: Accessor<boolean>;
  lazy: Accessor<boolean>;
  update: (next: TabItem) => void;
}

export interface SuggestionItem {
  url: string;
  title: string;
  kind: "bookmark" | "history" | "web" | "search";
  visits?: number;
  last_visited?: number;
  bookmarked?: boolean;
  /** Query string represented by web/search rows. */
  query?: string;
}

export interface WebSuggestionsPayload {
  query: string;
  items: string[];
}

export interface SuggestionsViewPayload {
  items: SuggestionItem[];
  query: string;
  selected_index: number;
  opening: boolean;
  closing: boolean;
  engine_name?: string;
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

export interface PermissionEntry {
  origin: string;
  host: string;
  kind: string;
  label: string;
  decision: "allow" | "block";
}

export interface SitePermissionItem {
  kind: string;
  label: string;
  decision: "allow" | "block";
}

export interface SiteMenuData {
  origin: string;
  host: string;
  secure: boolean;
  incognito: boolean;
  permissions: SitePermissionItem[];
  fingerprint_enabled?: boolean;
  fingerprint_protected?: boolean;
  fingerprint_mode?: string;
}

export interface PermissionPromptData {
  id: number;
  origin: string;
  host: string;
  kind: string;
  label: string;
  action: string;
  note: string;
  incognito: boolean;
}

export interface SearchEngineInfo {
  id: string;
  name: string;
  search_url: string;
  suggest_url?: string | null;
  supports_suggestions?: boolean;
  custom?: boolean;
}

export interface SearchSettings {
  engine: SearchEngineInfo;
  presets: SearchEngineInfo[];
  custom?: SearchEngineInfo | null;
}

export interface ThemeModeOption {
  id: "system" | "light" | "dark";
  label: string;
}

export interface ThemeSkinOption {
  id: string;
  label: string;
  light: Record<string, string>;
  dark: Record<string, string>;
}

export interface AppearanceSettings {
  mode: "system" | "light" | "dark";
  skin: string;
  modes: ThemeModeOption[];
  skins: ThemeSkinOption[];
  home_background?: string | null;
  home_background_preview?: string | null;
}

export interface FingerprintSettings {
  mode: "off" | "standard" | "strict";
  exceptions: string[];
}

export interface DnsProviderOption {
  id: string;
  name: string;
  template: string;
}

export interface DnsSettings {
  mode: "system" | "secure";
  provider: string;
  custom_url: string;
  fallback: boolean;
  template?: string | null;
  restart_required?: boolean;
  providers: DnsProviderOption[];
}

export interface DownloadSettings {
  mode: "ask" | "folder";
  folder: string;
  custom: boolean;
  system_default: string;
}

export interface SettingsData {
  version?: string;
  gshield_enabled?: boolean;
  history: HistoryItem[];
  bookmarks: BookmarkItem[];
  permissions: PermissionEntry[];
  gshield_rules: number;
  downloads_dir: string;
  downloads?: DownloadSettings;
  search_suggestions?: boolean;
  vertical_tabs?: boolean;
  vertical_tabs_auto_collapse?: boolean;
  search?: SearchSettings;
  appearance?: AppearanceSettings;
  fingerprint?: FingerprintSettings;
  dns?: DnsSettings;
}

export interface TabSearchTab {
  id: number;
  title: string;
  url: string;
  favicon?: string | null;
  is_loading?: boolean;
  is_playing_audio?: boolean;
  is_muted?: boolean;
  lazy?: boolean;
}

export interface TabSearchClosed {
  url: string;
  title: string;
  favicon?: string | null;
  original_index: number;
  closed_at: number;
  stack_index: number;
}

export interface TabSearchPayload {
  tabs: TabSearchTab[];
  active_id: number;
  closed: TabSearchClosed[];
}

export interface ContextMenuData {
  x: number;
  y: number;
  selection_text: string;
  link_url: string;
  image_url: string;
  is_editable: boolean;
  can_go_back: boolean;
  can_go_forward: boolean;
  engine_name: string;
  search_url: string;
  incognito: boolean;
}

export interface GShieldFeatureToggles {
  network: boolean;
  cosmetic: boolean;
  scriptlets: boolean;
  redirect: boolean;
  removeparam: boolean;
}

export interface GShieldSubscription {
  id: string;
  title: string;
  url: string;
  enabled: boolean;
  rules: number;
  last_updated?: number | null;
  error?: string | null;
}

export interface GShieldSiteRule {
  host: string;
  selector: string;
}

export interface GShieldLogEntry {
  ts: number;
  tab_id: number;
  page_host: string;
  url: string;
  resource_type: string;
  action: "blocked" | "redirected" | string;
  rule?: string | null;
  source?: string | null;
}

export interface GShieldState {
  global_enabled: boolean;
  features: GShieldFeatureToggles;
  allowlist: string[];
  rules: number;
  subscriptions: GShieldSubscription[];
  lists_auto_update: boolean;
  lists_update_interval_hours: number;
  custom_rules: string;
  site_rules: GShieldSiteRule[];
  updating: boolean;
  log: GShieldLogEntry[];
}

export interface ReleaseNote {
  tag: string;
  name: string;
  url: string;
  published_at: string;
  body: string;
  source?: string;
}

export interface WhatsNewState {
  current_version: string;
  seen_version: string;
  is_new: boolean;
  has_notes?: boolean;
  release: ReleaseNote | null;
}

export interface UpdateState {
  status: "idle" | "checking" | "up_to_date" | "downloading" | "ready" | "error";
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

// Note: some action names (bookmark, focus_url, switch_tab:N, toggle_fullscreen,
// exit_fullscreen) also arrive from the injected in-page shortcut script via Rust.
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
  | { type: "toggle_gshield" }
  | { type: "gshield_popup_toggle" }
  | { type: "gshield_popup_close" }
  | { type: "downloads_popup_toggle" }
  | { type: "downloads_popup_close" }
  | { type: "island_popup_toggle" }
  | { type: "island_popup_close" }
  | { type: "island_media"; cmd: "play" | "pause" | "next" | "prev" }
  | { type: "site_menu_toggle"; anchor_left: number }
  | { type: "site_menu_close" }
  | { type: "site_menu_set_permission"; origin: string; kind: string; decision: "allow" | "block" }
  | { type: "site_menu_forget_permission"; origin: string; kind: string }
  | { type: "site_menu_reset"; origin: string }
  | { type: "request_site_menu" }
  | { type: "open_settings_permissions" }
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
  | { type: "remove_permission"; origin: string; kind: string }
  | { type: "clear_permissions" }
  | { type: "set_search_suggestions"; enabled: boolean }
  | {
      type: "set_search_engine";
      id: string;
      custom?: { name: string; search_url: string; suggest_url?: string };
    }
  | { type: "set_appearance_mode"; mode: "system" | "light" | "dark" }
  | { type: "set_color_theme"; skin: string }
  | { type: "choose_home_background" }
  | { type: "clear_home_background" }
  | { type: "set_download_mode"; mode: "ask" | "folder" }
  | { type: "choose_download_folder" }
  | { type: "reset_download_folder" }
  | { type: "set_fingerprint_mode"; mode: "off" | "standard" | "strict" }
  | { type: "site_menu_set_fingerprint"; origin: string; protected: boolean }
  | {
      type: "set_dns_settings";
      mode: "system" | "secure";
      provider: string;
      custom_url: string;
      fallback: boolean;
    }
  | { type: "restart_app" }
  | {
      type: "clear_browsing_data";
      range_secs: number;
      history: boolean;
      cookies: boolean;
      cache: boolean;
      downloads: boolean;
      permissions: boolean;
    }
  | { type: "open_tab_search" }
  | { type: "open_clear_data" }
  | { type: "tab_search_pick"; kind: "tab"; id: number }
  | { type: "tab_search_pick"; kind: "closed"; stack_index: number }
  | { type: "tab_search_close" }
  | { type: "tab_search_resize"; height: number }
  | { type: "context_menu_action"; action: string }
  | { type: "context_menu_close" }
  | { type: "context_menu_resize"; height: number }
  | { type: "set_vertical_tabs"; enabled: boolean }
  | { type: "set_vertical_tabs_auto_collapse"; enabled: boolean }
  | { type: "sidebar_hover"; hovered: boolean }
  | { type: "permission_decision"; id: number; decision: "allow" | "block" | "dismiss" }
  | { type: "request_permission_prompt" }
  | { type: "request_settings_data" }
  | { type: "request_toolbar_state" }
  | { type: "request_sidebar_state" }
  | { type: "check_updates" }
  | { type: "restart_to_update" }
  | { type: "toggle_gshield_global" }
  | { type: "open_filters" }
  | { type: "gshield_set_feature"; name: keyof GShieldFeatureToggles; enabled: boolean }
  | { type: "gshield_add_allowlist"; host: string }
  | { type: "gshield_remove_allowlist"; host: string }
  | { type: "gshield_set_list_enabled"; id: string; enabled: boolean }
  | { type: "gshield_add_subscription"; title: string; url: string }
  | { type: "gshield_remove_subscription"; id: string }
  | { type: "gshield_update_lists" }
  | { type: "gshield_set_auto_update"; enabled: boolean }
  | { type: "gshield_set_update_interval"; hours: number }
  | { type: "gshield_save_custom_rules"; text: string }
  | { type: "gshield_remove_site_rule"; host: string; selector: string }
  | { type: "gshield_clear_log" }
  | { type: "gshield_pick_element" }
  | { type: "gshield_request_log" }
  | { type: "open_external_url"; url: string }
  | { type: "request_whats_new" }
  | { type: "whats_new_seen" }
  | { type: "suggest"; query: string }
  | {
      type: "suggestions_render";
      items: SuggestionItem[];
      query: string;
      selected_index: number;
      opening: boolean;
      closing: boolean;
      height: number;
      engine_name?: string;
    }
  | { type: "request_suggestions_view" }
  | { type: "suggestions_pick"; url: string }
  | { type: "suggestions_hover"; index: number }
  | { type: "suggestions_delete"; url: string; kind: string }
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
    __gbrowseSetTabTitle?: (id: number, title: string) => void;
    __gbrowseSetUrl?: (url: string) => void;
    __gbrowseSetLoading?: (loading: boolean) => void;
    __gbrowseSetBookmarked?: (bookmarked: boolean) => void;
    __gbrowseSetNavState?: (canGoBack: boolean, canGoForward: boolean) => void;
    __gbrowseSetIncognito?: (incognito: boolean) => void;
    __gbrowseSetVerticalTabs?: (enabled: boolean) => void;
    __gbrowseInitialIncognito?: boolean;
    __gbrowseInitialSearchEngine?: SearchEngineInfo;
    __gbrowseSetSearchEngine?: (engine: SearchEngineInfo) => void;
    __gbrowseSetTabSearch?: (payload: TabSearchPayload) => void;
    __gbrowseSetContextMenu?: (data: ContextMenuData) => void;
    __gbrowseOpenClearData?: () => void;
    __gbrowseClearDataResult?: (result: any) => void;
    __gbrowseSearchEngineResult?: (result: { ok: boolean; error?: string | null } | boolean) => void;
    __gbrowseDnsResult?: (result: { ok: boolean; error?: string | null }) => void;
    __gbrowseSetSettingsData?: (data: SettingsData) => void;
    __gbrowseSetPermissionPrompt?: (data: PermissionPromptData | null) => void;
    __gbrowseSetSiteMenu?: (data: SiteMenuData | null) => void;
    __gbrowseSetSiteMenuOpen?: (open: boolean) => void;
    __gbrowseSetSettingsSection?: (section: string) => void;
    __gbrowsePopupOpen?: () => void;
    __gbrowsePopupClose?: () => void;
    __gbrowseSetGShieldState?: (state: GShieldState) => void;
    __gbrowseSetWhatsNew?: (state: WhatsNewState) => void;
    __gshieldSetLog?: (entries: GShieldLogEntry[]) => void;
    __gbrowseSetUpdateState?: (state: UpdateState) => void;
    __gbrowseSetNowPlaying?: (data: NowPlayingData) => void;
    __gbrowseSetAudioBands?: (bands: number[]) => void;
    __gbrowseFocusUrl?: () => void;
    __gbrowseOpenFind?: () => void;
    __gbrowseSetSuggestions?: (items: SuggestionItem[], query?: string) => void;
    __gbrowseSetWebSuggestions?: (payload: WebSuggestionsPayload) => void;
    __gbrowseSetSuggestionsView?: (payload: SuggestionsViewPayload) => void;
    __gbrowseSetSuggestionHover?: (index: number) => void;
    __gbrowsePickSuggestion?: (url: string) => void;
    __gbrowseRemoveSuggestion?: (url: string) => void;
    __gbrowseCloseSuggestions?: () => void;
    __gbrowseSetDownloads?: (payload: DownloadsPayload) => void;
    __gbrowseSetActiveDownloads?: (count: number) => void;
    __gshieldUpdate?: (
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
