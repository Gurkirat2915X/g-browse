//! Fingerprinting protection (LibreWolf-style): global mode, per-origin
//! exceptions and the document-start hardening script.

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FingerprintMode {
    Off,
    Standard,
    Strict,
}

impl FingerprintMode {
    pub fn as_str(self) -> &'static str {
        match self {
            FingerprintMode::Off => "off",
            FingerprintMode::Standard => "standard",
            FingerprintMode::Strict => "strict",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "off" => Some(FingerprintMode::Off),
            "standard" => Some(FingerprintMode::Standard),
            "strict" => Some(FingerprintMode::Strict),
            _ => None,
        }
    }
}

/// Builds the config consumed by the injected script.
pub fn config_json(mode: FingerprintMode, exceptions: &[String]) -> Value {
    json!({
        "mode": mode.as_str(),
        "exceptions": exceptions,
    })
}

const INSTALLER_JS: &str = r#"(() => {
  if (window.__gbrowsePrivacyInstalled) return;
  window.__gbrowsePrivacyInstalled = true;
  if (!window.__gbrowsePrivacyConfig) {
    window.__gbrowsePrivacyConfig = __PRIVACY_CONFIG__;
  }
  const cfg = () => window.__gbrowsePrivacyConfig || { mode: "off", exceptions: [] };
  const active = () => {
    const c = cfg();
    if (!c || c.mode === "off") return false;
    const proto = location.protocol;
    if (proto !== "http:" && proto !== "https:") return false;
    try {
      const list = c.exceptions || [];
      for (let i = 0; i < list.length; i++) {
        if (list[i] === location.origin) return false;
      }
      return true;
    } catch (_) {
      return false;
    }
  };
  const strict = () => cfg().mode === "strict";
  const defineValue = (obj, prop, desc) => {
    try { Object.defineProperty(obj, prop, desc); } catch (_) {}
  };
  const wrapMethod = (obj, prop, handler) => {
    try {
      const orig = obj && obj[prop];
      if (typeof orig !== "function") return;
      const proxied = new Proxy(orig, {
        apply(target, thisArg, args) {
          return handler(target, thisArg, args);
        },
      });
      defineValue(obj, prop, { value: proxied, writable: true, configurable: true });
    } catch (_) {}
  };
  const overrideGetter = (obj, prop, getter) => {
    try {
      const desc = Object.getOwnPropertyDescriptor(obj, prop);
      if (!desc || typeof desc.get !== "function") return;
      const origGet = desc.get;
      defineValue(obj, prop, {
        configurable: true,
        enumerable: desc.enumerable,
        get() {
          try {
            if (!active()) return origGet.call(this);
            return getter.call(this, origGet.call(this));
          } catch (_) {
            return origGet.call(this);
          }
        },
      });
    } catch (_) {}
  };
  const seedFor = () => {
    let h = 2166136261 >>> 0;
    const s = location.origin + "|gbrowse-fp";
    for (let i = 0; i < s.length; i++) {
      h ^= s.charCodeAt(i);
      h = Math.imul(h, 16777619) >>> 0;
    }
    return h >>> 0;
  };
  const noiseImageData = (img, seed) => {
    const d = img.data;
    for (let i = 0; i < d.length; i += 4) {
      let x = (seed ^ Math.imul(i + 1, 2654435761)) >>> 0;
      x ^= x >>> 15;
      x = Math.imul(x, 2246822519) >>> 0;
      x ^= x >>> 13;
      const delta = (x & 1) === 0 ? -1 : 1;
      if (d[i + 3] !== 0) {
        d[i] = Math.max(0, Math.min(255, d[i] + delta));
        d[i + 1] = Math.max(0, Math.min(255, d[i + 1] + (((x >>> 1) & 1) ? 1 : -1)));
        d[i + 2] = Math.max(0, Math.min(255, d[i + 2] + (((x >>> 2) & 1) ? 1 : -1)));
      }
    }
  };

  // ---- Canvas readback -------------------------------------------------
  const canvasProto = window.HTMLCanvasElement && HTMLCanvasElement.prototype;
  const ctx2dProto = window.CanvasRenderingContext2D && CanvasRenderingContext2D.prototype;
  const offscreenProto = window.OffscreenCanvasRenderingContext2D && OffscreenCanvasRenderingContext2D.prototype;
  const originalGetImageData = ctx2dProto && ctx2dProto.getImageData;
  const originalOffscreenGetImageData = offscreenProto && offscreenProto.getImageData;

  const patchGetImageData = (proto, original) => {
    if (!proto || typeof original !== "function") return;
    wrapMethod(proto, "getImageData", (target, thisArg, args) => {
      const res = Reflect.apply(target, thisArg, args);
      if (!active()) return res;
      if (strict()) {
        try { return new ImageData(res.width, res.height); } catch (_) { return res; }
      }
      noiseImageData(res, seedFor());
      return res;
    });
  };
  patchGetImageData(ctx2dProto, originalGetImageData);
  patchGetImageData(offscreenProto, originalOffscreenGetImageData);

  const makeReadbackCanvas = (source) => {
    const doc = document;
    let tmp;
    if (source instanceof HTMLCanvasElement && doc) {
      tmp = doc.createElement("canvas");
      tmp.width = source.width;
      tmp.height = source.height;
    } else if (window.OffscreenCanvas) {
      tmp = new OffscreenCanvas(source.width, source.height);
    } else {
      return null;
    }
    if (!strict()) {
      const ctx = tmp.getContext("2d");
      const getImg = originalGetImageData;
      if (!ctx || typeof getImg !== "function") return null;
      ctx.drawImage(source, 0, 0);
      const img = getImg.call(ctx, 0, 0, tmp.width, tmp.height);
      noiseImageData(img, seedFor());
      ctx.putImageData(img, 0, 0);
    }
    return tmp;
  };

  if (canvasProto) {
    wrapMethod(canvasProto, "toDataURL", (target, thisArg, args) => {
      if (!active()) return Reflect.apply(target, thisArg, args);
      try {
        const tmp = makeReadbackCanvas(thisArg);
        if (!tmp) return Reflect.apply(target, thisArg, args);
        return Reflect.apply(target, tmp, args);
      } catch (_) {
        return Reflect.apply(target, thisArg, args);
      }
    });
    wrapMethod(canvasProto, "toBlob", (target, thisArg, args) => {
      if (!active()) return Reflect.apply(target, thisArg, args);
      try {
        const tmp = makeReadbackCanvas(thisArg);
        if (!tmp) return Reflect.apply(target, thisArg, args);
        return Reflect.apply(target, tmp, args);
      } catch (_) {
        return Reflect.apply(target, thisArg, args);
      }
    });
    wrapMethod(canvasProto, "getContext", (target, thisArg, args) => {
      if (active() && strict() && /webgl/i.test(String(args[0]))) return null;
      return Reflect.apply(target, thisArg, args);
    });
  }
  if (window.OffscreenCanvas) {
    wrapMethod(OffscreenCanvas.prototype, "convertToBlob", (target, thisArg, args) => {
      if (!active()) return Reflect.apply(target, thisArg, args);
      try {
        const tmp = makeReadbackCanvas(thisArg);
        if (!tmp) return Reflect.apply(target, thisArg, args);
        return Reflect.apply(target, tmp, args);
      } catch (_) {
        return Reflect.apply(target, thisArg, args);
      }
    });
    wrapMethod(OffscreenCanvas.prototype, "getContext", (target, thisArg, args) => {
      if (active() && strict() && /webgl/i.test(String(args[0]))) return null;
      return Reflect.apply(target, thisArg, args);
    });
  }

  // ---- WebGL -----------------------------------------------------------
  for (const proto of [
    window.WebGLRenderingContext && WebGLRenderingContext.prototype,
    window.WebGL2RenderingContext && WebGL2RenderingContext.prototype,
  ]) {
    if (!proto) continue;
    wrapMethod(proto, "getParameter", (target, thisArg, args) => {
      const value = Reflect.apply(target, thisArg, args);
      if (!active()) return value;
      const p = args[0];
      if (p === 37445) return "G-browse";
      if (p === 37446) return "G-browse WebGL";
      if (p === 7936) return "WebKit WebGL";
      return value;
    });
    wrapMethod(proto, "getSupportedExtensions", (target, thisArg, args) => {
      const list = Reflect.apply(target, thisArg, args);
      if (!active() || !strict() || !Array.isArray(list)) return list;
      return list.filter((e) => e !== "WEBGL_debug_renderer_info");
    });
  }

  // ---- Offline audio fingerprinting ------------------------------------
  if (window.OfflineAudioContext) {
    wrapMethod(OfflineAudioContext.prototype, "startRendering", (target, thisArg, args) => {
      const result = Reflect.apply(target, thisArg, args);
      if (!active() || !result || typeof result.then !== "function") return result;
      const seed = seedFor();
      return result.then((buffer) => {
        try {
          if (buffer && buffer.numberOfChannels > 0) {
            for (let ch = 0; ch < buffer.numberOfChannels; ch++) {
              const data = buffer.getChannelData(ch);
              for (let i = 0; i < data.length; i += 11) {
                let x = (seed ^ Math.imul(i + 3, 2654435761)) >>> 0;
                x ^= x >>> 16;
                x = Math.imul(x, 2246822519) >>> 0;
                const delta = ((x & 7) - 3) * 1e-7;
                data[i] = data[i] + delta;
              }
            }
          }
        } catch (_) {}
        return buffer;
      });
    });
  }

  // ---- Navigator / hardware / UA / client hints ------------------------
  const navProto = window.Navigator && Navigator.prototype;
  if (navProto) {
    const initialUA = (() => { try { return navigator.userAgent || ""; } catch (_) { return ""; } })();
    const majorMatch = /Chrome\/(\d+)/.exec(initialUA);
    const major = majorMatch ? majorMatch[1] : "120";
    overrideGetter(navProto, "hardwareConcurrency", () => 8);
    overrideGetter(navProto, "deviceMemory", () => 8);
    overrideGetter(navProto, "maxTouchPoints", () => 0);
    overrideGetter(navProto, "platform", () => "Win32");
    overrideGetter(navProto, "language", (orig) => (strict() ? "en-US" : orig));
    overrideGetter(navProto, "languages", (orig) => (strict() ? ["en-US"] : orig));
    overrideGetter(navProto, "connection", () => ({
      effectiveType: "4g",
      rtt: 50,
      downlink: 10,
      saveData: false,
      onchange: null,
    }));
    const brands = [
      { brand: "Google Chrome", version: major },
      { brand: "Chromium", version: major },
      { brand: "Not_A Brand", version: "24" },
    ];
    overrideGetter(navProto, "userAgentData", () => {
      const data = {
        brands: brands.map((b) => ({ brand: b.brand, version: b.version })),
        mobile: false,
        platform: "Windows",
        getHighEntropyValues: (hints) => {
          const result = {
            architecture: "x86",
            bitness: "64",
            brands: brands.map((b) => ({ brand: b.brand, version: b.version })),
            fullVersionList: brands.map((b) => ({ brand: b.brand, version: `${b.version}.0.0.0` })),
            mobile: false,
            model: "",
            platform: "Windows",
            platformVersion: "10.0.0",
            uaFullVersion: `${major}.0.0.0`,
          };
          if (Array.isArray(hints)) {
            for (const key of Object.keys(result)) {
              if (!hints.includes(key) && key !== "brands" && key !== "mobile" && key !== "platform") {
                delete result[key];
              }
            }
          }
          return Promise.resolve(result);
        },
        toJSON() {
          return { brands: this.brands, mobile: this.mobile, platform: this.platform };
        },
      };
      return data;
    });
    wrapMethod(navProto, "getBattery", (target, thisArg, args) => {
      if (active()) return Promise.reject(new DOMException("Battery API disabled", "NotAllowedError"));
      return Reflect.apply(target, thisArg, args);
    });
    wrapMethod(navProto, "queryLocalFonts", (target, thisArg, args) => {
      if (active()) return Promise.reject(new DOMException("Local font access disabled", "NotAllowedError"));
      return Reflect.apply(target, thisArg, args);
    });
  }

  // ---- Screen metrics --------------------------------------------------
  const screenProto = window.Screen && Screen.prototype;
  if (screenProto) {
    overrideGetter(screenProto, "width", () => 1920);
    overrideGetter(screenProto, "height", () => 1080);
    overrideGetter(screenProto, "availWidth", () => 1920);
    overrideGetter(screenProto, "availHeight", () => 1040);
    overrideGetter(screenProto, "colorDepth", () => 24);
    overrideGetter(screenProto, "pixelDepth", () => 24);
  }

  // ---- Media device enumeration ---------------------------------------
  if (navigator.mediaDevices) {
    const mdProto = Object.getPrototypeOf(navigator.mediaDevices);
    wrapMethod(mdProto, "enumerateDevices", (target, thisArg, args) => {
      const result = Reflect.apply(target, thisArg, args);
      if (!active() || !result || typeof result.then !== "function") return result;
      return result.then((devices) => {
        try {
          if (!Array.isArray(devices) || devices.length === 0) return devices;
          // Once the user grants permission, labels are populated; keep real
          // devices so calls (e.g. Discord) can select them.
          const anyLabel = devices.some((d) => d && typeof d.label === "string" && d.label.length > 0);
          if (anyLabel) return devices;
          const seen = new Set();
          const out = [];
          for (const d of devices) {
            const kind = d && d.kind ? d.kind : "unknown";
            if (seen.has(kind)) continue;
            seen.add(kind);
            out.push({
              deviceId: "gbrowse-" + kind,
              kind,
              label: "",
              groupId: "",
              toJSON() { return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId }; },
            });
          }
          return out;
        } catch (_) {
          return devices;
        }
      });
    });
  }

  // ---- Strict-only: timezone, locale, speech voices --------------------
  wrapMethod(Date.prototype, "getTimezoneOffset", (target, thisArg, args) => {
    if (active() && strict()) return 0;
    return Reflect.apply(target, thisArg, args);
  });
  if (window.Intl && Intl.DateTimeFormat) {
    wrapMethod(Intl.DateTimeFormat.prototype, "resolvedOptions", (target, thisArg, args) => {
      const opts = Reflect.apply(target, thisArg, args);
      if (active() && strict()) {
        try {
          opts.timeZone = "UTC";
          opts.locale = "en-US";
        } catch (_) {}
      }
      return opts;
    });
  }
  if (window.SpeechSynthesis) {
    wrapMethod(SpeechSynthesis.prototype, "getVoices", (target, thisArg, args) => {
      if (active() && strict()) return [];
      return Reflect.apply(target, thisArg, args);
    });
  }
})();
"#;

