//! A small window with Microsoft's own sign-in page, shown by Windows' WebView2.

use std::{
    cell::{Cell, RefCell},
    sync::mpsc,
};

use anyhow::Context;
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller, ICoreWebView2Environment,
        ICoreWebView2Environment10,
    },
    NavigationStartingEventHandler,
};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
            GetSystemMetrics, LoadIconW, MSG, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
            SetForegroundWindow, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_DESTROY, WM_SIZE, WNDCLASSW,
            WS_OVERLAPPEDWINDOW,
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
};

use super::settings;

thread_local! {
    /// The view of this thread's window, so that it can follow the window's size.
    static VIEW: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
}

/// Shows `page` until it goes to an address that starts with `target`, and returns that
/// address. `None` when the user closes the window. It runs on a thread of its own,
/// because the page needs one that handles window messages.
pub fn show(title: &str, page: &str, target: &'static str, scale: f32) -> anyhow::Result<Option<String>> {
    let (title, page) = (HSTRING::from(title), HSTRING::from(page));
    let thread = std::thread::Builder::new().name("sign-in".into()).spawn(move || {
        // SAFETY: COM is started and ended on this thread, around everything that uses it.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = run(&title, &page, target, scale);
            VIEW.take();
            CoUninitialize();
            result
        }
    })?;
    thread.join().unwrap_or_else(|_| Err(anyhow::anyhow!("The sign-in window stopped working.")))
}

/// SAFETY: call it on a thread with COM started.
unsafe fn run(title: &HSTRING, page: &HSTRING, target: &'static str, scale: f32) -> anyhow::Result<Option<String>> {
    unsafe {
        let window = open_window(title, scale)?;
        let view = open_view(window).context("Couldn't open the sign-in page. Windows' WebView2 runtime is needed")?;
        let web = view.CoreWebView2()?;
        VIEW.replace(Some(view));
        fit(window);

        let found = std::rc::Rc::new(RefCell::new(None));
        let handler = NavigationStartingEventHandler::create(Box::new({
            let found = found.clone();
            move |_, event| {
                let Some(event) = event else { return Ok(()) };
                let mut address = PWSTR::null();
                event.Uri(&mut address)?;
                let address = CoTaskMemPWSTR::from(address).to_string();
                if address.starts_with(target) {
                    event.SetCancel(true)?;
                    found.replace(Some(address));
                    DestroyWindow(window)?;
                }
                Ok(())
            }
        }));
        web.add_NavigationStarting(&handler, &mut 0)?;
        web.Navigate(page)?;
        let _ = SetForegroundWindow(window);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        Ok(found.take())
    }
}

/// SAFETY: call it on the thread that will handle the window's messages.
unsafe fn open_window(title: &HSTRING, scale: f32) -> anyhow::Result<HWND> {
    thread_local!(static KNOWN: Cell<bool> = const { Cell::new(false) });
    let class = w!("SavebridgeSignIn");
    unsafe {
        let module = GetModuleHandleW(None)?.into();
        if !KNOWN.replace(true) {
            // Registering it again after an earlier sign-in fails, which is fine.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: module,
                // The app's own icon, which has ID 1.
                hIcon: LoadIconW(Some(module), PCWSTR(1 as *const u16)).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            });
        }
        let (width, height) = ((520. * scale) as i32, (720. * scale) as i32);
        let (screen_width, screen_height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let height = height.min(screen_height * 9 / 10);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            title,
            WS_OVERLAPPEDWINDOW,
            (screen_width - width) / 2,
            (screen_height - height) / 2,
            width,
            height,
            None,
            None,
            Some(module),
            None,
        )?;
        let dark = BOOL::from(true);
        DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4).ok();
        let _ = ShowWindow(window, SW_SHOW);
        Ok(window)
    }
}

/// SAFETY: `window` must be a window of this thread.
unsafe fn open_view(window: HWND) -> anyhow::Result<ICoreWebView2Controller> {
    // Its own folder, so that the page doesn't share anything with a browser.
    let data = HSTRING::from(settings::folder().join("webview").as_os_str());
    let (send, environment) = mpsc::channel::<windows::core::Result<ICoreWebView2Environment>>();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, None, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |result, environment| {
            result?;
            send.send(environment.ok_or(E_POINTER.into())).ok();
            Ok(())
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let environment: ICoreWebView2Environment10 = environment.recv()??.cast()?;
    // Private: the page's cookies are gone with the window. The app keeps its own sign-in, encrypted.
    let options = unsafe { environment.CreateCoreWebView2ControllerOptions()? };
    unsafe { options.SetIsInPrivateModeEnabled(true)? };
    let (send, controller) = mpsc::channel::<windows::core::Result<ICoreWebView2Controller>>();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            environment
                .CreateCoreWebView2ControllerWithOptions(window, &options, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |result, controller| {
            result?;
            send.send(controller.ok_or(E_POINTER.into())).ok();
            Ok(())
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    Ok(controller.recv()??)
}

fn fit(window: HWND) {
    let mut area = RECT::default();
    VIEW.with_borrow(|view| {
        // SAFETY: the view belongs to this thread's window.
        if let Some(view) = view
            && unsafe { GetClientRect(window, &mut area) }.is_ok()
        {
            unsafe { view.SetBounds(area) }.ok();
        }
    });
}

extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_SIZE => fit(window),
        // SAFETY: ends the message loop of this thread only.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: passes on what Windows sent.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}
