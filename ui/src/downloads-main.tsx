import { createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import { DownloadsMenu } from "./components/DownloadsMenu";
import { postIpc, type DownloadsPayload } from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

function DownloadsPopupApp() {
  const [data, setData] = createSignal<DownloadsPayload>({ active: [], recent: [] });

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") postIpc({ type: "downloads_popup_close" });
  };
  const onBlur = () => postIpc({ type: "downloads_popup_close" });

  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);
    window.__gbrowseSetIncognito = (on) => {
      if (on) document.documentElement.dataset.incognito = "true";
      else delete document.documentElement.dataset.incognito;
    };
    window.__gbrowseSetDownloads = (payload) => {
      setData(payload || { active: [], recent: [] });
    };
  });

  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("blur", onBlur);
  });

  return (
    <DownloadsMenu
      data={data()}
      onReveal={(id) => postIpc({ type: "reveal_download", id })}
      onCancel={(id) => postIpc({ type: "cancel_download", id })}
      onClose={() => postIpc({ type: "downloads_popup_close" })}
    />
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <DownloadsPopupApp />, root);
}
