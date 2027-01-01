import { Show } from "solid-js";
import { Music } from "lucide-solid";
import type { NowPlayingData } from "../ipc";

interface DynamicIslandPillProps {
  nowPlaying: NowPlayingData;
  bands?: number[];
  onClick: (e: MouseEvent) => void;
}

const PILL_BAND_INDICES = [0, 1, 2, 3, 4, 5] as const;

export function DynamicIslandPill(props: DynamicIslandPillProps) {
  const barScale = (bandIdx: number) => {
    if (!props.nowPlaying.is_playing) return 0.22;
    const raw = props.bands?.[bandIdx] ?? 0;
    const clamped = Math.max(0, Math.min(1, raw));
    return 0.22 + clamped * 0.78;
  };

  return (
    <button
      type="button"
      data-popup-toggle="true"
      class="motion-pop-in motion-press inline-flex h-[26px] shrink-0 cursor-pointer items-center gap-1.5 rounded-full border pr-2.5 pl-1 text-white shadow-sm"
      style={{
        "border-color": "rgba(var(--np-accent-rgb, 139, 92, 246), 0.55)",
        background:
          "linear-gradient(135deg, rgba(var(--np-accent-rgb, 139, 92, 246), 0.3), rgba(9, 9, 11, 0.96))",
        "box-shadow": "0 2px 10px rgba(var(--np-accent-rgb, 139, 92, 246), 0.25)",
      }}
      title={
        props.nowPlaying.is_playing
          ? props.nowPlaying.title
            ? `Now Playing: ${props.nowPlaying.title}`
            : "Now Playing — click to expand"
          : props.nowPlaying.title
            ? `Paused: ${props.nowPlaying.title}`
            : "Paused — click to expand"
      }
      onClick={props.onClick}
    >
      <Show
        when={props.nowPlaying.artwork}
        fallback={
          <span class="inline-flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-white/15 text-white/90">
            <Music size={10} stroke-width={2.2} />
          </span>
        }
      >
        <img
          src={props.nowPlaying.artwork}
          alt=""
          class="h-[18px] w-[18px] shrink-0 rounded-[5px] object-cover"
        />
      </Show>

      <span
        class="flex h-3.5 items-center gap-[3px]"
        aria-hidden="true"
        data-pill-waveform={PILL_BAND_INDICES.length}
      >
        {PILL_BAND_INDICES.map((bandIdx) => (
          <span
            class="h-3 w-[2px] origin-center rounded-full transition-transform duration-75 ease-out"
            style={{
              transform: `scaleY(${barScale(bandIdx).toFixed(3)})`,
              background: "rgb(var(--np-accent-rgb, 139, 92, 246))",
            }}
          />
        ))}
      </span>
    </button>
  );
}
