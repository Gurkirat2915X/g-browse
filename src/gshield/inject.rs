//! Injected page-side JavaScript for G-Shield:
//! - `BOOTSTRAP_JS` runs at document_start; applies per-page cosmetic selectors
//!   delivered by Rust, scans DOM classes/ids for generic rules, and gates on
//!   the live feature/enabled flags.
//! - `PICKER_JS` is the element-picker overlay injected on demand.

pub const BOOTSTRAP_JS: &str = r##"
(() => {
  if (window.__gshieldBootstrap) return;
  window.__gshieldBootstrap = true;

  // Per-tab IPC token; captured before page scripts run so content cannot
  // read the token or hijack IPC delivery.
  const IPC_TOKEN = "__GBROWSE_IPC_TOKEN__";
  const __ipcFn = (window.ipc && window.ipc.postMessage)
    ? window.ipc.postMessage.bind(window.ipc)
    : null;
  const __ipcStringify = JSON.stringify;
  const ipcSend = (msg) => {
    try {
      if (__ipcFn) {
        msg.token = IPC_TOKEN;
        __ipcFn(__ipcStringify(msg));
      }
    } catch (e) {}
  };

  const legacySet = window.__gshieldSetEnabled;
  const DYN_ID = "__gshield-dynamic-style";
  const EXTRA_ID = "__gshield-extra-style";
  const selectors = new Set();
  const extraSelectors = new Set();

  const enabled = () => window.__gshieldEnabled !== false;
  const cosmeticOn = () => window.__gshieldCosmetic !== false;

  const applyStyle = (id, set) => {
    let el = document.getElementById(id);
    const active = enabled() && cosmeticOn() && set.size > 0 && document.documentElement;
    if (!active) {
      if (el) el.remove();
      return;
    }
    if (!el) {
      el = document.createElement("style");
      el.id = id;
      (document.head || document.documentElement).appendChild(el);
    }
    try {
      const sheet = el.sheet;
      if (!sheet) {
        el.textContent = Array.from(set).map((s) => s + " { display: none !important; }").join("\n");
        return;
      }
      while (sheet.cssRules.length) sheet.deleteRule(0);
      for (const sel of set) {
        try { sheet.insertRule(sel + " { display: none !important; }", sheet.cssRules.length); } catch (e) {}
      }
    } catch (e) {}
  };

  const sync = () => {
    applyStyle(DYN_ID, selectors);
    applyStyle(EXTRA_ID, extraSelectors);
  };

  // Rust evaluates this with the page's domain-specific cosmetic selectors.
  window.__gshieldPayload = (p) => {
    if (!p || !Array.isArray(p.selectors)) return;
    selectors.clear();
    for (const s of p.selectors) if (typeof s === "string" && s) selectors.add(s);
    sync();
  };

  // Rust evaluates this with generic class/id selectors matched on the page.
  window.__gshieldAddSelectors = (arr) => {
    if (!Array.isArray(arr)) return;
    let changed = false;
    for (const s of arr) if (typeof s === "string" && s && !extraSelectors.has(s)) { extraSelectors.add(s); changed = true; }
    if (changed) sync();
  };

  window.__gshieldSetEnabled = (v) => {
    window.__gshieldEnabled = !!v;
    try { if (legacySet) legacySet(v); } catch (e) {}
    sync();
  };

  window.__gshieldSetFeatures = (cos, scr) => {
    window.__gshieldCosmetic = !!cos;
    window.__gshieldScriptlets = !!scr;
    sync();
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => sync(), { once: true });
  } else {
    sync();
  }

  // Document-start ping: Rust replies with the precomputed page payload.
  ipcSend({ type: "gshield_cosmetic_ready" });

  // --- Generic cosmetic rules: collect classes/ids and batch-send to Rust ---
  const sent = new Set();
  const pendingClasses = new Set();
  const pendingIds = new Set();
  let flushTimer = null;
  const MAX_TRACKED = 6000;
  const collect = (root) => {
    if (!root || !root.querySelectorAll) return;
    const els = root.querySelectorAll("[class],[id]");
    const lim = Math.min(els.length, 3000);
    for (let i = 0; i < lim; i++) {
      const el = els[i];
      if (el.id) {
        const k = "i:" + el.id;
        if (!sent.has(k) && sent.size < MAX_TRACKED) { sent.add(k); pendingIds.add(el.id); }
      }
      const cl = el.classList;
      if (cl) {
        for (let j = 0; j < cl.length; j++) {
          const k = "c:" + cl[j];
          if (!sent.has(k) && sent.size < MAX_TRACKED) { sent.add(k); pendingClasses.add(cl[j]); }
        }
      }
    }
  };
  const flush = () => {
    flushTimer = null;
    if (!enabled() || !cosmeticOn()) { pendingClasses.clear(); pendingIds.clear(); return; }
    if (pendingClasses.size === 0 && pendingIds.size === 0) return;
    const msg = {
      type: "gshield_generic_classes",
      classes: Array.from(pendingClasses).slice(0, 1500),
      ids: Array.from(pendingIds).slice(0, 1500),
    };
    pendingClasses.clear();
    pendingIds.clear();
    ipcSend(msg);
  };
  const schedule = () => { if (flushTimer === null) flushTimer = setTimeout(flush, 250); };
  const startObserver = () => {
    collect(document.documentElement || document);
    schedule();
    try {
      const mo = new MutationObserver((muts) => {
        for (const m of muts) {
          if (m.type === "childList") {
            for (const n of m.addedNodes) if (n.nodeType === 1) collect(n);
          } else if (m.type === "attributes" && m.target && m.target.nodeType === 1) {
            collect(m.target);
          }
        }
        schedule();
      });
      mo.observe(document.documentElement || document, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["class", "id"],
      });
    } catch (e) {}
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", startObserver, { once: true });
  } else {
    startObserver();
  }
})();
"##;

