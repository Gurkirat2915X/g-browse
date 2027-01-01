import "./theme";
import { Show, createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { SiteMenu } from "./components/SiteMenu";
import { postIpc, type SiteMenuData } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";
import "./styles/toolbar.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

function SiteMenuPopupApp() {
  const [data, setData] = createSignal<SiteMenuData | null>(null);

  // Site menu closes via explicit outside clicks (toolbar/page), Esc, lock
  // toggle, and navigation/tab changes â€” not window blur, which can fire
  // spuriously during WebView focus handoffs and close the menu right after
  // it opens.
  createPopupShell({
    closeMessage: { type: "site_menu_close" },
    registerIncognito: true,
    closeOnBlur: false,
  });

  onMount(() => {
    window.__gbrowseSetSiteMenu = (next) => {
      setData(next);
      if (next?.incognito) {
        document.documentElement.dataset.incognito = "true";
      } else if (!window.__gbrowseInitialIncognito) {
        delete document.documentElement.dataset.incognito;
      }
    };
    postIpc({ type: "request_site_menu" });
  });

  return (
    <Show when={data()} fallback={<div class="h-full w-full bg-bg-panel" />}>
      {(d) => (
        <SiteMenu
          data={d()}
          onToggle={(origin, kind, decision) =>
            postIpc({ type: "site_menu_set_permission", origin, kind, decision })
          }
          onForget={(origin, kind) =>
            postIpc({ type: "site_menu_forget_permission", origin, kind })
          }
          onReset={(origin) => postIpc({ type: "site_menu_reset", origin })}
          onToggleFingerprint={(origin, protectedOn) =>
            postIpc({ type: "site_menu_set_fingerprint", origin, protected: protectedOn })
          }
          onManage={() => postIpc({ type: "open_settings_permissions" })}
          onClose={() => postIpc({ type: "site_menu_close" })}
        />
      )}
    </Show>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <SiteMenuPopupApp />, root);
}