/// Document-start script that installs all wrappers and seeds the config.
pub fn init_script(mode: FingerprintMode, exceptions: &[String]) -> String {
    let config =
        serde_json::to_string(&config_json(mode, exceptions)).unwrap_or_else(|_| "{}".into());
    format!(
        "window.__gbrowsePrivacyConfig = {config};\n{}",
        INSTALLER_JS.replace("__PRIVACY_CONFIG__", &config)
    )
}

/// Pushes a new config into an open tab immediately and registers it for
/// future documents in that WebView.
pub fn push_config(wv: &wry::WebView, mode: FingerprintMode, exceptions: &[String]) {
    let config =
        serde_json::to_string(&config_json(mode, exceptions)).unwrap_or_else(|_| "{}".into());
    let _ = wv.evaluate_script(&format!("window.__gbrowsePrivacyConfig = {config};"));
    #[cfg(target_os = "windows")]
    {
        use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
        use windows_core::PCWSTR;
        use wry::WebViewExtWindows;
        let script = format!("window.__gbrowsePrivacyConfig = {config};");
        let wide: Vec<u16> = script.encode_utf16().chain(std::iter::once(0)).collect();
        let noop =
            AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = wv
                .webview()
                .AddScriptToExecuteOnDocumentCreated(PCWSTR(wide.as_ptr()), &noop);
        }
    }
}

