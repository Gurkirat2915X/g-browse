// Generates assets/icon-incognito-64.rgba from assets/icon-64.rgba by
// hue-rotating the blue brand gradient to the violet/purple incognito palette
// (matching the incognito UI's violet -> purple gradient). Run with:
//   bun scripts/make-incognito-icon.mjs
import fs from "node:fs";

const SIZE = 64;
const HUE_SHIFT_DEG = 65;

const rgbToHsl = (r, g, b) => {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
  }
  return [h, s, l];
};

const hueToRgb = (p, q, t) => {
  if (t < 0) t += 1;
  if (t > 1) t -= 1;
  if (t < 1 / 6) return p + (q - p) * 6 * t;
  if (t < 1 / 2) return q;
  if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
  return p;
};

const hslToRgb = (h, s, l) => {
  if (s === 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const hk = h / 360;
  return [
    Math.round(hueToRgb(p, q, hk + 1 / 3) * 255),
    Math.round(hueToRgb(p, q, hk) * 255),
    Math.round(hueToRgb(p, q, hk - 1 / 3) * 255),
  ];
};

const src = fs.readFileSync("assets/icon-64.rgba");
if (src.length !== SIZE * SIZE * 4) {
  throw new Error(`unexpected icon-64.rgba size: ${src.length}`);
}
const out = Buffer.alloc(src.length);
let shifted = 0;
for (let i = 0; i < src.length; i += 4) {
  const r = src[i];
  const g = src[i + 1];
  const b = src[i + 2];
  const a = src[i + 3];
  let [h, s, l] = rgbToHsl(r, g, b);
  if (a > 0 && s > 0.15) {
    h = (h + HUE_SHIFT_DEG) % 360;
    // Nudge saturation slightly so the purple reads clearly at small sizes.
    s = Math.min(1, s * 1.04);
    const [nr, ng, nb] = hslToRgb(h, s, l);
    out[i] = nr;
    out[i + 1] = ng;
    out[i + 2] = nb;
    out[i + 3] = a;
    shifted++;
  } else {
    out[i] = r;
    out[i + 1] = g;
    out[i + 2] = b;
    out[i + 3] = a;
  }
}
fs.writeFileSync("assets/icon-incognito-64.rgba", out);
console.log(
  `wrote assets/icon-incognito-64.rgba (${out.length} bytes, ${shifted} pixels hue-shifted +${HUE_SHIFT_DEG}deg)`,
);
