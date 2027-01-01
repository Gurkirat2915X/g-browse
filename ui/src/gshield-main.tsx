import { createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { GShieldMenu } from "./components/GShieldMenu";
import { postIpc } from "./ipc";
import { createPopupShell } from "./popupShell";
import "./styles/theme.css";
import "./styles/toolbar.css";

function GShieldPopupApp() {
  const [enabled, setEnabled] = createSignal(true);
  const [count, setCount] = createSignal(0);
  const [host, setHost] = createSignal("this site");
  const [rulesCount, setRulesCount] = createSignal(0);

  createPopupShell({
    closeMessage: { type: "gshield_popup_close" },
    registerIncognito: true,
  });

  onMount(() => {
    window.__gshieldUpdate = (on, blocked, h, rules) => {
      setEnabled(Boolean(on));
      setCount(blocked || 0);
      if (h) setHost(h);
      if (typeof rules === "number" && rules > 0) setRulesCount(rules);
    };
  });

  return (
    <div style={{ width: "100%", height: "100%", background: "var(--bg-panel)" }}>
      <GShieldMenu
        enabled={enabled()}
        count={count()}
        host={host()}
        rulesCount={rulesCount()}
        onToggleSite={() => postIpc({ type: "toggle_gshield" })}
        onReload={() => {
          postIpc({ type: "reload" });
          postIpc({ type: "gshield_popup_close" });
        }}
        onEditFilters={() => {
          postIpc({ type: "open_filters" });
          postIpc({ type: "gshield_popup_close" });
        }}
        onClose={() => postIpc({ type: "gshield_popup_close" })}
      />
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <GShieldPopupApp />, root);
}
