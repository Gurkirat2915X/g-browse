// Tiny physics-spring helper for imperative motion (FLIP / tab reorder) where
// pure CSS cannot preserve momentum. Mirrors the tokens in styles/motion.css.

export type SpringToken = "spatial-fast" | "spatial-default" | "spatial-slow";

const SPRINGS: Record<SpringToken, { zeta: number; stiffness: number; duration: number }> = {
  "spatial-fast": { zeta: 0.6, stiffness: 800, duration: 350 },
  "spatial-default": { zeta: 0.8, stiffness: 380, duration: 500 },
  "spatial-slow": { zeta: 0.8, stiffness: 200, duration: 650 },
};

const FALLBACK_EASING: Record<SpringToken, string> = {
  "spatial-fast": "cubic-bezier(0.34, 1.56, 0.64, 1)",
  "spatial-default": "cubic-bezier(0.34, 1.14, 0.64, 1)",
  "spatial-slow": "cubic-bezier(0.34, 1.14, 0.64, 1)",
};

export function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true
  );
}

/** Generates a CSS `linear()` spring easing curve for the given spring token. */
export function springLinear(
  zeta: number,
  stiffness: number,
  durationMs: number,
  samples = 30
): string {
  const w0 = Math.sqrt(stiffness);
  const wd = w0 * Math.sqrt(Math.max(0, 1 - zeta * zeta));
  const duration = durationMs / 1000;
  const valueAt = (t: number) => {
    if (zeta >= 0.999) {
      return 1 - (1 + w0 * t) * Math.exp(-w0 * t);
    }
    const env = Math.exp(-zeta * w0 * t);
    return 1 - env * (Math.cos(wd * t) + ((zeta * w0) / wd) * Math.sin(wd * t));
  };
  const end = valueAt(duration);
  const points: string[] = [];
  for (let i = 0; i <= samples; i++) {
    let y = i === 0 ? 0 : i === samples ? 1 : valueAt((duration * i) / samples) / end;
    points.push(y.toFixed(4).replace(/0+$/, "").replace(/\.$/, "") || "0");
  }
  return `linear(${points.join(", ")})`;
}

const cached = new Map<SpringToken, string>();

export function springEasing(token: SpringToken): string {
  const hit = cached.get(token);
  if (hit) return hit;
  const spec = SPRINGS[token];
  const curve = springLinear(spec.zeta, spec.stiffness, spec.duration);
  cached.set(token, curve);
  return curve;
}

export function springFallback(token: SpringToken): string {
  return FALLBACK_EASING[token];
}

export function springDuration(token: SpringToken): number {
  return SPRINGS[token].duration;
}
