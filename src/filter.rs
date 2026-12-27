//! Menyambungkan adblock ke WebView2.

use webview2_com::{Microsoft::Web::WebView2::Win32::*, take_pwstr, WebResourceRequestedEventHandler};
use windows_core::{w, HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub fn install(view: &WebView) -> windows_core::Result<()> {
    let core = view.webview();
    let env = view.environment();
    unsafe {
        core.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |core, args| {
            let (Some(core), Some(args)) = (core, args) else { return Ok(()) };
            let request = args.Request()?;
            let mut uri = PWSTR::null();
            request.Uri(&mut uri)?;
            let mut source = PWSTR::null();
            core.Source(&mut source)?;
            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            args.ResourceContext(&mut context)?;
            let kind = match context {
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => {
                    let mut dest = PWSTR::null();
                    let frame = request.Headers()?.GetHeader(w!("Sec-Fetch-Dest"), &mut dest).is_ok()
                        && take_pwstr(dest) == "iframe";
                    if frame { "subdocument" } else { "document" }
                }
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                _ => "other",
            };
            let (uri, source) = (take_pwstr(uri), take_pwstr(source));
            if crate::adblock::blocked(&uri, &source, kind) {
                let response = env.CreateWebResourceResponse(None, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
                args.SetResponse(&response)?;
            }
            Ok(())
        }));
        let mut token = 0;
        core.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}

/// Pintasan keyboard saat fokus ada di halaman web. Halaman tetap tanpa jalur IPC.
pub fn shortcuts(view: &WebView, send: impl Fn(&'static str) + 'static) -> windows_core::Result<()> {
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_F11, VK_SHIFT, VK_TAB};
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            args.KeyEventKind(&mut kind)?;
            let mut key = 0;
            args.VirtualKey(&mut key)?;
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                return Ok(());
            }
            if key == u32::from(VK_F11) {
                args.SetHandled(true)?;
                send("full");
                return Ok(());
            }
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            if GetKeyState(VK_CONTROL as i32) >= 0 {
                return Ok(());
            }
            let command = match key {
                k if k == u32::from(b'T') => if shift { "reopen" } else { "new" },
                k if k == u32::from(b'N') && shift => "private",
                k if k == u32::from(b'W') => "closecur",
                k if k == u32::from(b'L') => "focus",
                k if k == u32::from(VK_TAB) => "next",
                _ => return Ok(()),
            };
            args.SetHandled(true)?;
            send(command);
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe { view.controller().add_AcceleratorKeyPressed(&handler, &mut token) }
}

/// Tidurkan tab yang tidak dilihat, atau bangunkan lagi.
pub fn sleep(view: &WebView, asleep: bool) {
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::Interface;
    let core = view.webview();
    unsafe {
        if let Ok(c) = core.cast::<ICoreWebView2_19>() {
            let level = if asleep {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = c.SetMemoryUsageTargetLevel(level);
        }
        if let Ok(c) = core.cast::<ICoreWebView2_3>() {
            let _ = if asleep {
                c.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))))
            } else {
                c.Resume()
            };
        }
    }
}

/// Lewat DevTools supaya dianggap aksi pengguna, syarat dari Chromium.
pub fn picture_in_picture(view: &WebView) {
    let params = r#"{"expression":"document.querySelector('video')?.requestPictureInPicture()","userGesture":true}"#;
    let done = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    let _ = unsafe { view.webview().CallDevToolsProtocolMethod(w!("Runtime.evaluate"), &HSTRING::from(params), &done) };
}
