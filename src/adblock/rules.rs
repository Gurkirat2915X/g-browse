//! Built-in G-block rules: ad/tracker domains, URL patterns, cosmetic CSS, and YouTube scriptlet.

/// Common ad networks, trackers, telemetry, and pop-up domains.
pub const DEFAULT_BLOCKED_DOMAINS: &[&str] = &[
    // Google / YouTube ads & tracking
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagservices.com",
    "googletagmanager.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    "tpc.googlesyndication.com",
    "ads.youtube.com",
    "s.youtube.com",
    "youtube-ad.googleapis.com",
    // Major ad exchanges & networks
    "adnxs.com",
    "adsrvr.org",
    "advertising.com",
    "amazon-adsystem.com",
    "casalemedia.com",
    "criteo.com",
    "criteo.net",
    "demdex.net",
    "exoclick.com",
    "flashtalking.com",
    "indexww.com",
    "lijit.com",
    "media.net",
    "moatads.com",
    "openx.net",
    "outbrain.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "pubmatic.com",
    "quantserve.com",
    "revcontent.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "serving-sys.com",
    "sharethrough.com",
    "smartadserver.com",
    "spotxchange.com",
    "taboola.com",
    "tapad.com",
    "teads.tv",
    "triplelift.com",
    "yieldmo.com",
    "zedo.com",
    // Trackers & analytics
    "2mdn.net",
    "addthis.com",
    "adsafeprotected.com",
    "amplitude.com",
    "bat.bing.com",
    "branch.io",
    "chartbeat.com",
    "clicktale.net",
    "comscore.com",
    "connect.facebook.net",
    "crazyegg.com",
    "fullstory.com",
    "hotjar.com",
    "krxd.net",
    "mixpanel.com",
    "mouseflow.com",
    "newrelic.com",
    "nr-data.net",
    "omtrdc.net",
    "onesignal.com",
    "pixel.advertising.com",
    "segment.io",
    "sentry.io",
    "statcounter.com",
];

/// Substrings anchored on URL paths commonly used for serving ads & beacons.
pub const DEFAULT_BLOCKED_PATTERNS: &[&str] = &[
    "/pagead/",
    "/api/stats/ads",
    "/api/stats/atr",
    "/ptracking?",
    "/get_midroll_info",
    "/youtubei/v1/player/ad_break",
    "/pcs/activeview",
    "/generate_204?ad",
    "/adserver/",
    "/adview?",
    "/ads/ga-audiences",
    "/ads/measurement",
    "/popunder",
    "/prebid",
    "/gpt.js",
    "/adsbygoogle.js",
    "google_ad_client=",
    "doubleclick.net/gampad",
    "facebook.com/tr?",
    "tiktok.com/api/v1/pixel",
];

/// Cosmetic CSS + YouTube scriptlet shield injected before page scripts execute.
/// Uses domain gating so site-specific logic only activates on YouTube.
pub const COSMETIC_AND_SCRIPTLET_JS: &str = r#"
(() => {
  if (window.__gblockInjected) return;
  window.__gblockInjected = true;

  const host = (location.hostname || "").toLowerCase();
  const isAllowed = (list) => Array.isArray(list) && list.some((d) => host === d || host.endsWith("." + d));
  if (isAllowed(window.__gblockAllowlist)) return;

  // --- Layer 2: Cosmetic CSS hiding ---
  const COSMETIC_CSS = `
    ytd-ad-slot-renderer,
    ytd-banner-promo-renderer,
    ytd-statement-banner-renderer,
    ytd-in-feed-ad-layout-renderer,
    ytd-promoted-sparkles-web-renderer,
    ytd-promoted-sparkles-text-search-renderer,
    ytd-promoted-video-renderer,
    ytd-display-ad-renderer,
    ytd-companion-slot-renderer,
    ytd-action-companion-ad-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-masthead-ad-v3-renderer,
    #masthead-ad,
    #player-ads,
    .ytp-ad-overlay-container,
    .ytp-ad-image-overlay,
    .ytp-ad-text-overlay,
    .ytp-ad-progress-list,
    .ytd-merch-shelf-renderer,
    .adsbygoogle,
    ins.adsbygoogle,
    [id^="google_ads_"],
    [id^="div-gpt-ad-"],
    [data-ad-slot],
    [data-google-query-id] {
      display: none !important;
    }
  `;

  const injectStyle = () => {
    const root = document.head || document.documentElement;
    if (!root || document.getElementById("__gblock-style")) return;
    const style = document.createElement("style");
    style.id = "__gblock-style";
    style.textContent = COSMETIC_CSS;
    root.appendChild(style);
  };

  if (document.documentElement) {
    injectStyle();
  } else {
    document.addEventListener("DOMContentLoaded", injectStyle, { once: true });
  }

  // --- Layer 3: YouTube ad scriptlets ---
  if (host === "youtube.com" || host.endsWith(".youtube.com")) {
    const stripAds = (obj) => {
      if (!obj || typeof obj !== "object") return obj;
      if ("adPlacements" in obj) obj.adPlacements = [];
      if ("playerAds" in obj) obj.playerAds = [];
      if ("adSlots" in obj) obj.adSlots = [];
      if ("adBreakHeartbeatParams" in obj) delete obj.adBreakHeartbeatParams;
      if (obj.playerResponse && typeof obj.playerResponse === "object") {
        stripAds(obj.playerResponse);
      }
      return obj;
    };

    // Wrap JSON.parse so player responses never contain ad placements.
    const origParse = JSON.parse;
    JSON.parse = function (...args) {
      const result = origParse.apply(this, args);
      try {
        stripAds(result);
      } catch (_) {}
      return result;
    };

    // Also guard Response.prototype.json for fetch-based player updates.
    if (typeof Response !== "undefined" && Response.prototype.json) {
      const origJson = Response.prototype.json;
      Response.prototype.json = function () {
        return origJson.call(this).then((data) => {
          try {
            stripAds(data);
          } catch (_) {}
          return data;
        });
      };
    }

    // Fallback: if an in-stream ad segment still appears, mute/fast-forward & click Skip.
    const skipIfAdShowing = () => {
      const player = document.querySelector(".html5-video-player");
      if (!player) return;

      const skipBtn = document.querySelector(
        ".ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern"
      );
      if (skipBtn) {
        skipBtn.click();
      }

      if (player.classList.contains("ad-showing") || player.classList.contains("ad-interrupting")) {
        const video = player.querySelector("video");
        if (video) {
          video.muted = true;
          if (Number.isFinite(video.duration) && video.duration > 0) {
            video.currentTime = video.duration;
          }
          video.playbackRate = 16;
        }
      }
    };

    const startObserver = () => {
      setInterval(skipIfAdShowing, 350);
    };

    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", startObserver, { once: true });
    } else {
      startObserver();
    }
  }
})();
"#;