pub const PICKER_JS: &str = r##"
(() => {
  if (window.__gshieldPicker) {
    try { window.__gshieldPicker.destroy(); } catch (e) {}
    return;
  }
  const esc = (s) => (window.CSS && CSS.escape) ? CSS.escape(s) : String(s).replace(/[^a-zA-Z0-9_-]/g, "\\$&");
  const cssPath = (el) => {
    if (!(el instanceof Element)) return null;
    if (el.id) return "#" + esc(el.id);
    const parts = [];
    let cur = el;
    for (let depth = 0; cur && cur.nodeType === 1 && depth < 6; depth++) {
      let part = cur.tagName.toLowerCase();
      if (cur.id) {
        parts.unshift("#" + esc(cur.id));
        break;
      }
      const classes = Array.from(cur.classList).slice(0, 3);
      if (classes.length) part += classes.map((c) => "." + esc(c)).join("");
      const parent = cur.parentElement;
      if (parent) {
        const sibs = Array.from(parent.children).filter((c) => c.tagName === cur.tagName);
        if (sibs.length > 1) part += ":nth-of-type(" + (sibs.indexOf(cur) + 1) + ")";
      }
      parts.unshift(part);
      cur = parent;
      if (cur === document.body || cur === document.documentElement) break;
    }
    const sel = parts.join(" > ");
    try { if (sel && document.querySelector(sel) === el) return sel; } catch (e) {}
    return null;
  };

  const host = document.createElement("div");
  host.setAttribute("data-gshield-picker", "1");
  host.style.cssText = "position:fixed;inset:0;z-index:2147483647;pointer-events:none;";
  (document.documentElement || document.body).appendChild(host);
  const root = host.attachShadow({ mode: "closed" });
  const box = document.createElement("div");
  box.style.cssText = "position:fixed;border:2px solid #3b82f6;background:rgba(59,130,246,0.18);pointer-events:none;box-sizing:border-box;display:none;border-radius:2px;";
  const tip = document.createElement("div");
  tip.style.cssText = "position:fixed;background:#111827;color:#f9fafb;font:12px system-ui,sans-serif;padding:4px 8px;border-radius:4px;pointer-events:none;display:none;max-width:70vw;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;box-shadow:0 2px 8px rgba(0,0,0,.4);";
  root.appendChild(box);
  root.appendChild(tip);

  let current = null;
  let currentSelector = null;
  let done = false;

  const onMove = (e) => {
    if (done) return;
    const el = e.target;
    if (!(el instanceof Element) || el === host) return;
    current = el;
    currentSelector = cssPath(el);
    const r = el.getBoundingClientRect();
    box.style.display = "block";
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    tip.style.display = "block";
    tip.style.left = Math.max(4, Math.min(r.left, window.innerWidth - 340)) + "px";
    tip.style.top = Math.max(4, r.top - 26) + "px";
    tip.textContent = (currentSelector || "element") + " — click to hide · Esc to cancel";
  };
  const swallow = (e) => { e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation(); };
  const cleanup = () => {
    done = true;
    window.removeEventListener("mousemove", onMove, true);
    window.removeEventListener("click", onClick, true);
    window.removeEventListener("mousedown", swallow, true);
    window.removeEventListener("keydown", onKey, true);
    try { host.remove(); } catch (e) {}
    try { delete window.__gshieldPicker; } catch (e) { window.__gshieldPicker = null; }
  };
  const onClick = (e) => {
    e.preventDefault();
    e.stopPropagation();
    e.stopImmediatePropagation();
    const el = current || e.target;
    const sel = currentSelector || cssPath(el);
    cleanup();
    if (sel) {
      try {
        if (window.ipc) window.ipc.postMessage(JSON.stringify({ type: "gshield_picker_pick", selector: sel }));
      } catch (err) {}
    }
  };
  const onKey = (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cleanup();
    }
  };
  window.__gshieldPicker = { destroy: cleanup };
  window.addEventListener("mousemove", onMove, true);
  window.addEventListener("click", onClick, true);
  window.addEventListener("mousedown", swallow, true);
  window.addEventListener("keydown", onKey, true);
})();
"##;

