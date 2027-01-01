import { For, Show, createSignal, onMount } from "solid-js";
import { Search, Shield, VenetianMask } from "lucide-solid";
import { Logo } from "./components/Logo";
import { activeSearchEngine, formatSearchUrl } from "./searchEngine";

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
    e.preventDefault();
    const value = query().trim();
    if (!value) return;
    if (value.startsWith("http://") || value.startsWith("https://")) {
      window.location.href = value;
    } else if (
      !value.includes(" ") &&
      (value.includes(".") || value.startsWith("localhost") || value.startsWith("127.0.0.1"))
    ) {
      const scheme =
        value.startsWith("localhost") || value.startsWith("127.0.0.1") ? "http" : "https";
      window.location.href = `${scheme}://${value}`;
    } else {
      window.location.href = formatSearchUrl(activeSearchEngine(), value);
    }
  };

  return (
    <div class="flex h-full w-full items-center justify-center">
      <main class="flex w-full max-w-[640px] flex-col items-center gap-7 px-6 pb-16">
        <div class="flex items-center gap-4 select-none">
          <Show
            when={incognito()}
            fallback={
              <span class="[&_svg]:h-16 [&_svg]:w-16 [&_svg]:drop-shadow-[0_8px_24px_rgba(59,130,246,0.35)]">
                <Logo />
              </span>
            }
          >
            <span
              class="inline-flex h-16 w-16 items-center justify-center rounded-[18px] bg-gradient-to-br from-violet-600 to-purple-500 text-white shadow-[0_10px_28px_rgba(168,85,247,0.4)]"
              aria-hidden="true"
            >
              <VenetianMask size={34} stroke-width={1.9} />
            </span>
          </Show>
          <div class="flex flex-col items-start gap-1.5">
            <span class="home-wordmark pb-1 text-[40px] font-bold leading-[1.25] tracking-tight">
              {incognito() ? "G-browse Incognito" : "G-browse"}
            </span>
            <span
              class="inline-flex items-center gap-1.5 self-start rounded-full border border-[var(--chip-border)] bg-[var(--chip-bg)] px-3 py-1 text-[12px] font-medium tracking-[0.01em] text-[var(--chip-text)] shadow-sm backdrop-blur-md"
              data-home-subtitle-pill="true"
            >
              {incognito()
                ? "Private browsing - no history or cookies saved."
                : "Fast. Minimal. Yours."}
            </span>
          </div>
        </div>

        <form
          class="home-search flex h-[54px] w-full items-center gap-2.5 rounded-full border border-[var(--search-border)] bg-[var(--search-bg)] pr-2.5 pl-5 shadow-[var(--search-shadow)] focus-within:border-accent focus-within:bg-[var(--search-bg-focus)] focus-within:ring-3 focus-within:ring-accent/20"
          action={activeSearchEngine().search_url.replace(/%s/g, "")}
          method="get"
          onSubmit={handleSubmit}
        >
          <span class="shrink-0 text-[var(--home-sub)] select-none">
            <Search size={18} stroke-width={2} />
          </span>
          <input
            name="q"
            class="w-full flex-1 bg-transparent text-base text-[var(--search-input)] outline-none placeholder:text-[var(--home-placeholder)]"
            type="text"
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
            placeholder={`Search ${activeSearchEngine().name} or type a URL`}
            autocomplete="off"
            spellcheck={false}
            autofocus
          />
          <button
            type="submit"
            class="home-search-btn motion-press h-9 shrink-0 cursor-pointer rounded-full px-[18px] text-[13px] font-semibold text-white hover:brightness-110"
          >
            Search
          </button>
        </form>

        <div class="flex flex-wrap justify-center gap-2.5">
          <For each={SHORTCUTS}>
            {(item) => (
              <a
                class="home-chip motion-press inline-flex items-center gap-2 rounded-full border border-[var(--chip-border)] bg-[var(--chip-bg)] px-3.5 py-2 text-[13px] text-[var(--chip-text)] no-underline hover:border-[var(--chip-border-hover)] hover:bg-[var(--chip-bg-hover)] hover:text-[var(--chip-text-hover)]"
                href={item.url}
              >
                {item.label}
              </a>
            )}
          </For>
        </div>

        <div
          class="flex flex-wrap items-center justify-center gap-2 select-none"
          data-home-footer-pills="true"
        >
          <Show when={incognito()}>
            <span class="inline-flex items-center gap-1.5 rounded-full border border-[var(--chip-border)] bg-[var(--chip-bg)] px-3 py-1 text-[11px] font-medium text-[var(--chip-text)] shadow-sm backdrop-blur-md">
              <Shield size={12} stroke-width={2} class="shrink-0 text-shield-on" />
              Protected by G-Shield
            </span>
          </Show>
          <span class="inline-flex items-center gap-1 rounded-full border border-[var(--chip-border)] bg-[var(--chip-bg)] px-3 py-1 text-[11px] font-medium text-[var(--chip-text)] shadow-sm backdrop-blur-md">
            Search with
            <strong class="font-semibold text-text-strong">{activeSearchEngine().name}</strong>
          </span>
        </div>
      </main>
    </div>
  );
}
