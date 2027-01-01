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
    } else if (
      !value.includes(" ") &&
      (value.includes(".") || value.startsWith("localhost") || value.startsWith("127.0.0.1"))
    ) {
      e.preventDefault();
      const scheme =
        value.startsWith("localhost") || value.startsWith("127.0.0.1") ? "http" : "https";
      window.location.href = `${scheme}://${value}`;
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
          <div class="flex flex-col gap-0.5">
            <span class="home-wordmark pb-1 text-[40px] font-bold leading-[1.25] tracking-tight">
              {incognito() ? "G-browse Incognito" : "G-browse"}
            </span>
            <span class="text-[13px] tracking-[0.02em] text-[var(--home-sub)]">
              {incognito()
                ? "Private browsing — no history or cookies saved."
                : "Fast. Minimal. Yours."}
            </span>
          </div>
        </div>

        <form
          class="flex h-[54px] w-full items-center gap-2.5 rounded-full border border-[var(--search-border)] bg-[var(--search-bg)] pr-2.5 pl-5 shadow-[var(--search-shadow)] transition-all focus-within:border-accent focus-within:bg-[var(--search-bg-focus)] focus-within:ring-3 focus-within:ring-accent/20"
          action="https://www.google.com/search"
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
            placeholder="Search Google or type a URL"
            autocomplete="off"
            spellcheck={false}
            autofocus
          />
          <button
            type="submit"
            class="home-search-btn h-9 shrink-0 cursor-pointer rounded-full px-[18px] text-[13px] font-semibold text-white transition-all hover:brightness-110 active:scale-[0.97]"
          >
            Search
          </button>
        </form>

        <div class="flex flex-wrap justify-center gap-2.5">
          <For each={SHORTCUTS}>
            {(item) => (
              <a
                class="inline-flex items-center gap-2 rounded-full border border-[var(--chip-border)] bg-[var(--chip-bg)] px-3.5 py-2 text-[13px] text-[var(--chip-text)] no-underline transition-colors hover:border-[var(--chip-border-hover)] hover:bg-[var(--chip-bg-hover)] hover:text-[var(--chip-text-hover)]"
                href={item.url}
              >
                {item.label}
              </a>
            )}
          </For>
        </div>

        <div class="text-xs text-[var(--powered)] select-none">
          {incognito()
            ? "Protected by G-Shield · Powered by Google Search"
            : "Powered by Google Search"}
        </div>
      </main>
    </div>
  );
}
