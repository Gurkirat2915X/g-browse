import { For, Show, createSignal, onMount } from "solid-js";
import { Search, VenetianMask } from "lucide-solid";
import { Logo } from "./components/Logo";

const SHORTCUTS = [
  { label: "YouTube", url: "https://www.youtube.com" },
  { label: "GitHub", url: "https://github.com" },
  { label: "Reddit", url: "https://www.reddit.com" },
  { label: "Wikipedia", url: "https://www.wikipedia.org" },
];

export function HomeApp() {
  const [query, setQuery] = createSignal("");
  const [incognito, setIncognito] = createSignal(
    new URLSearchParams(window.location.search).get("incognito") === "1"
  );

  const applyTheme = (on: boolean) => {
    setIncognito(on);
    if (on) {
      document.documentElement.dataset.incognito = "true";
      document.title = "G-browse Incognito";
    } else {
      delete document.documentElement.dataset.incognito;
      document.title = "G-browse";
    }
  };

  onMount(() => {
    applyTheme(incognito());
    window.__gbrowseSetIncognito = (on) => applyTheme(Boolean(on));
  });

  const handleSubmit = (e: SubmitEvent) => {
    const value = query().trim();
    if (!value) {
      e.preventDefault();
      return;
    }
    if (value.startsWith("http://") || value.startsWith("https://")) {
      e.preventDefault();
      window.location.href = value;
    } else if (!value.includes(" ") && (value.includes(".") || value.startsWith("localhost"))) {
      e.preventDefault();
      window.location.href = `https://${value}`;
    }
  };

  return (
    <div class="home-page">
      <main class="container">
        <div class="home-brand">
          <Show when={incognito()} fallback={<Logo />}>
            <span class="incognito-hero" aria-hidden="true">
              <VenetianMask size={34} stroke-width={1.9} />
            </span>
          </Show>
          <div class="brand-text">
            <span class="brand-name">
              {incognito() ? "G-browse Incognito" : "G-browse"}
            </span>
            <span class="brand-sub">
              {incognito()
                ? "Private browsing — no history or cookies saved."
                : "Fast. Minimal. Yours."}
            </span>
          </div>
        </div>

        <form
          class="search-form"
          action="https://www.google.com/search"
          method="get"
          onSubmit={handleSubmit}
        >
          <span class="search-icon">
            <Search size={18} stroke-width={2} />
          </span>
          <input
            name="q"
            class="search-input"
            type="text"
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
            placeholder="Search Google or type a URL"
            autocomplete="off"
            spellcheck={false}
            autofocus
          />
          <button type="submit" class="search-btn">
            Search
          </button>
        </form>

        <div class="shortcuts">
          <For each={SHORTCUTS}>
            {(item) => (
              <a class="shortcut" href={item.url}>
                {item.label}
              </a>
            )}
          </For>
        </div>

        <div class="powered">
          {incognito() ? "Protected by G-block · Powered by Google Search" : "Powered by Google Search"}
        </div>
      </main>
    </div>
  );
}
