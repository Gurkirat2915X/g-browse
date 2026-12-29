import { For, createSignal } from "solid-js";
import { Logo } from "./components/Logo";

const SHORTCUTS = [
  { label: "YouTube", url: "https://www.youtube.com" },
  { label: "GitHub", url: "https://github.com" },
  { label: "Reddit", url: "https://www.reddit.com" },
  { label: "Wikipedia", url: "https://www.wikipedia.org" },
];

export function HomeApp() {
  const [query, setQuery] = createSignal("");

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
          <Logo />
          <div class="brand-text">
            <span class="brand-name">G-browse</span>
            <span class="brand-sub">Fast. Minimal. Yours.</span>
          </div>
        </div>

        <form
          class="search-form"
          action="https://www.google.com/search"
          method="get"
          onSubmit={handleSubmit}
        >
          <span class="search-icon">&#8981;</span>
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

        <div class="powered">Powered by Google Search</div>
      </main>
    </div>
  );
}
