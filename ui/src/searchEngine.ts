import { createSignal } from "solid-js";
import type { SearchEngineInfo } from "./ipc";

export const FALLBACK_SEARCH_ENGINE: SearchEngineInfo = {
  id: "google",
  name: "Google",
  search_url: "https://www.google.com/search?q=%s",
  suggest_url:
    "https://suggestqueries.google.com/complete/search?client=firefox&hl=en&q=%s",
  supports_suggestions: true,
  custom: false,
};

const [activeSearchEngine, setActiveSearchEngine] = createSignal<SearchEngineInfo>(
  window.__gbrowseInitialSearchEngine ?? FALLBACK_SEARCH_ENGINE
);

export { activeSearchEngine, setActiveSearchEngine };

window.__gbrowseSetSearchEngine = (engine) => {
  if (engine && typeof engine.name === "string" && typeof engine.search_url === "string") {
    setActiveSearchEngine(engine);
  }
};

export function formatSearchUrl(engine: SearchEngineInfo, query: string): string {
  const encoded = encodeURIComponent(query).replace(/%20/g, "+");
  return engine.search_url.replace(/%s/g, encoded);
}
