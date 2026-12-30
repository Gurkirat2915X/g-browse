import { createSignal, onCleanup, onMount } from "solid-js";
import { render } from "solid-js/web";
import { DynamicIslandMenu } from "./components/DynamicIslandMenu";
import { postIpc, type NowPlayingData } from "./ipc";
import "./styles/theme.css";
import "./styles/toolbar.css";

function IslandPopupApp() {
  const [data, setData] = createSignal<NowPlayingData>({
    is_playing: false,
    tab_id: 0,
    title: "",
    artist: "",
    artwork: "",
    is_muted: false,
  });

  const [bands, setBands] = createSignal<number[]>([0.2, 0.35, 0.5, 0.4, 0.3, 0.2]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") postIpc({ type: "island_popup_close" });
  };
  const onBlur = () => postIpc({ type: "island_popup_close" });

  onMount(() => {
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);
    window.__gbrowseSetNowPlaying = (payload) => {
      if (payload) setData(payload);
    };
    window.__gbrowseSetAudioBands = (next) => {
      if (Array.isArray(next)) setBands(next);
    };
  });

  onCleanup(() => {
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("blur", onBlur);
  });

  return (
    <div class="h-full w-full bg-transparent">
      <DynamicIslandMenu
        data={data()}
        bands={bands()}
        onMedia={(cmd) => postIpc({ type: "island_media", cmd })}
        onToggleMute={() => {
          const id = data().tab_id;
          if (id) postIpc({ type: "toggle_mute", id });
        }}
        onJumpToTab={() => {
          const id = data().tab_id;
          if (id) postIpc({ type: "select_tab", id });
          postIpc({ type: "island_popup_close" });
        }}
      />
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  render(() => <IslandPopupApp />, root);
}
