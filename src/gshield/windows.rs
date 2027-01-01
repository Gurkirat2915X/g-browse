//! Windows WebView2 hooks for G-Shield:
//! - Network request interception (`AddWebResourceRequestedFilter` +
//!   `WebResourceRequested`) with `ResourceContext` resource typing, blocking,
//!   `$redirect` stub responses and blocked-log recording
//! - `$removeparam` navigation rewriting via `NavigationStarting`
//! - Document-start init script (bootstrap + built-in shield JS) composed by
//!   `tab_init_script` and registered through the wry builder
//! - Live toggle push into open tabs (`push_tab_state`)

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, NavigationStartingEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{PCWSTR, w};
use wry::{WebView, WebViewExtWindows};

use super::{BOOTSTRAP_JS, COSMETIC_AND_SCRIPTLET_JS, GShieldEngine, LookupAction};
use crate::UserEvent;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn take_pwstr(p: windows_core::PWSTR) -> String {
    let s = unsafe { p.to_string().unwrap_or_default() };
    unsafe {
        CoTaskMemFree(Some(p.as_ptr() as *const core::ffi::c_void));
    }
    s
}

/// Maps WebView2's resource context to adblock-rust request type strings.
/// (Sec-Fetch-Dest is stripped before WebView2 handlers; ResourceContext is
/// the reliable signal. Fetch is mapped to xhr so `$xmlhttprequest` filters
/// match fetch() as filter lists expect.)
pub fn resource_type_for_context(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        "document"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        "stylesheet"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        "image"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        "media"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        "font"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        "script"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
    {
        "xmlhttprequest"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET {
        "websocket"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING {
        "ping"
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE {
        "beacon"
    } else {
        "other"
    }
}

/// Builds the per-tab document-start init script: baked feature/site flags,
/// the built-in cosmetic/YouTube scriptlet shield, then the G-Shield
/// bootstrap (per-page payload ping + generic selector scanner).
pub fn tab_init_script(enabled: bool, cosmetic: bool, scriptlets: bool, ipc_token: &str) -> String {
    let b = |v: bool| if v { "true" } else { "false" };
    let bootstrap = BOOTSTRAP_JS.replace("__GBROWSE_IPC_TOKEN__", ipc_token);
    format!(
        "window.__gshieldEnabled = {};\nwindow.__gshieldCosmetic = {};\nwindow.__gshieldScriptlets = {};\n{}\n{}",
        b(enabled),
        b(cosmetic),
        b(scriptlets),
        COSMETIC_AND_SCRIPTLET_JS,
        bootstrap
    )
}

fn read_method(request: &ICoreWebView2WebResourceRequest) -> String {
    let mut ptr = windows_core::PWSTR::null();
    if unsafe { request.Method(&mut ptr) }.is_ok() && !ptr.is_null() {
        let method = take_pwstr(ptr).to_lowercase();
        if method.is_empty() {
            "get".to_string()
        } else {
            method
        }
    } else {
        "get".to_string()
    }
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

    // Intercept all HTTP/HTTPS requests for the network layer.
    unsafe {
        let _ = core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    }

    let request_engine = engine.clone();
    let request_proxy = proxy.clone();
    let request_page_url = current_page_url.clone();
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
        // Uri() returns a CoTaskMemAlloc'd string that the caller owns.
        let req_url = take_pwstr(uri_ptr);

        let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(0);
        let _ = unsafe { args.ResourceContext(&mut ctx) };
        let resource_type = resource_type_for_context(ctx);
        let method = read_method(&request);

        let page_url = if resource_type == "document" {
            req_url.clone()
        } else {
            request_page_url
                .lock()
                .map(|u| u.clone())
                .unwrap_or_default()
        };

        let result = request_engine.check_request(&req_url, &page_url, resource_type, &method);
        let mut handled = false;
        match &result.action {
            LookupAction::Allow => {}
            LookupAction::Block => {
                if let Ok(resp) = unsafe {
                    env.CreateWebResourceResponse(None, 403, w!("Blocked by G-Shield"), w!(""))
                } {
                    let _ = unsafe { args.SetResponse(&resp) };
                    handled = true;
                }
            }
            LookupAction::Redirect { content_type, body } => {
                if let Some(stream) = unsafe { SHCreateMemStream(Some(body)) } {
                    let headers = format!(
                        "Content-Type: {content_type}\r\nAccess-Control-Allow-Origin: *\r\n"
                    );
                    let headers_wide = to_wide_null(&headers);
                    if let Ok(resp) = unsafe {
                        env.CreateWebResourceResponse(
                            &stream,
                            200,
                            w!("OK"),
                            PCWSTR(headers_wide.as_ptr()),
                        )
                    } {
                        let _ = unsafe { args.SetResponse(&resp) };
                        handled = true;
                    }
                }
                if !handled
                    && let Ok(resp) = unsafe {
                        env.CreateWebResourceResponse(None, 403, w!("Blocked by G-Shield"), w!(""))
                    }
                {
                    let _ = unsafe { args.SetResponse(&resp) };
                    handled = true;
                }
            }
        }

        if handled {
            request_engine.log_block(tab_id, &page_url, &req_url, resource_type, &result);
            let _ = request_proxy.send_event(UserEvent::GShieldBlocked { tab_id });
        }
        Ok(())
    }));

    let mut token: i64 = 0;
    unsafe {
        let _ = core.add_WebResourceRequested(&handler, &mut token);
    }

    // $removeparam: rewrite main-frame navigations before they commit.
    // Cancel here and let the event loop navigate next tick (avoids COM
    // re-entrancy while inside NavigationStarting).
    let nav_engine = engine;
    let nav_proxy = proxy;
    let rewrite_guard = Arc::new(Mutex::new((Instant::now() - Duration::from_secs(10), 0u32)));
    let nav_handler = NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut uri_ptr = windows_core::PWSTR::null();
        if unsafe { args.Uri(&mut uri_ptr) }.is_err() || uri_ptr.is_null() {
            return Ok(());
        }
        let url = take_pwstr(uri_ptr);
        let Some(rewritten) = nav_engine.rewrite_url(&url) else {
            return Ok(());
        };
        // Loop guard: at most 5 rewrites per 2 seconds per tab.
        let now = Instant::now();
        if let Ok(mut guard) = rewrite_guard.lock() {
            if now.duration_since(guard.0) > Duration::from_secs(2) {
                *guard = (now, 0);
            }
            if guard.1 >= 5 {
                return Ok(());
            }
            guard.1 += 1;
        }
        unsafe {
            let _ = args.SetCancel(true);
        }
        let _ = nav_proxy.send_event(UserEvent::GShieldNavigate {
            tab_id,
            url: rewritten,
        });
        Ok(())
    }));
    let mut nav_token = 0i64;
    unsafe {
        let _ = core.add_NavigationStarting(&nav_handler, &mut nav_token);
    }
}

