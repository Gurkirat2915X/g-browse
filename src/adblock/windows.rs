//! Windows WebView2 hook for G-block:
//! - Network request interception (`AddWebResourceRequestedFilter` + `WebResourceRequested`)
//! - Pre-document cosmetic CSS & YouTube scriptlet injection (`AddScriptToExecuteOnDocumentCreated`)

use std::sync::{Arc, Mutex};

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, WebResourceRequestedEventHandler,
};
use windows_core::{PCWSTR, w};
use wry::{WebView, WebViewExtWindows};

use super::{COSMETIC_AND_SCRIPTLET_JS, GBlockEngine};
use crate::UserEvent;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn attach_gblock(
    wv: &WebView,
    tab_id: u64,
    engine: GBlockEngine,
    current_page_url: Arc<Mutex<String>>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let core = wv.webview();
    let env = wv.environment();

    // Inject allowlist + cosmetic CSS + YouTube scriptlets before page scripts run.
    let combined_js = format!("{}\n{}", engine.allowlist_js(), COSMETIC_AND_SCRIPTLET_JS);
    let wide_js = to_wide_null(&combined_js);
    let noop = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = core.AddScriptToExecuteOnDocumentCreated(PCWSTR(wide_js.as_ptr()), &noop);
    }

    // Intercept all HTTP/HTTPS requests for Layer 1 network ad/tracker blocking.
    unsafe {
        let _ = core.AddWebResourceRequestedFilter(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        );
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
        // Also avoid blocking the top-level page itself when user explicitly navigates to it.
        let page_url = current_page_url
            .lock()
            .map(|u| u.clone())
            .unwrap_or_default();

        if engine.should_block(&req_url, &page_url) {
            if let Ok(resp) = unsafe {
                env.CreateWebResourceResponse(None, 403, w!("Blocked by G-block"), w!(""))
            } {
                let _ = unsafe { args.SetResponse(&resp) };
                let _ = proxy.send_event(UserEvent::AdBlocked { tab_id });
            }
        }
        Ok(())
    }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }
}