/// Builds a generic Chrome-compatible Windows User-Agent matching the actual
/// WebView2 runtime major version, without the embedded browser brand token.
pub fn generic_user_agent() -> Option<String> {
    use std::sync::OnceLock;
    static CACHED: OnceLock<Option<String>> = OnceLock::new();
    CACHED.get_or_init(compute_generic_user_agent).clone()
}

fn compute_generic_user_agent() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
        use windows_core::PWSTR;
        let mut ptr = PWSTR::null();
        unsafe {
            if GetAvailableCoreWebView2BrowserVersionString(windows_core::PCWSTR::null(), &mut ptr)
                .is_ok()
                && !ptr.is_null()
            {
                let version = ptr.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(
                    ptr.as_ptr() as *const core::ffi::c_void
                ));
                if let Some(major) = version.split('.').next()
                    && !major.is_empty()
                    && major.chars().all(|c| c.is_ascii_digit())
                {
                    return Some(format!(
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36"
                    ));
                }
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Aligns client hints (Sec-CH-UA headers + navigator.userAgentData) with the
/// generic Chrome-compatible User-Agent used by the HTTP layer.
pub fn apply_user_agent_override(wv: &wry::WebView) {
    #[cfg(target_os = "windows")]
    {
        use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
        use windows_core::PCWSTR;
        use wry::WebViewExtWindows;

        let Some(ua) = generic_user_agent() else {
            return;
        };
        let major = ua
            .split("Chrome/")
            .nth(1)
            .and_then(|s| s.split('.').next())
            .filter(|m| !m.is_empty())
            .unwrap_or("120");
        let full_version = format!("{major}.0.0.0");
        let params = serde_json::json!({
            "userAgent": ua,
            "acceptLanguage": "en-US,en;q=0.9",
            "platform": "Win32",
            "userAgentMetadata": {
                "brands": [
                    { "brand": "Google Chrome", "version": major },
                    { "brand": "Chromium", "version": major },
                    { "brand": "Not_A Brand", "version": "24" }
                ],
                "fullVersionList": [
                    { "brand": "Google Chrome", "version": full_version },
                    { "brand": "Chromium", "version": full_version },
                    { "brand": "Not_A Brand", "version": "24.0.0.0" }
                ],
                "fullVersion": full_version,
                "platform": "Windows",
                "platformVersion": "10.0.0",
                "architecture": "x86",
                "model": "",
                "mobile": false,
                "bitness": "64",
                "wow64": false
            }
        })
        .to_string();
        let method: Vec<u16> = "Network.setUserAgentOverride"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let params_wide: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = wv.webview().CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(params_wide.as_ptr()),
                &handler,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = wv;
    }
}

/// Chromium/WebView2 flags for baseline fingerprint hardening.
pub fn browser_args() -> &'static str {
    "--force-webrtc-ip-handling-policy=default_public_interface_only --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --disable-default-apps --no-pings --disable-breakpad"
}

