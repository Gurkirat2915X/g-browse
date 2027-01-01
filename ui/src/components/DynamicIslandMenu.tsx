import { Show } from "solid-js";
import {
  ExternalLink,
  Music,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from "lucide-solid";
import type { NowPlayingData } from "../ipc";

interface DynamicIslandMenuProps {
  data: NowPlayingData;
  bands: number[];
  onMedia: (cmd: "play" | "pause" | "next" | "prev") => void;
  onToggleMute: () => void;
  onJumpToTab: () => void;
}

const MENU_BAND_COUNT = 6;

export function DynamicIslandMenu(props: DynamicIslandMenuProps) {
  const barScale = (idx: number) => {
    if (!props.data.is_playing) return 0.18;
    const raw = props.bands[idx] ?? 0;
    const clamped = Math.max(0, Math.min(1, raw));
    return 0.18 + clamped * 0.82;
  };
  return (
    <div class="popup-surface relative flex h-full w-full flex-col justify-between overflow-hidden rounded-[18px] border border-white/15 bg-[#0b0b0f] p-3.5 text-white shadow-2xl">
      {/* Blurred album-art ambient backdrop */}
      <Show when={props.data.artwork}>
        <img
          src={props.data.artwork}
          alt=""
          aria-hidden="true"
          class="pointer-events-none absolute -inset-6 h-[calc(100%+48px)] w-[calc(100%+48px)] scale-125 object-cover opacity-55 blur-2xl saturate-150"
        />
      </Show>
      <div class="pointer-events-none absolute inset-0 bg-gradient-to-b from-black/35 via-black/55 to-black/80" />

      {/* Top row: artwork, title/artist, waveform */}
      <div class="relative z-10 flex items-center gap-3">
        <Show
          when={props.data.artwork}
          fallback={
            <div class="flex h-14 w-14 shrink-0 items-center justify-center rounded-xl bg-white/15 text-white/90 shadow-lg">
              <Music size={22} stroke-width={2} />
            </div>
          }
        >
          <img
            src={props.data.artwork}
            alt=""
            class="h-14 w-14 shrink-0 rounded-xl object-cover shadow-lg ring-1 ring-white/15"
          />
        </Show>

        <div class="flex min-w-0 flex-1 flex-col gap-0.5">
          <span class="truncate text-[14px] font-bold leading-snug text-white">
            {props.data.title || "Playing media"}
          </span>
          <span class="truncate text-[12px] text-white/75">
            {props.data.artist || "G-browse"}
          </span>
        </div>

        <span class="flex h-6 shrink-0 items-center gap-[2.5px] pl-1" aria-hidden="true">
          {Array.from({ length: MENU_BAND_COUNT }, (_, i) => (
            <span
              class="h-6 w-[2.5px] origin-center rounded-full bg-white/90 transition-transform duration-75 ease-out"
              style={{ transform: `scaleY(${barScale(i).toFixed(3)})` }}
            />
          ))}
        </span>
      </div>

      {/* Bottom row: media playback controls */}
      <div class="relative z-10 flex items-center justify-between pt-2">
        <button
          type="button"
          class="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/85 transition-colors hover:bg-white/20 hover:text-white"
          title={props.data.is_muted ? "Unmute tab" : "Mute tab"}
          onClick={props.onToggleMute}
        >
          {props.data.is_muted ? (
            <VolumeX size={15} stroke-width={2} />
          ) : (
            <Volume2 size={15} stroke-width={2} />
          )}
        </button>

        <div class="flex items-center gap-2">
          <button
            type="button"
            class="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full bg-transparent text-white/90 transition-colors hover:bg-white/15 hover:text-white"
            title="Previous"
            onClick={() => props.onMedia("prev")}
          >
            <SkipBack size={18} stroke-width={2} fill="currentColor" />
          </button>

          <button
            type="button"
            class="inline-flex h-10 w-10 cursor-pointer items-center justify-center rounded-full bg-white text-black shadow-md transition-transform hover:scale-105 active:scale-95"
            title={props.data.is_playing ? "Pause" : "Play"}
            onClick={() => props.onMedia(props.data.is_playing ? "pause" : "play")}
          >
            {props.data.is_playing ? (
              <Pause size={18} stroke-width={2.2} fill="currentColor" />
            ) : (
              <Play size={18} stroke-width={2.2} fill="currentColor" />
            )}
          </button>

          <button
            type="button"
            class="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full bg-transparent text-white/90 transition-colors hover:bg-white/15 hover:text-white"
            title="Next"
            onClick={() => props.onMedia("next")}
          >
            <SkipForward size={18} stroke-width={2} fill="currentColor" />
          </button>
        </div>

        <button
          type="button"
          class="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/85 transition-colors hover:bg-white/20 hover:text-white"
          title="Go to playing tab"
          onClick={props.onJumpToTab}
        >
          <ExternalLink size={14} stroke-width={2} />
        </button>
      </div>
    </div>
  );
}
