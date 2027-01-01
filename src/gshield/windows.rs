//! Windows WebView2 hook for G-Shield:
//! - Network request interception (`AddWebResourceRequestedFilter` + `WebResourceRequested`)
//! - Pre-document cosmetic CSS & YouTube scriptlet injection (`AddScriptToExecuteOnDocumentCreated`)

use std::sync::{Arc, Mutex};

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, WebResourceRequestedEventHandler,
};
use windows_core::{PCWSTR, w};
use wry::{WebView, WebViewExtWindows};

use super::{COSMETIC_AND_SCRIPTLET_JS, GShieldEngine};
use crate::UserEvent;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn attach_gshield(
    wv: &WebView,
    tab_id: u64,
    engine: GShieldEngine,
    current_page_url: Arc<Mutex<String>>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let core = wv.webview();
    let env = wv.environment();

    // Bake the per-site enabled state at webview creation; live toggles are
    // pushed later via `push_tab_state` so site/global switches apply
    // without recreating the webview. The cosmetic/scriptlet JS gates every
    // layer on `window.__gshieldEnabled`.
    let initial_page_url = current_page_url
        .lock()
        .map(|u| u.clone())
        .unwrap_or_default();
    let initial_enabled = engine.is_site_enabled(&initial_page_url);
    let combined_js = format!(
        "window.__gshieldEnabled = {};\n{}",
        if initial_enabled { "true" } else { "false" },
        COSMETIC_AND_SCRIPTLET_JS
    );
    let wide_js = to_wide_null(&combined_js);
    let noop = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = core.AddScriptToExecuteOnDocumentCreated(PCWSTR(wide_js.as_ptr()), &noop);
    }

    // Intercept all HTTP/HTTPS requests for Layer 1 network ad/tracker blocking.
    unsafe {
        let _ = core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    }

    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let Ok(request) = (unsafe { args.Request() }) else {
            return Ok(());
        };
        let mut uri_ptr = windows_core::PWSTR::null();
        if unsafe { request.Uri(&mut uri_ptr) }.is_err() || uri_ptr.is_null() {
            return Ok(());
        }
        let req_url = unsafe { uri_ptr.to_string().unwrap_or_default() };
        // Uri() returns a CoTaskMemAlloc'd string that the caller owns —
        // free it so the hottest handler in the app doesn't leak per request.
        unsafe {
            windows::Win32::System::Com::CoTaskMemFree(Some(
                uri_ptr.as_ptr() as *const core::ffi::c_void
            ));
        }
        // `should_block` consults the live per-site allowlist through the
        // shared page URL, so site toggles apply to network blocking immediately.
        let page_url = current_page_url
            .lock()
            .map(|u| u.clone())
            .unwrap_or_default();

        if engine.should_block(&req_url, &page_url)
            && let Ok(resp) = unsafe {
                env.CreateWebResourceResponse(None, 403, w!("Blocked by G-Shield"), w!(""))
            }
        {
            let _ = unsafe { args.SetResponse(&resp) };
            let _ = proxy.send_event(UserEvent::GShieldBlocked { tab_id });
        }
        Ok(())
    }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }
}

/// Pushes the live G-Shield enabled state into a tab webview: updates the
/// CURRENT document immediately and registers a tiny override init script so
/// every FUTURE navigation in this webview also starts with the live state
/// (AddScriptToExecuteOnDocumentCreated scripts run in registration order,
/// so the most recently registered override always wins).
pub fn push_tab_state(wv: &WebView, enabled: bool) {
    let flag = if enabled { "true" } else { "false" };
    let _ = wv.evaluate_script(&format!(
        "window.__gshieldSetEnabled && window.__gshieldSetEnabled({flag});"
    ));
    let js = format!("window.__gshieldEnabled = {flag};");
    let wide = to_wide_null(&js);
    let noop = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = wv
            .webview()
            .AddScriptToExecuteOnDocumentCreated(PCWSTR(wide.as_ptr()), &noop);
    }
}
