use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::mem::size_of;
use std::ptr;
use std::rc::Rc;
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Environment, ICoreWebView2EnvironmentOptions, ICoreWebView2_19, ICoreWebView2_3,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler,
    NewWindowRequestedEventHandler, TrySuspendCompletedHandler, WebResourceRequestedEventHandler,
};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_0, VK_CONTROL, VK_F11, VK_F5, VK_LEFT, VK_MENU, VK_OEM_MINUS, VK_OEM_PLUS,
    VK_R, VK_RIGHT, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, LoadCursorW, LoadIconW, MessageBoxW,
    PostQuitMessage, RegisterClassW, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    CW_USEDEFAULT, GWL_STYLE, HMENU, IDC_ARROW, MB_ICONERROR, MB_OK, MSG, SIZE_MAXIMIZED,
    SIZE_MINIMIZED, SIZE_RESTORED, SWP_FRAMECHANGED, SWP_NOOWNERZORDER, SWP_NOZORDER, SW_MAXIMIZE,
    SW_SHOW, WINDOWPLACEMENT, WINDOW_STYLE, WM_DESTROY, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE,
};

use crate::browser_args::build_browser_arguments;
use crate::config::{
    config_path, debug_log_path, is_safe_novelpia_resume_url, webview_data_dir, AppConfig,
    DEFAULT_START_URL,
};
use crate::filter::{
    extract_host, is_auth_or_security_url, is_novelpia_url, should_block_request, ResourceKind,
};
use crate::inject_js::build_document_script;

thread_local! {
    static APP_STATE: RefCell<Option<Rc<RefCell<AppState>>>> = const { RefCell::new(None) };
}

struct AppState {
    hwnd: HWND,
    job_handle: Option<HANDLE>,
    config: AppConfig,
    environment: Option<ICoreWebView2Environment>,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    is_suspended: bool,
    is_fullscreen: bool,
    saved_style: isize,
    saved_rect: RECT,
    started_at: Instant,
    blocked_ads_count: u32,
    blocked_images_count: u32,
    seen_third_party_hosts: HashSet<String>,
}

impl AppState {
    fn new(hwnd: HWND, job_handle: Option<HANDLE>, config: AppConfig) -> Self {
        Self {
            hwnd,
            job_handle,
            config,
            environment: None,
            controller: None,
            webview: None,
            is_suspended: false,
            is_fullscreen: false,
            saved_style: 0,
            saved_rect: RECT::default(),
            started_at: Instant::now(),
            blocked_ads_count: 0,
            blocked_images_count: 0,
            seen_third_party_hosts: HashSet::new(),
        }
    }

    fn debug_log(&self, msg: &str) {
        if !self.config.debug_mode {
            return;
        }
        let path = debug_log_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let secs = self.started_at.elapsed().as_secs_f32();
            let _ = writeln!(f, "[{secs:6.2}s] {msg}");
        }
    }

    fn save_config(&self) {
        self.config.save_to_path(&config_path());
    }

    fn resize_webview(&self) {
        if let Some(ref controller) = self.controller {
            unsafe {
                let mut rect = RECT::default();
                if GetClientRect(self.hwnd, &mut rect).is_ok() {
                    let _ = controller.SetBounds(rect);
                }
            }
        }
    }

    fn apply_low_memory_target(&self) {
        if !self.config.low_memory_mode {
            return;
        }
        if let Some(ref webview) = self.webview {
            if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
                unsafe {
                    let _ =
                        wv19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                }
            }
        }
    }

    fn trim_working_set(&self) {
        self.apply_low_memory_target();
        let mut trimmed = 0u32;
        unsafe {
            if EmptyWorkingSet(GetCurrentProcess()).is_ok() {
                trimmed += 1;
            }
            if let Some(job) = self.job_handle {
                let pids = query_job_process_ids(job);
                for pid in pids {
                    if let Ok(hproc) = OpenProcess(
                        PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                        false,
                        pid,
                    ) {
                        if EmptyWorkingSet(hproc).is_ok() {
                            trimmed += 1;
                        }
                        let _ = CloseHandle(hproc);
                    }
                }
            }
        }
        self.debug_log(&format!("TRIM_WS processes_trimmed={trimmed}"));
    }

    fn toggle_fullscreen(&mut self) {
        unsafe {
            if !self.is_fullscreen {
                self.saved_style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let _ = GetWindowRect(self.hwnd, &mut self.saved_rect);

                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut mi).as_bool() {
                    let style = (self.saved_style as u32) & !WS_OVERLAPPEDWINDOW.0;
                    SetWindowLongPtrW(self.hwnd, GWL_STYLE, style as isize);
                    let r = mi.rcMonitor;
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND::default(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                    );
                    self.is_fullscreen = true;
                }
            } else {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, self.saved_style);
                let r = self.saved_rect;
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
                self.is_fullscreen = false;
            }
        }
        self.resize_webview();
    }
}

