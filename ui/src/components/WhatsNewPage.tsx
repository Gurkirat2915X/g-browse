import { Show, createEffect, createMemo } from "solid-js";
import type { Accessor } from "solid-js";
import { marked } from "marked";
import DOMPurify from "dompurify";
import { ExternalLink, Monitor, Sparkles } from "lucide-solid";
import homeHero from "../assets/home-hero.jpg?inline";
import { postIpc, type WhatsNewState } from "../ipc";

const btnClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-border-input bg-bg-input px-3 text-xs font-semibold text-text transition-colors hover:bg-bg-hover";
const btnPrimaryClass =
  "inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-lg border border-transparent bg-accent px-3 text-xs font-semibold text-white transition-opacity hover:opacity-90";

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
  let seenSent = false;

  createEffect(() => {
    const state = props.state();
    if (state?.is_new && !seenSent) {
      seenSent = true;
      postIpc({ type: "whats_new_seen" });
    }
  });

  const release = createMemo(() => props.state()?.release ?? null);
  const releaseBody = createMemo(() => release()?.body || "");
  const renderedHtml = createMemo(() => renderMarkdown(releaseBody()));
  const hasNotes = createMemo(() => releaseBody().trim().length > 0);
  const isBundled = createMemo(() => release()?.source === "bundled");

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
    <div class="flex flex-col gap-[18px]" data-whats-new-page="true">
      <div class="flex items-center justify-between gap-3">
        <div>
          <h1 class="text-[22px] font-bold text-text-strong">What's New</h1>
          <p class="mt-0.5 text-[11.5px] text-text-muted">
            Release notes for the version installed on this PC.
          </p>
        </div>
        <Show when={props.state()?.current_version}>
          <span
            class="rounded-full border border-border-input bg-bg-input px-2.5 py-1 text-[11px] font-semibold text-text-muted"
            data-installed-version={props.state()!.current_version}
          >
            Installed · v{props.state()!.current_version}
          </span>
        </Show>
      </div>

      <Show
        when={props.state()}
        fallback={
          <div class="rounded-xl border border-border bg-bg-panel px-4 py-8 text-center text-[13px] text-text-dim">
            Loading release notes...
          </div>
        }
      >
        {(state) => (
          <>
            <section
              class="whats-new-hero relative overflow-hidden rounded-2xl border border-border bg-bg-panel"
              data-whats-new-hero="true"
            >
              <div class="whats-new-hero-glow" aria-hidden="true" />
              <div class="whats-new-hero-grid relative z-10 grid items-center gap-6 p-5 sm:p-6 lg:grid-cols-[1.05fr_1fr]">
                <div class="flex min-w-0 flex-col items-start gap-3">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="inline-flex items-center gap-1.5 rounded-full border border-accent/25 bg-accent/10 px-2.5 py-1 text-[10px] font-bold tracking-wide text-accent uppercase">
                      <Sparkles size={11} stroke-width={2.2} />
                      {release()?.tag || `v${state().current_version}`}
                    </span>
                    <span
                      class="rounded-full border border-border-soft bg-bg-input/80 px-2.5 py-1 text-[10px] font-semibold text-text-muted"
                      data-whats-new-source={release()?.source || "unavailable"}
                    >
                      {isBundled()
                        ? "Bundled release notes"
                        : "Release notes unavailable"}
                    </span>
                  </div>

                  <div class="flex flex-col gap-1">
                    <h2 class="text-[24px] leading-tight font-bold tracking-tight text-text-strong">
                      {release()?.name || `G-browse v${state().current_version}`}
                    </h2>
                    <p class="max-w-[42ch] text-[12.5px] leading-relaxed text-text-muted">
                      Everything new in the version you're running — selectable search engines,
                      themes and home backgrounds, stronger privacy defaults, and faster everyday
                      browsing.
                    </p>
                  </div>

                  <Show when={formatDate(release()?.published_at || "")}>
                    {(date) => (
                      <span class="text-[11px] font-medium text-text-dim">
                        Released {date()} · {release()?.tag}
                      </span>
                    )}
                  </Show>

                  <div class="mt-1 flex flex-wrap items-center gap-2">
                    <Show when={release()?.url}>
                      <button
                        type="button"
                        class={btnPrimaryClass}
                        data-whats-new-github="true"
                        onClick={() =>
                          postIpc({ type: "open_external_url", url: release()!.url })
                        }
                      >
                        <ExternalLink size={13} stroke-width={2.2} />
                        View release on GitHub
                      </button>
                    </Show>
                    <span class="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border-soft bg-bg-input/70 px-2.5 text-[10.5px] font-medium text-text-muted">
                      <Monitor size={12} stroke-width={2} />
                      Installed version only
                    </span>
                  </div>
                </div>

                <div class="whats-new-browser-frame" data-whats-new-hero-image="true">
                  <div class="flex items-center gap-1.5 border-b border-border-soft bg-bg-strip px-3 py-2">
                    <span class="h-2 w-2 rounded-full bg-red-400/80" />
                    <span class="h-2 w-2 rounded-full bg-amber-400/80" />
                    <span class="h-2 w-2 rounded-full bg-emerald-400/80" />
                    <span class="ml-2 flex h-5 min-w-0 flex-1 items-center rounded-full border border-border-soft bg-bg-input px-2 text-[9px] text-text-dim">
                      g-browse://home
                    </span>
                  </div>
                  <img
                    src={homeHero}
                    alt="G-browse home page preview"
                    class="block w-full"
                    data-whats-new-hero-img="true"
                  />
                </div>
              </div>
            </section>

            <Show
              when={hasNotes()}
              fallback={
                <div class="flex flex-col items-center gap-2 rounded-xl border border-border bg-bg-panel px-4 py-10 text-center">
                  <Sparkles size={22} class="text-text-dim" />
                  <span class="text-[13px] font-semibold text-text-strong">
                    G-browse v{state().current_version}
                  </span>
                  <span class="text-[12px] text-text-muted">
                    Release notes for this version will appear here once bundled with a build.
                  </span>
                </div>
              }
            >
              <div
                class="overflow-hidden rounded-xl border border-border bg-bg-panel"
                data-whats-new-release="true"
              >
                <div class="flex items-center justify-between gap-3 border-b border-border-soft px-5 py-3.5">
                  <div class="flex min-w-0 flex-1 flex-col gap-0.5">
                    <div class="flex items-center gap-2">
                      <span class="truncate text-[14px] font-bold text-text-strong">
                        {release()?.name || `G-browse v${state().current_version}`}
                      </span>
                      <Show when={state().is_new}>
                        <span class="rounded-full bg-shield-on-bg px-2 py-0.5 text-[10px] font-semibold text-shield-on">
                          New
                        </span>
                      </Show>
                    </div>
                    <span class="text-[11px] text-text-muted">
                      {release()?.tag}
                      {formatDate(release()?.published_at || "")
                        ? ` · ${formatDate(release()!.published_at)}`
                        : ""}
                    </span>
                  </div>
                </div>
                <div
                  class="whats-new-md px-5 py-4"
                  onClick={onContentClick}
                  innerHTML={renderedHtml()}
                />
              </div>
            </Show>
          </>
        )}
      </Show>
    </div>
  );
}
