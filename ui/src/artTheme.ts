// Derives a runtime accent theme from the current media artwork so the media
// player (island popup + toolbar pill) tints to match the album art.

const DEFAULT_ACCENT: [number, number, number] = [139, 92, 246];
const DEFAULT_ON_ACCENT = "#ffffff";

let generation = 0;

function clamp01(value: number): number {
  return Math.max(0, Math.min(1, value));
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = ((gn - bn) / d + (gn < bn ? 6 : 0)) / 6;
  else if (max === gn) h = ((bn - rn) / d + 2) / 6;
  else h = ((rn - gn) / d + 4) / 6;
  return [h, s, l];
}

function hueToRgb(p: number, q: number, t: number): number {
  let tt = t;
  if (tt < 0) tt += 1;
  if (tt > 1) tt -= 1;
  if (tt < 1 / 6) return p + (q - p) * 6 * tt;
  if (tt < 1 / 2) return q;
  if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
  return p;
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  if (s === 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  return [
    Math.round(hueToRgb(p, q, h + 1 / 3) * 255),
    Math.round(hueToRgb(p, q, h) * 255),
    Math.round(hueToRgb(p, q, h - 1 / 3) * 255),
  ];
}

function applyAccent(rgb: [number, number, number], onAccent: string) {
  const root = document.documentElement;
  root.style.setProperty("--np-accent-rgb", `${rgb[0]}, ${rgb[1]}, ${rgb[2]}`);
  root.style.setProperty("--np-accent", `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`);
  root.style.setProperty("--np-on-accent", onAccent);
}

export function resetArtTheme() {
  applyAccent(DEFAULT_ACCENT, DEFAULT_ON_ACCENT);
}

/** Loads the artwork image, extracts a vivid dominant tone, and updates CSS vars. */
export function applyArtworkThemeFromUrl(url: string | undefined | null) {
  const token = ++generation;
  if (!url || !/^https?:\/\//i.test(url)) {
    resetArtTheme();
    return;
  }
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.decoding = "async";
  img.onload = () => {
    if (token !== generation) return;
    try {
      const size = 24;
      const canvas = document.createElement("canvas");
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) {
        resetArtTheme();
        return;
      }
      ctx.drawImage(img, 0, 0, size, size);
      const pixels = ctx.getImageData(0, 0, size, size).data;
      let r = 0;
      let g = 0;
      let b = 0;
      let weightSum = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        const alpha = pixels[i + 3];
        if (alpha < 128) continue;
        const pr = pixels[i];
        const pg = pixels[i + 1];
        const pb = pixels[i + 2];
        const max = Math.max(pr, pg, pb);
        const min = Math.min(pr, pg, pb);
        if (max < 22 || min > 240) continue;
        const saturation = (max - min) / 255;
        const luminance = (0.2126 * pr + 0.7152 * pg + 0.0722 * pb) / 255;
        // Favor saturated, mid-bright pixels over dark/white areas.
        const weight = 0.35 + saturation * 1.8 + (1 - Math.abs(luminance - 0.5)) * 0.5;
        r += pr * weight;
        g += pg * weight;
        b += pb * weight;
        weightSum += weight;
      }
      if (weightSum === 0) {
        resetArtTheme();
        return;
      }
      let [h, s, l] = rgbToHsl(r / weightSum, g / weightSum, b / weightSum);
      s = clamp01(Math.max(s, 0.55));
      l = Math.min(0.66, Math.max(0.48, l));
      const accent = hslToRgb(h, s, l);
      const luminance =
        (0.2126 * accent[0] + 0.7152 * accent[1] + 0.0722 * accent[2]) / 255;
      applyAccent(accent, luminance > 0.62 ? "#0b0b0f" : "#ffffff");
    } catch {
      // Canvas can be tainted by CORS-disallowed artwork; fall back gracefully.
      resetArtTheme();
    }
  };
  img.onerror = () => {
    if (token === generation) resetArtTheme();
  };
  img.src = url;
}