pub fn run() -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| format!("CoInitializeEx failed: {e}"))?;
    }

    // Attach a Job Object so all child msedgewebview2.exe processes exit cleanly with the host.
    let job_guard = attach_kill_on_close_job();
    let job_handle = job_guard.as_ref().map(|g| g.0);

    let mut cfg = AppConfig::load_from_path(&config_path());
    cfg.apply_cli_args(std::env::args().skip(1));

    if cfg.debug_mode {
        let path = debug_log_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            &path,
            format!(
                "=== Novelviewer Debug Session ===\nurl={}\nblock_ads={}\nblock_images={}\ndisable_animations={}\ndisable_gpu={}\nlow_memory_mode={}\nbrowser_args={}\n",
                cfg.initial_url(),
                cfg.block_ads_trackers,
                cfg.block_images,
                cfg.disable_animations,
                cfg.disable_gpu,
                cfg.low_memory_mode,
                build_browser_arguments(&cfg),
            ),
        );
    }

    let hwnd = create_main_window(&cfg)?;
    let state = Rc::new(RefCell::new(AppState::new(hwnd, job_handle, cfg.clone())));
    APP_STATE.with(|slot| {
        *slot.borrow_mut() = Some(state.clone());
    });

    init_webview2(hwnd, state.clone())?;

    unsafe {
        let show_cmd = if cfg.window_maximized {
            SW_MAXIMIZE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, show_cmd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        APP_STATE.with(|slot| {
            *slot.borrow_mut() = None;
        });
        CoUninitialize();
    }

    Ok(())
}

struct JobGuard(HANDLE);

impl Drop for JobGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn query_job_process_ids(job: HANDLE) -> Vec<u32> {
    // Buffer large enough for JOBOBJECT_BASIC_PROCESS_ID_LIST header + up to 64 PIDs.
    const MAX_PIDS: usize = 64;
    let buf_bytes = size_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() + MAX_PIDS * size_of::<usize>();
    let mut buf = vec![0u8; buf_bytes];
    let mut ret_len = 0u32;
    unsafe {
        if QueryInformationJobObject(
            job,
            JobObjectBasicProcessIdList,
            buf.as_mut_ptr() as *mut _,
            buf_bytes as u32,
            Some(&mut ret_len),
        )
        .is_err()
        {
            return Vec::new();
        }
        let header = &*(buf.as_ptr() as *const JOBOBJECT_BASIC_PROCESS_ID_LIST);
        let count = (header.NumberOfProcessIdsInList as usize).min(MAX_PIDS);
        let list_ptr = ptr::addr_of!(header.ProcessIdList) as *const usize;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            out.push(*list_ptr.add(i) as u32);
        }
        out
    }
}

fn attach_kill_on_close_job() -> Option<JobGuard> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        let _ = AssignProcessToJobObject(job, GetCurrentProcess());
        Some(JobGuard(job))
    }
}

fn create_main_window(cfg: &AppConfig) -> Result<HWND, String> {
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let class_name = w!("NovelviewerMainWindow");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            hIcon: LoadIconW(hinstance, PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Novelpia"),
            WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | WS_VISIBLE.0),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            cfg.window_width,
            cfg.window_height,
            HWND::default(),
            HMENU::default(),
            hinstance,
            Some(ptr::null()),
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        Ok(hwnd)
    }
}

fn init_webview2(hwnd: HWND, state: Rc<RefCell<AppState>>) -> Result<(), String> {
    let data_dir = webview_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let data_dir_h = HSTRING::from(data_dir.to_string_lossy().as_ref());

    let browser_args = build_browser_arguments(&state.borrow().config);
    let options: ICoreWebView2EnvironmentOptions =
        webview2_com::CoreWebView2EnvironmentOptions::default().into();
    unsafe {
        let args_h = HSTRING::from(browser_args.as_str());
        let _ = options.SetAdditionalBrowserArguments(&args_h);
    }

    let state_for_env = state.clone();
    let env_handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env_opt| {
            if let Err(err) = res {
                show_error_box(&format!(
                    "WebView2 런타임을 초기화할 수 없습니다.\n(오류: {err})"
                ));
                return Ok(());
            }
            let Some(env) = env_opt else {
                return Ok(());
            };
            state_for_env.borrow_mut().environment = Some(env.clone());

            let state_for_ctrl = state_for_env.clone();
            let env_for_ctrl = env.clone();
            let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |res, ctrl_opt| {
                    if let Err(err) = res {
                        show_error_box(&format!(
                            "WebView2 컨트롤러 생성에 실패했습니다.\n(오류: {err})"
                        ));
                        return Ok(());
                    }
                    let Some(controller) = ctrl_opt else {
                        return Ok(());
                    };
                    setup_webview_controller(
                        controller,
                        env_for_ctrl.clone(),
                        state_for_ctrl.clone(),
                    );
                    Ok(())
                },
            ));

            unsafe {
                let _ = env.CreateCoreWebView2Controller(hwnd, &ctrl_handler);
            }
            Ok(())
        }));

    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &data_dir_h,
            &options,
            &env_handler,
        )
        .map_err(|e| format!("CreateCoreWebView2EnvironmentWithOptions failed: {e}"))?;
    }

    Ok(())
}

