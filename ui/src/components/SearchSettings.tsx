import { For, Show, createEffect, createMemo, createSignal, onMount } from "solid-js";
import type { Accessor, Setter } from "solid-js";
import { Check, Globe, Pencil, Search } from "lucide-solid";
import type { SearchEngineInfo, SettingsData } from "../ipc";
import { postIpc } from "../ipc";

const inputClass =
  "h-8 w-full rounded-lg border border-border-input bg-bg-input px-2.5 text-[12px] text-text outline-none placeholder:text-text-dim focus:border-accent";

export function SearchSettings(props: {
  data: Accessor<SettingsData>;
  setData: Setter<SettingsData>;
}) {
  const search = () => props.data().search;
  const [customName, setCustomName] = createSignal("");
  const [customSearchUrl, setCustomSearchUrl] = createSignal("");
  const [customSuggestUrl, setCustomSuggestUrl] = createSignal("");
  const [editingCustom, setEditingCustom] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [savedFlash, setSavedFlash] = createSignal(false);

  createEffect(() => {
    const custom = search()?.custom;
    if (custom) {
      setCustomName(custom.name || "");
      setCustomSearchUrl(custom.search_url || "");
      setCustomSuggestUrl(custom.suggest_url || "");
    }
  });

  createEffect(() => {
    if (search()?.engine.id === "custom") setEditingCustom(true);
  });

  onMount(() => {
    window.__gbrowseSearchEngineResult = (result) => {
      const ok = typeof result === "boolean" ? result : Boolean(result?.ok);
      if (!ok) {
        setError(
          (typeof result === "object" && result?.error) ||
            "Could not save search engine settings"
        );
      } else {
        setError(null);
        setSavedFlash(true);
        setTimeout(() => setSavedFlash(false), 1400);
      }
    };
  });

  const activeId = () => search()?.engine.id || "google";
  const presets = createMemo<SearchEngineInfo[]>(() => search()?.presets || []);

  const choosePreset = (engine: SearchEngineInfo) => {
    setError(null);
    setEditingCustom(false);
    props.setData((prev) => ({
      ...prev,
      search: prev.search
        ? { ...prev.search, engine: { ...engine, custom: false } }
        : prev.search,
    }));
    postIpc({ type: "set_search_engine", id: engine.id });
  };

  const saveCustom = () => {
    setError(null);
    const name = customName().trim();
    const searchUrl = customSearchUrl().trim();
    const suggestUrl = customSuggestUrl().trim();
    if (!name) {
      setError("Engine name is required");
      return;
    }
    if (!searchUrl.includes("%s")) {
      setError("Search URL must contain %s where the query goes");
      return;
    }
    if (!/^https:\/\//i.test(searchUrl) && !/^http:\/\/(localhost|127\.0\.0\.1)/i.test(searchUrl)) {
      setError("Search URL must use HTTPS");
      return;
    }
    if (
      suggestUrl &&
      !suggestUrl.includes("%s")
    ) {
      setError("Suggestions URL must contain %s where the query goes");
      return;
    }
    props.setData((prev) => ({
      ...prev,
      search: prev.search
        ? {
            ...prev.search,
            engine: {
              id: "custom",
              name,
              search_url: searchUrl,
              suggest_url: suggestUrl || null,
              supports_suggestions: Boolean(suggestUrl),
              custom: true,
            },
          }
        : prev.search,
    }));
    postIpc({
      type: "set_search_engine",
      id: "custom",
      custom: { name, search_url: searchUrl, suggest_url: suggestUrl },
    });
  };

  return (
    <>
      <div class="flex items-center justify-between gap-3">
        <div>
          <h1 class="text-[22px] font-bold text-text-strong">Search</h1>
          <p class="mt-1 text-[11.5px] text-text-muted">
            Choose which search engine powers the address bar, suggestions, home page, and
            context menu.
          </p>
        </div>
        <Show when={savedFlash()}>
          <span class="flex items-center gap-1 text-[11px] font-semibold text-shield-on">
            <Check size={13} stroke-width={2.4} /> Saved
          </span>
        </Show>
      </div>

      <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
        <div class="grid grid-cols-2 gap-2 p-3 sm:grid-cols-2">
          <For each={presets()}>
            {(engine) => {
              const active = () => activeId() === engine.id && !editingCustom();
              return (
                <button
                  type="button"
                  data-search-engine={engine.id}
                  aria-pressed={active() ? "true" : "false"}
                  class="flex cursor-pointer items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors"
                  classList={{
                    "border-accent bg-accent/10": active(),
                    "border-border-soft bg-bg-input hover:bg-bg-hover": !active(),
                  }}
                  onClick={() => choosePreset(engine)}
                >
                  <span
                    class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-[13px] font-bold"
                    classList={{
                      "bg-accent text-white": active(),
                      "bg-bg-hover text-text-muted": !active(),
                    }}
                  >
                    {engine.name.slice(0, 1)}
                  </span>
                  <span class="min-w-0 flex-1">
                    <span class="block truncate text-[12.5px] font-semibold text-text-strong">
                      {engine.name}
                    </span>
                    <span class="block truncate text-[10px] text-text-dim">
                      {engine.supports_suggestions
                        ? "Autocomplete supported"
                        : "Local suggestions only"}
                    </span>
                  </span>
                  <Show when={active()}>
                    <Check size={15} stroke-width={2.6} class="shrink-0 text-accent" />
                  </Show>
                </button>
              );
            }}
          </For>

          <button
            type="button"
            data-search-engine="custom"
            aria-pressed={activeId() === "custom" && !editingCustom() ? "true" : "false"}
            class="flex cursor-pointer items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors"
            classList={{
              "border-accent bg-accent/10": activeId() === "custom" && !editingCustom(),
              "border-border-soft bg-bg-input hover:bg-bg-hover":
                !(activeId() === "custom" && !editingCustom()),
            }}
            onClick={() => {
              setEditingCustom(true);
              setError(null);
            }}
          >
            <span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-bg-hover text-text-muted">
              <Pencil size={14} stroke-width={2} />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block text-[12.5px] font-semibold text-text-strong">Custom engine</span>
              <span class="block truncate text-[10px] text-text-dim">
                {search()?.custom?.name
                  ? `Saved: ${search()!.custom!.name}`
                  : "Use your own search URL template"}
              </span>
            </span>
          </button>
        </div>
      </div>

      <Show when={editingCustom()}>
        <div
          class="flex flex-col gap-3 rounded-xl border border-border bg-bg-panel p-4"
          data-custom-search-editor="true"
        >
          <div class="flex items-center gap-2 text-[12.5px] font-semibold text-text-strong">
            <Globe size={14} stroke-width={2} />
            Custom search engine
          </div>
          <label class="flex flex-col gap-1">
            <span class="text-[11px] font-semibold text-text-muted">Name</span>
            <input
              class={inputClass}
              data-custom-search-name="true"
              type="text"
              maxlength={40}
              placeholder="e.g. My Search"
              value={customName()}
              onInput={(e) => setCustomName(e.currentTarget.value)}
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[11px] font-semibold text-text-muted">
              Search URL (must contain %s)
            </span>
            <input
              class={inputClass}
              data-custom-search-url="true"
              type="text"
              placeholder="https://example.com/search?q=%s"
              value={customSearchUrl()}
              onInput={(e) => setCustomSearchUrl(e.currentTarget.value)}
            />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-[11px] font-semibold text-text-muted">
              Suggestions URL (optional, must contain %s)
            </span>
            <input
              class={inputClass}
              data-custom-suggest-url="true"
              type="text"
              placeholder="https://example.com/suggest?q=%s"
              value={customSuggestUrl()}
              onInput={(e) => setCustomSuggestUrl(e.currentTarget.value)}
            />
          </label>
          <div class="flex items-center justify-between gap-2">
            <Show when={error()}>
              <span class="text-[11px] font-medium text-red-400" role="alert">
                {error()}
              </span>
            </Show>
            <div class="ml-auto flex items-center gap-2">
              <Show when={activeId() === "custom"}>
                <span class="text-[10.5px] text-text-dim">Currently active</span>
              </Show>
              <button
                type="button"
                data-save-custom-search="true"
                class="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border-none bg-accent px-3 text-xs font-semibold text-white hover:opacity-90"
                onClick={saveCustom}
              >
                <Search size={13} stroke-width={2.2} />
                Save custom engine
              </button>
            </div>
          </div>
        </div>
      </Show>

      <Show when={!editingCustom() && search()?.engine.id === "custom"}>
        <div class="flex items-center justify-between rounded-xl border border-border bg-bg-panel px-4 py-3">
          <span class="text-[11.5px] text-text-muted">
            Using custom engine:{" "}
            <strong class="text-text-strong">{search()?.engine.name}</strong>
          </span>
          <button
            type="button"
            class="inline-flex h-7 cursor-pointer items-center rounded-lg border border-border-input bg-bg-input px-2.5 text-[11px] font-semibold text-text hover:bg-bg-hover"
            onClick={() => setEditingCustom(true)}
          >
            Edit
          </button>
        </div>
      </Show>
    </>
  );
}