/// Validates a selector picked from a page: bounded length, no control
/// characters and none of the CSS syntax characters that could break out of a
/// rule when injected. CSS escapes (backslashes) are allowed.
pub fn validate_selector(selector: &str) -> Result<String, String> {
    let sel = selector.trim();
    if sel.is_empty() {
        return Err("empty selector".to_string());
    }
    if sel.len() > 300 {
        return Err("selector is too long".to_string());
    }
    if sel
        .chars()
        .any(|c| c.is_control() || matches!(c, '{' | '}' | ';' | '@'))
    {
        return Err("selector contains disallowed characters".to_string());
    }
    Ok(sel.to_string())
}

/// Validates a cosmetic hide selector coming from a filter list before it is
/// handed to `insertRule`. Rejects empty/oversized strings and braces/semicolons.
pub fn validate_cosmetic_selector(selector: &str) -> Option<String> {
    let sel = selector.trim();
    if sel.is_empty() || sel.len() > 1000 {
        return None;
    }
    if sel
        .chars()
        .any(|c| c.is_control() || matches!(c, '{' | '}' | ';' | '@'))
    {
        return None;
    }
    Some(sel.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_validation() {
        assert_eq!(validate_selector("#ad-banner").unwrap(), "#ad-banner");
        assert!(validate_selector("div.ad > span:nth-of-type(2)").is_ok());
        assert!(validate_selector(".sm\\:hidden").is_ok());
        assert!(validate_selector("").is_err());
        assert!(validate_selector("a{bad}").is_err());
        assert!(validate_selector("a@import").is_err());
        assert!(validate_selector(&"a".repeat(400)).is_err());
        assert!(validate_selector("a\nb").is_err());
    }
}
