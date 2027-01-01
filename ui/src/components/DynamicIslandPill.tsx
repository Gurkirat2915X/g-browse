import { Show } from "solid-js";
import { Music } from "lucide-solid";
import type { NowPlayingData } from "../ipc";

interface DynamicIslandPillProps {
  nowPlaying: NowPlayingData;
  bands?: number[];
  onClick: (e: MouseEvent) => void;
}

const PILL_BAND_INDICES = [0, 2, 3, 5] as const;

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
      class="inline-flex h-[26px] shrink-0 cursor-pointer items-center gap-1.5 rounded-full border border-white/10 bg-[#09090b] pr-2.5 pl-1 text-white shadow-sm transition-transform hover:scale-[1.03] active:scale-[0.98]"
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

      <span class="flex h-3.5 items-center gap-[2px]" aria-hidden="true">
        {PILL_BAND_INDICES.map((bandIdx) => (
          <span
            class="h-3.5 w-[2px] origin-center rounded-full bg-white transition-transform duration-75 ease-out"
            style={{ transform: `scaleY(${barScale(bandIdx).toFixed(3)})` }}
          />
        ))}
      </span>
    </button>
  );
}