/// Pushes the live G-Shield state into a tab webview: updates the CURRENT
/// document immediately and registers a tiny override init script so FUTURE
/// navigations also start with the live flags.
pub fn push_tab_state(wv: &WebView, enabled: bool, cosmetic: bool, scriptlets: bool) {
    let e = if enabled { "true" } else { "false" };
    let c = if cosmetic { "true" } else { "false" };
    let s = if scriptlets { "true" } else { "false" };
    let _ = wv.evaluate_script(&format!(
        "window.__gshieldSetFeatures && window.__gshieldSetFeatures({c}, {s});\n\
         window.__gshieldSetEnabled && window.__gshieldSetEnabled({e});"
    ));
    let js = format!(
        "window.__gshieldEnabled = {e}; window.__gshieldCosmetic = {c}; window.__gshieldScriptlets = {s};"
    );
    let wide = to_wide_null(&js);
    let noop = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = wv
            .webview()
            .AddScriptToExecuteOnDocumentCreated(PCWSTR(wide.as_ptr()), &noop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_mapping_is_stable() {
        assert_eq!(
            resource_type_for_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT),
            "document"
        );
        assert_eq!(
            resource_type_for_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT),
            "script"
        );
        assert_eq!(
            resource_type_for_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH),
            "xmlhttprequest"
        );
        assert_eq!(
            resource_type_for_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST),
            "xmlhttprequest"
        );
        assert_eq!(
            resource_type_for_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER),
            "other"
        );
    }

    #[test]
    fn init_script_bakes_flags() {
        let js = tab_init_script(false, true, false, "tok123");
        assert!(js.contains("window.__gshieldEnabled = false;"));
        assert!(js.contains("window.__gshieldCosmetic = true;"));
        assert!(js.contains("window.__gshieldScriptlets = false;"));
        assert!(js.contains("window.__gshieldInjected"));
        assert!(js.contains("__gshieldPayload"));
        assert!(js.contains("const IPC_TOKEN = \"tok123\";"));
        assert!(!js.contains("__GBROWSE_IPC_TOKEN__"));
    }
}
