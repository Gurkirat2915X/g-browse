import "./theme";
import { Show, createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { PermissionPrompt, type PermissionChoice } from "./components/PermissionPrompt";
import { postIpc, type PermissionPromptData } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";
import "./styles/toolbar.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

function PermissionPopupApp() {
  const [prompt, setPrompt] = createSignal<PermissionPromptData | null>(null);
  let decidedId = 0;

  createPopupShell({
    closeMessage: () => ({
      type: "permission_decision",
      id: prompt()?.id ?? 0,
      decision: "dismiss",
    }),
    registerIncognito: true,
    closeOnBlur: false,
  });

  onMount(() => {
    window.__gbrowseSetPermissionPrompt = (data) => {
      if (!data) {
        decidedId = 0;
        setPrompt(null);
        return;
      }
      if (data.id !== prompt()?.id) decidedId = 0;
      setPrompt(data);
    };
    postIpc({ type: "request_permission_prompt" });
  });

  const decide = (decision: PermissionChoice) => {
    const current = prompt();
    if (!current || decidedId === current.id) return;
    // Keep the prompt mounted so the host can play the exit animation before
    // hiding the popup WebView; a new prompt replaces it via the next push.
    decidedId = current.id;
    postIpc({ type: "permission_decision", id: current.id, decision });
  };

  return (
    <Show
      when={prompt()}
      keyed
      fallback={<div class="h-full w-full bg-bg-panel" />}
    >
      {(data) => <PermissionPrompt prompt={data} onDecision={decide} />}
    </Show>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <PermissionPopupApp />, root);
}