fn setup_webview_controller(
    controller: ICoreWebView2Controller,
    env: ICoreWebView2Environment,
    state: Rc<RefCell<AppState>>,
) {
    let webview = match unsafe { controller.CoreWebView2() } {
        Ok(wv) => wv,
        Err(_) => return,
    };

    {
        let mut st = state.borrow_mut();
        st.controller = Some(controller.clone());
        st.webview = Some(webview.clone());
        st.resize_webview();
        st.apply_low_memory_target();
    }

    // Minimal WebView2 settings (disable DevTools and StatusBar to save memory/CPU).
    unsafe {
        if let Ok(settings) = webview.Settings() {
            let _ = settings.SetAreDevToolsEnabled(false);
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetAreDefaultScriptDialogsEnabled(true);
            let _ = settings.SetIsZoomControlEnabled(true);
        }
    }

    // 1. Network-level ad/tracker & optional image blocker.
    unsafe {
        let _ =
            webview.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    }
    let state_req = state.clone();
    let env_req = env.clone();
    let req_handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args_opt| {
        let Some(args) = args_opt else {
            return Ok(());
        };
        unsafe {
            let Ok(request) = args.Request() else {
                return Ok(());
            };
            let mut uri_raw = PWSTR::null();
            if request.Uri(&mut uri_raw).is_err() {
                return Ok(());
            }
            let uri = take_pwstr(uri_raw);

            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
            let _ = args.ResourceContext(&mut ctx);
            let kind = map_resource_context(ctx);

            let (block_ads, block_imgs) = {
                let st = state_req.borrow();
                (st.config.block_ads_trackers, st.config.block_images)
            };

            if should_block_request(&uri, kind, block_ads, block_imgs) {
                if let Ok(resp) =
                    env_req.CreateWebResourceResponse(None, 204, w!("No Content"), w!(""))
                {
                    let _ = args.SetResponse(&resp);
                }
                let mut st = state_req.borrow_mut();
                if matches!(kind, ResourceKind::Image | ResourceKind::Media) && block_imgs {
                    st.blocked_images_count += 1;
                    st.debug_log(&format!("BLOCK[IMG] {uri}"));
                } else {
                    st.blocked_ads_count += 1;
                    st.debug_log(&format!("BLOCK[AD]  {uri}"));
                }
            } else if !is_novelpia_url(&uri) {
                let mut st = state_req.borrow_mut();
                if st.config.debug_mode {
                    if let Some(host) = extract_host(&uri) {
                        let key = format!("{kind:?}:{host}");
                        if st.seen_third_party_hosts.insert(key) {
                            st.debug_log(&format!("ALLOW[3P]  {kind:?} {host} ({uri})"));
                        }
                    }
                }
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = Default::default();
        let _ = webview.add_WebResourceRequested(&req_handler, &mut token);
    }

    // 2. Document-start CSS animation killer & lazy image tuning.
    let disable_animations = state.borrow().config.disable_animations;
    let inject_script = build_document_script(disable_animations);
    unsafe {
        let script_h = HSTRING::from(inject_script.as_str());
        let _ = webview.AddScriptToExecuteOnDocumentCreated(&script_h, None);
    }

    // 3. Keep Novelpia links in the same single WebView2 window (no extra renderer processes),
    //    while allowing OAuth login popups (Kakao/Naver/Google/Apple).
    let webview_nw = webview.clone();
    let nw_handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args_opt| {
        let Some(args) = args_opt else {
            return Ok(());
        };
        unsafe {
            let mut uri_raw = PWSTR::null();
            if args.Uri(&mut uri_raw).is_err() {
                return Ok(());
            }
            let uri = take_pwstr(uri_raw);
            if is_novelpia_url(&uri) && !is_auth_or_security_url(&uri) {
                let _ = args.SetHandled(true);
                let uri_h = HSTRING::from(uri.as_str());
                let _ = webview_nw.Navigate(&uri_h);
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = Default::default();
        let _ = webview.add_NewWindowRequested(&nw_handler, &mut token);
    }

    // 4. Remember last visited Novelpia URL and re-assert LOW memory target after navigation.
    let state_nav = state.clone();
    let nav_handler = NavigationCompletedEventHandler::create(Box::new(move |sender_opt, _| {
        if let Some(sender) = sender_opt {
            unsafe {
                let mut uri_raw = PWSTR::null();
                if sender.Source(&mut uri_raw).is_ok() {
                    let uri = take_pwstr(uri_raw);
                    let mut st = state_nav.borrow_mut();
                    if is_safe_novelpia_resume_url(&uri) {
                        if st.config.last_url.as_deref() != Some(uri.as_str()) {
                            st.config.last_url = Some(uri);
                            st.save_config();
                        }
                    }
                    st.apply_low_memory_target();
                    let ads = st.blocked_ads_count;
                    let imgs = st.blocked_images_count;
                    st.debug_log(&format!("NAV_DONE blocked_ads={ads} blocked_images={imgs}"));
                }
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = Default::default();
        let _ = webview.add_NavigationCompleted(&nav_handler, &mut token);
    }

    // 5. Keyboard shortcuts (zero UI chrome needed).
    let state_key = state.clone();
    let key_handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args_opt| {
        let Some(args) = args_opt else {
            return Ok(());
        };
        unsafe {
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            if args.KeyEventKind(&mut kind).is_err() {
                return Ok(());
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }

            let mut vk = 0u32;
            if args.VirtualKey(&mut vk).is_err() {
                return Ok(());
            }

            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;

            let handled = handle_shortcut(&state_key, vk, ctrl, shift, alt);
            if handled {
                let _ = args.SetHandled(true);
            }
        }
        Ok(())
    }));
    unsafe {
        let mut token = Default::default();
        let _ = controller.add_AcceleratorKeyPressed(&key_handler, &mut token);
    }

    // Navigate to initial URL (last Novelpia page or home).
    let initial_url = state.borrow().config.initial_url().to_string();
    unsafe {
        let url_h = HSTRING::from(initial_url.as_str());
        let _ = webview.Navigate(&url_h);
    }
}

fn handle_shortcut(
    state_rc: &Rc<RefCell<AppState>>,
    vk: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> bool {
    const VK_G: u32 = 0x47;
    const VK_H: u32 = 0x48;
    const VK_I: u32 = 0x49;
    const VK_M: u32 = 0x4D;

    // F11: Borderless fullscreen toggle
    if vk == VK_F11.0 as u32 && !ctrl && !shift && !alt {
        state_rc.borrow_mut().toggle_fullscreen();
        return true;
    }

    // F5 or Ctrl+R: Reload
    if (vk == VK_F5.0 as u32 && !ctrl && !alt) || (ctrl && !shift && !alt && vk == VK_R.0 as u32) {
        if let Some(ref wv) = state_rc.borrow().webview {
            unsafe {
                let _ = wv.Reload();
            }
        }
        return true;
    }

    // Alt+Left / Alt+Right: History navigation
    if alt && !ctrl && !shift && vk == VK_LEFT.0 as u32 {
        if let Some(ref wv) = state_rc.borrow().webview {
            unsafe {
                let _ = wv.GoBack();
            }
        }
        return true;
    }
    if alt && !ctrl && !shift && vk == VK_RIGHT.0 as u32 {
        if let Some(ref wv) = state_rc.borrow().webview {
            unsafe {
                let _ = wv.GoForward();
            }
        }
        return true;
    }

    // Ctrl+Shift+I: Toggle image/GIF blocking live + reload
    if ctrl && shift && !alt && vk == VK_I {
        let wv = {
            let mut st = state_rc.borrow_mut();
            st.config.block_images = !st.config.block_images;
            st.save_config();
            st.webview.clone()
        };
        if let Some(wv) = wv {
            unsafe {
                let _ = wv.Reload();
            }
        }
        return true;
    }

    // Ctrl+Shift+M: Manual memory trim
    if ctrl && shift && !alt && vk == VK_M {
        state_rc.borrow().trim_working_set();
        return true;
    }

    // Ctrl+Shift+G: Toggle extreme RAM mode (--disable-gpu) for next launch
    if ctrl && shift && !alt && vk == VK_G {
        let mut st = state_rc.borrow_mut();
        st.config.disable_gpu = !st.config.disable_gpu;
        st.save_config();
        return true;
    }

    // Ctrl+Shift+H: Navigate to Novelpia home
    if ctrl && shift && !alt && vk == VK_H {
        if let Some(ref wv) = state_rc.borrow().webview {
            unsafe {
                let url_h = HSTRING::from(DEFAULT_START_URL);
                let _ = wv.Navigate(&url_h);
            }
        }
        return true;
    }

    // Ctrl + / - / 0: Zoom controls
    if ctrl && !shift && !alt {
        let delta = if vk == VK_OEM_PLUS.0 as u32 {
            Some(0.1_f64)
        } else if vk == VK_OEM_MINUS.0 as u32 {
            Some(-0.1_f64)
        } else if vk == VK_0.0 as u32 {
            Some(0.0_f64)
        } else {
            None
        };
        if let Some(d) = delta {
            if let Some(ref ctrl_wv) = state_rc.borrow().controller {
                unsafe {
                    let mut zoom = 1.0_f64;
                    let _ = ctrl_wv.ZoomFactor(&mut zoom);
                    let next = if d == 0.0 {
                        1.0
                    } else {
                        (zoom + d).clamp(0.5, 2.5)
                    };
                    let _ = ctrl_wv.SetZoomFactor(next);
                }
            }
            return true;
        }
    }

    false
}

fn map_resource_context(
    ctx: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
) -> ResourceKind {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        ResourceKind::Document
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        ResourceKind::Stylesheet
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        ResourceKind::Image
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        ResourceKind::Media
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        ResourceKind::Font
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        ResourceKind::Script
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
    {
        ResourceKind::XhrOrFetch
    } else {
        ResourceKind::Other
    }
}

fn show_error_box(message: &str) {
    unsafe {
        let text = HSTRING::from(message);
        let _ = MessageBoxW(
            HWND::default(),
            &text,
            w!("Novelviewer"),
            MB_OK | MB_ICONERROR,
        );
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            APP_STATE.with(|slot| {
                if let Some(state_rc) = slot.borrow().as_ref().cloned() {
                    let size_type = wparam.0 as u32;
                    if size_type == SIZE_MINIMIZED {
                        let st = state_rc.borrow();
                        if let Some(ref controller) = st.controller {
                            unsafe {
                                let _ = controller.SetIsVisible(false);
                            }
                        }
                        if st.config.suspend_on_minimize && !st.is_suspended {
                            if let Some(ref webview) = st.webview {
                                if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
                                    let state_susp = state_rc.clone();
                                    let handler = TrySuspendCompletedHandler::create(Box::new(
                                        move |res, succeeded| {
                                            let mut st_inner = state_susp.borrow_mut();
                                            if succeeded {
                                                st_inner.is_suspended = true;
                                                st_inner.debug_log("SUSPEND succeeded");
                                            } else {
                                                st_inner.debug_log(&format!(
                                                    "SUSPEND declined (res={res:?})"
                                                ));
                                            }
                                            st_inner.trim_working_set();
                                            Ok(())
                                        },
                                    ));
                                    unsafe {
                                        let _ = wv3.TrySuspend(&handler);
                                    }
                                    st.trim_working_set();
                                }
                            }
                        } else {
                            st.trim_working_set();
                        }
                    } else if size_type == SIZE_RESTORED || size_type == SIZE_MAXIMIZED {
                        let mut st = state_rc.borrow_mut();
                        if st.is_suspended {
                            if let Some(ref webview) = st.webview {
                                if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
                                    unsafe {
                                        let _ = wv3.Resume();
                                    }
                                }
                            }
                            st.is_suspended = false;
                        }
                        if let Some(ref controller) = st.controller {
                            unsafe {
                                let _ = controller.SetIsVisible(true);
                            }
                        }
                        st.resize_webview();
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            APP_STATE.with(|slot| {
                if let Some(state_rc) = slot.borrow().as_ref().cloned() {
                    let mut st = state_rc.borrow_mut();
                    unsafe {
                        let mut wp = WINDOWPLACEMENT {
                            length: size_of::<WINDOWPLACEMENT>() as u32,
                            ..Default::default()
                        };
                        if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                            let r = wp.rcNormalPosition;
                            let w = r.right - r.left;
                            let h = r.bottom - r.top;
                            if w >= 360 && h >= 400 {
                                st.config.window_width = w;
                                st.config.window_height = h;
                            }
                            st.config.window_maximized = wp.showCmd == SW_MAXIMIZE.0 as u32;
                        }
                    }
                    st.save_config();
                    if let Some(controller) = st.controller.take() {
                        unsafe {
                            let _ = controller.Close();
                        }
                    }
                    st.webview = None;
                    st.environment = None;
                }
            });
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
