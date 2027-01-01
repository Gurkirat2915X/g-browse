import "./theme";
import { createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { DownloadsMenu } from "./components/DownloadsMenu";
import { postIpc, type DownloadsPayload } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";
import "./styles/toolbar.css";

function DownloadsPopupApp() {
  const [data, setData] = createSignal<DownloadsPayload>({ active: [], recent: [] });

  createPopupShell({
    closeMessage: { type: "downloads_popup_close" },
    registerIncognito: true,
  });

  onMount(() => {
    window.__gbrowseSetDownloads = (payload) => {
      setData(payload || { active: [], recent: [] });
    };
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