pub fn disabled_features() -> &'static str {
    "HardwareMediaKeyHandling,msWebOOUI,msPdfOOUI,msSmartScreenProtection,PrivacySandboxSettings4,InterestCohort,AttributionReporting,Fledge,Topics,TopicCohort,InterestGroupStorage,AttributionReportingCrossAppWeb,PrivateAggregationApi,BrowsingTopics,MetricsReporting,OptimizationHints,MediaRouter,AutofillServerCommunication,Translate,InterestFeedContentSuggestions"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_script_embeds_config_and_wrappers() {
        let js = init_script(FingerprintMode::Standard, &["https://ok.test".into()]);
        assert!(js.contains("\"mode\":\"standard\""));
        assert!(js.contains("https://ok.test"));
        assert!(js.contains("HTMLCanvasElement"));
        assert!(js.contains("noiseImageData"));
        assert!(js.contains("__gbrowsePrivacyInstalled"));
        assert!(js.contains("getHighEntropyValues"));
    }

    #[test]
    fn modes_roundtrip() {
        for mode in [
            FingerprintMode::Off,
            FingerprintMode::Standard,
            FingerprintMode::Strict,
        ] {
            assert_eq!(FingerprintMode::from_str(mode.as_str()), Some(mode));
        }
    }

    #[test]
    fn generic_user_agent_has_no_brand_token_when_available() {
        if let Some(ua) = generic_user_agent() {
            assert!(ua.contains("Chrome/"));
            assert!(!ua.contains(concat!("E", "dg/")));
        }
    }
}
