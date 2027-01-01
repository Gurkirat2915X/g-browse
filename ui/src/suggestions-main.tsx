import "./theme";
import { Show, createSignal, onMount } from "solid-js";
import { render } from "solid-js/web";
import { Suggestions } from "./components/Suggestions";
import { postIpc, type SuggestionsViewPayload } from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

if (window.__gbrowseInitialIncognito) {
  document.documentElement.dataset.incognito = "true";
}

function SuggestionsPopupApp() {
  const [view, setView] = createSignal<SuggestionsViewPayload>({
    items: [],
    query: "",
    selected_index: -1,
    opening: false,
    closing: false,
  });

  onMount(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    window.__gbrowseSetSuggestionsView = (payload) => {
      if (payload) setView(payload);
    };
    postIpc({ type: "request_suggestions_view" });
  });

  return (
    <Show when={view().items.length > 0}>
      <div
        class="motion-expand"
        classList={{
          "motion-open": view().opening && !view().closing,
          "motion-closing": view().closing,
        }}
      >
        <Suggestions
          items={view().items}
          selectedIndex={view().selected_index}
          query={view().query}
          engineName={view().engine_name}
          onPick={(url) => postIpc({ type: "suggestions_pick", url })}
          onHover={(index) => postIpc({ type: "suggestions_hover", index })}
          onDelete={(item) =>
            postIpc({
              type: "suggestions_delete",
              url: item.url,
              kind: item.kind,
            })
          }
        />
      </div>
    </Show>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <SuggestionsPopupApp />, root);
}
