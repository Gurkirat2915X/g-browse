import { createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import { GBlockMenu } from "./components/GBlockMenu";
import { postIpc } from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

function GBlockPopupApp() {
  const [enabled, setEnabled] = createSignal(true);
  const [count, setCount] = createSignal(0);
  const [host, setHost] = createSignal("this site");
  const [rulesCount, setRulesCount] = createSignal(0);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") postIpc({ type: "gblock_popup_close" });
  };
  const onBlur = () => postIpc({ type: "gblock_popup_close" });

  onMount(() => {
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);
    window.__gbrowseSetIncognito = (on) => {
      if (on) document.documentElement.dataset.incognito = "true";
      else delete document.documentElement.dataset.incognito;
    };
    window.__gblockUpdate = (on, blocked, h, rules) => {
      setEnabled(Boolean(on));
      setCount(blocked || 0);
      if (h) setHost(h);
      if (typeof rules === "number" && rules > 0) setRulesCount(rules);
    };
  });

  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("blur", onBlur);
  });

  return (
    <div style={{ width: "100%", height: "100%", background: "var(--bg-panel)" }}>
      <GBlockMenu
        enabled={enabled()}
        count={count()}
        host={host()}
        rulesCount={rulesCount()}
        onToggleSite={() => postIpc({ type: "toggle_gblock" })}
        onReload={() => {
          postIpc({ type: "reload" });
          postIpc({ type: "gblock_popup_close" });
        }}
        onEditFilters={() => {
          postIpc({ type: "open_filters" });
          postIpc({ type: "gblock_popup_close" });
        }}
        onClose={() => postIpc({ type: "gblock_popup_close" })}
      />
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <GBlockPopupApp />, root);
}
