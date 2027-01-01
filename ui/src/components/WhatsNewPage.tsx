import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import type { Accessor } from "solid-js";
import { marked } from "marked";
import DOMPurify from "dompurify";
import { ExternalLink, Sparkles } from "lucide-solid";
import { postIpc, type WhatsNewState } from "../ipc";

const btnClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:bg-bg-hover";

function formatDate(iso: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? ""
    : d.toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });
}

function renderMarkdown(body: string): string {
  if (!body.trim()) return "";
  let html: string;
  try {
    const out = marked.parse(body, { async: false, gfm: true, breaks: false });
    html = typeof out === "string" ? out : "";
  } catch {
    html = "";
  }
  return DOMPurify.sanitize(html, {
    FORBID_TAGS: ["style", "form", "input", "button", "iframe", "object", "embed", "script"],
    FORBID_ATTR: ["style"],
  });
}

export function WhatsNewPage(props: { state: Accessor<WhatsNewState | null> }) {
  const [selectedTag, setSelectedTag] = createSignal<string | null>(null);
  let seenSent = false;

  createEffect(() => {
    const state = props.state();
    if (!state) return;
    const tags = state.releases.map((r) => r.tag);
    if (tags.length === 0) return;
    const currentTag = `v${state.current_version}`;
    const withBody = state.releases.find((r) => (r.body || "").trim().length > 0);
    const preferred = tags.includes(currentTag)
      ? currentTag
      : (withBody?.tag ?? tags[0]);
    if (!selectedTag() || !tags.includes(selectedTag() as string)) {
      setSelectedTag(preferred);
    }
  });

  createEffect(() => {
    const state = props.state();
    if (state?.is_new && !seenSent) {
      seenSent = true;
      postIpc({ type: "whats_new_seen" });
    }
  });

  const selected = createMemo(() => {
    const state = props.state();
    if (!state) return null;
    return state.releases.find((r) => r.tag === selectedTag()) || state.releases[0] || null;
  });

  const renderedHtml = createMemo(() => renderMarkdown(selected()?.body || ""));

  const onContentClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    const anchor = target?.closest("a");
    if (!anchor) return;
    e.preventDefault();
    const href = anchor.getAttribute("href") || "";
    if (/^https?:\/\//i.test(href)) {
      postIpc({ type: "open_external_url", url: href });
    }
  };

  return (
    <div class="flex flex-col gap-[18px]">
      <div class="flex items-center justify-between gap-3">
        <h1 class="text-[22px] font-bold text-text-strong">What's New</h1>
        <Show when={props.state()?.current_version}>
          <span class="rounded-full bg-bg-hover px-2.5 py-1 text-[11px] font-semibold text-text-muted">
            v{props.state()?.current_version}
          </span>
        </Show>
      </div>

      <Show
        when={props.state()}
        fallback={
          <div class="rounded-xl border border-border bg-bg-panel px-4 py-8 text-center text-[13px] text-text-dim">
            Loading release notes…
          </div>
        }
      >
        {(state) => (
          <>
            <Show when={state().releases.length > 0}>
              <div class="flex flex-wrap items-center gap-1.5">
                <For each={state().releases}>
                  {(release) => (
                    <button
                      type="button"
                      class="cursor-pointer rounded-full border px-3 py-1 text-xs transition-colors"
                      classList={{
                        "border-accent bg-bg-nav font-semibold text-accent":
                          release.tag === selected()?.tag,
                        "border-border-input bg-bg-input text-text-muted hover:bg-bg-hover":
                          release.tag !== selected()?.tag,
                      }}
                      onClick={() => setSelectedTag(release.tag)}
                    >
                      {release.tag}
                      <Show when={release.tag === `v${state().current_version}`}>
                        <span class="ml-1 text-[10px] opacity-75">current</span>
                      </Show>
                    </button>
                  )}
                </For>
              </div>
            </Show>

            <Show
              when={selected()}
              fallback={
                <div class="flex flex-col items-center gap-2 rounded-xl border border-border bg-bg-panel px-4 py-10 text-center">
                  <Sparkles size={22} class="text-text-dim" />
                  <span class="text-[13px] font-semibold text-text-strong">
                    G-browse v{state().current_version}
                  </span>
                  <span class="text-[12px] text-text-muted">
                    Release notes will appear here once they're published on GitHub.
                  </span>
                </div>
              }
            >
              {(release) => (
                <div class="overflow-hidden rounded-xl border border-border bg-bg-panel">
                  <div class="flex items-center justify-between gap-3 border-b border-border-soft px-5 py-3.5">
                    <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                      <div class="flex items-center gap-2">
                        <span class="truncate text-[14px] font-bold text-text-strong">
                          {release().name || release().tag}
                        </span>
                        <Show when={release().tag === `v${state().current_version}` && state().is_new}>
                          <span class="rounded-full bg-shield-on-bg px-2 py-0.5 text-[10px] font-semibold text-shield-on">
                            New
                          </span>
                        </Show>
                      </div>
                      <span class="text-[11px] text-text-muted">
                        {[formatDate(release().published_at), release().tag]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    </div>
                    <Show when={release().url}>
                      <button
                        type="button"
                        class={btnClass}
                        onClick={() =>
                          postIpc({ type: "open_external_url", url: release().url })
                        }
                      >
                        <ExternalLink size={14} stroke-width={2} />
                        GitHub
                      </button>
                    </Show>
                  </div>
                  <Show
                    when={(release().body || "").trim().length > 0}
                    fallback={
                      <div class="px-5 py-6 text-[12px] text-text-dim">
                        No release notes were provided for this release.
                      </div>
                    }
                  >
                    <div
                      class="whats-new-md px-5 py-4"
                      onClick={onContentClick}
                      innerHTML={renderedHtml()}
                    />
                  </Show>
                </div>
              )}
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}
