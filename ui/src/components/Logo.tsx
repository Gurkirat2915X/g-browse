export function Logo() {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" aria-hidden="true">
      <defs>
        <linearGradient id="gb-bg" x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stop-color="#38bdf8" />
          <stop offset="50%" stop-color="#3b82f6" />
          <stop offset="100%" stop-color="#6366f1" />
        </linearGradient>
        <clipPath id="gb-globe-clip">
          <circle cx="64" cy="64" r="38" />
        </clipPath>
        <clipPath id="gb-sq-clip">
          <rect x="6" y="6" width="116" height="116" rx="30" />
        </clipPath>
      </defs>
      <rect x="6" y="6" width="116" height="116" rx="30" fill="url(#gb-bg)" />
      <circle
        cx="48"
        cy="40"
        r="44"
        fill="#ffffff"
        fill-opacity="0.08"
        clip-path="url(#gb-sq-clip)"
      />
      <g
        clip-path="url(#gb-globe-clip)"
        fill="none"
        stroke="#ffffff"
        stroke-opacity="0.42"
        stroke-width="3.2"
      >
        <ellipse cx="64" cy="64" rx="18" ry="38" />
        <line x1="26" y1="64" x2="102" y2="64" />
        <path d="M30 46 Q64 56 98 46" />
        <path d="M30 82 Q64 72 98 82" />
      </g>
      <path
        d="M91.5 39.5 A38 38 0 1 0 102 64 H64"
        fill="none"
        stroke="#ffffff"
        stroke-width="11"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  );
}
