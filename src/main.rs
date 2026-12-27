#![windows_subsystem = "windows"]

mod adblock;
mod extra;
mod filter;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use ui::{clean_url, parse_color};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::*;
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

const TOP: i32 = 36;
const BAR: i32 = 80;
const COLORS: [&str; 2] = ["121816", "f4f6f5"];
const MINT: &str = "3ee6b0";

#[derive(Clone, Copy, PartialEq)]
enum Hit { Tab(usize), Close(usize), New, Back, Forward, Reload, Home, Sleep(usize), Mem, Menu, Min, Max, Exit }

enum Ev {
    Click(Hit),
    Key(&'static str),
    Url(u32, String),
    Title(u32, String),
    Loaded(u32, String),
    Names(u32, String, String),
    Popup(String),
    Minimized(bool),
    Command(usize),
}

/// Data yang dibutuhkan untuk menggambar toolbar.
#[derive(Default)]
struct Shot { titles: Vec<String>, asleep: Vec<bool>, active: usize, color: String, home: bool, ram: usize, full: bool }

thread_local! {
    static QUEUE: RefCell<Vec<Ev>> = const { RefCell::new(Vec::new()) };
    static SHOT: RefCell<Shot> = RefCell::new(Shot::default());
    static EDIT: std::cell::Cell<(isize, isize)> = const { std::cell::Cell::new((0, 0)) };
}

struct Tab { id: u32, view: Option<WebView>, url: String, title: String, asleep: bool, private: bool, zoom: f64 }

impl Tab {
    fn new(id: u32) -> Self { Tab { id, view: None, url: String::new(), title: "Tab baru".into(), asleep: false, private: false, zoom: 1.0 } }
}

struct Win(HWND);
impl HasWindowHandle for Win {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = Win32WindowHandle::new(std::num::NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}

fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

fn push(hwnd: HWND, ev: Ev) {
    QUEUE.with(|q| q.borrow_mut().push(ev));
    unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };
}

fn px(hwnd: HWND, v: i32) -> i32 { v * unsafe { GetDpiForWindow(hwnd) } as i32 / 96 }

/// Tinggi toolbar, nol saat layar penuh.
fn bar(hwnd: HWND) -> i32 { if SHOT.with(|s| s.try_borrow().is_ok_and(|s| s.full)) { 0 } else { px(hwnd, BAR) } }

fn client(hwnd: HWND) -> RECT {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut r) };
    r
}

/// Satu tata letak dipakai untuk menggambar dan untuk klik.
fn layout(hwnd: HWND, tabs: usize) -> Vec<(Hit, RECT)> {
    let p = |v| px(hwnd, v);
    let width = client(hwnd).right;
    let r = |x, y, w, h| RECT { left: x, top: y, right: x + w, bottom: y + h };
    let tw = ((width - p(8 + 36 + 3 * 46 + 60)) / tabs.max(1) as i32).clamp(p(40), p(232));
    let mut out = Vec::new();
    for i in 0..tabs {
        let x = p(8) + tw * i as i32;
        if tw > p(100) || SHOT.with(|s| s.try_borrow().is_ok_and(|s| s.active == i)) {
            out.push((Hit::Close(i), r(x + tw - p(28), p(8), p(24), p(26))));
            out.push((Hit::Sleep(i), r(x + tw - p(52), p(8), p(24), p(26))));
        }
        out.push((Hit::Tab(i), r(x, p(4), tw - p(4), p(32))));
    }
    out.push((Hit::New, r(p(10) + tw * tabs as i32, p(6), p(30), p(28))));
    for (n, h) in [Hit::Min, Hit::Max, Hit::Exit].into_iter().enumerate() {
        out.push((h, r(width - p(46) * (3 - n as i32), 0, p(46), p(TOP))));
    }
    for (n, h) in [Hit::Back, Hit::Forward, Hit::Reload, Hit::Home].into_iter().enumerate() {
        out.push((h, r(p(8 + 38 * n as i32), p(42), p(34), p(32))));
    }
    out.push((Hit::Mem, r(width - p(140), p(43), p(94), p(30))));
    out.push((Hit::Menu, r(width - p(42), p(42), p(34), p(32))));
    out
}

fn hit(hwnd: HWND, x: i32, y: i32) -> Option<Hit> {
    let n = SHOT.with(|s| s.borrow().titles.len());
    layout(hwnd, n).into_iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|x| x.0)
}

fn light(hex: &str) -> bool { u32::from_str_radix(hex, 16).is_ok_and(|v| (v >> 8) & 255 > 160) }

fn ink(hex: &str) -> u32 { if light(hex) { 0x0020_1C1A } else { 0x00FF_FFFF } }

/// Mint digelapkan di tema putih supaya terbaca.
fn accent(hex: &str) -> u32 { color(if light(hex) { "0b7a57" } else { MINT }, 0) }

/// "rrggbb" menjadi warna GDI (BGR), ditambah terang sebanyak `add`.
fn color(hex: &str, add: i32) -> u32 {
    let v = u32::from_str_radix(hex, 16).unwrap_or(0x202124);
    // Di tema putih, selisih warna dibalik supaya bar dan tab tetap kelihatan
    let add = if light(hex) { -add } else { add };
    let c = |s: u32| (((v >> s) & 255) as i32 + add).clamp(0, 255) as u32;
    c(16) | (c(8) << 8) | (c(0) << 16)
}

unsafe fn fill(dc: HDC, r: RECT, c: u32, round: i32) {
    let brush = CreateSolidBrush(c);
    let pen = CreatePen(PS_SOLID, 1, c);
    let (ob, op) = (SelectObject(dc, brush as _), SelectObject(dc, pen as _));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, round, round);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(brush as _);
    DeleteObject(pen as _);
}

unsafe fn text(dc: HDC, s: &str, mut r: RECT, size: i32, face: &str, c: u32, flags: u32) {
    let font = CreateFontW(-size, 0, 0, 0, if size > 40 { 700 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr());
    let old = SelectObject(dc, font as _);
    SetTextColor(dc, c);
    DrawTextW(dc, w(s).as_ptr(), -1, &mut r, flags | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    SelectObject(dc, old);
    DeleteObject(font as _);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(hwnd, &mut ps);
    let all = client(hwnd);
    // Digambar di memori dulu supaya tidak berkedip
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, all.right.max(1), all.bottom.max(1));
    let old = SelectObject(dc, bmp as _);
    let p = |v| px(hwnd, v);
    SHOT.with(|s| {
        let s = s.borrow();
        if s.full { return; }
        let white = ink(&s.color);
        fill(dc, all, color(&s.color, 0), 0);
        fill(dc, RECT { top: p(TOP), bottom: p(BAR), ..all }, color(&s.color, 26), 0);
        SetBkMode(dc, TRANSPARENT as _);
        for (h, r) in layout(hwnd, s.titles.len()) {
            let glyph = match h {
                Hit::Tab(i) => {
                    let on = i == s.active;
                    fill(dc, RECT { bottom: r.bottom + p(8), ..r }, color(&s.color, if on { 26 } else { 9 }), p(16));
                    // Garis mint menandai tab aktif
                    if on {
                        fill(dc, RECT { left: r.left + p(12), top: r.top, right: r.right - p(12), bottom: r.top + p(3) }, accent(&s.color), p(3));
                    }
                    let pad = if r.right - r.left > p(100) || i == s.active { p(54) } else { p(4) };
                    let t = RECT { left: r.left + p(10), right: r.right - pad, ..r };
                    text(dc, &s.titles[i], t, p(13), "Segoe UI", white, DT_LEFT | DT_END_ELLIPSIS);
                    continue;
                }
                Hit::Close(_) | Hit::Sleep(_) => continue,
                Hit::Mem => {
                    fill(dc, r, color(&s.color, -14), p(30));
                    text(dc, &format!("RAM {} MB", s.ram), r, p(12), "Segoe UI", accent(&s.color), DT_CENTER);
                    continue;
                }
                Hit::New => "\u{E710}",
                Hit::Back => "\u{E72B}",
                Hit::Forward => "\u{E72A}",
                Hit::Reload => "\u{E72C}",
                Hit::Home => "\u{E80F}",
                Hit::Menu => "\u{E712}",
                Hit::Min => "\u{E921}",
                Hit::Max => "\u{E922}",
                Hit::Exit => "\u{E8BB}",
            };
            let size = if matches!(h, Hit::Min | Hit::Max | Hit::Exit) { 10 } else { 14 };
            text(dc, glyph, r, p(size), "Segoe MDL2 Assets", white, DT_CENTER);
        }
        // Tanda silang digambar terakhir supaya di atas tab
        for (h, r) in layout(hwnd, s.titles.len()) {
            if let Hit::Sleep(i) = h {
                // Bulan menyala berarti tab itu sedang tidur
                let tint = if s.asleep[i] { accent(&s.color) } else { white };
                text(dc, "\u{E708}", r, p(11), "Segoe MDL2 Assets", tint, DT_CENTER);
            }
            if matches!(h, Hit::Close(_)) {
                text(dc, "\u{E8BB}", r, p(9), "Segoe MDL2 Assets", white, DT_CENTER);
            }
        }
        fill(dc, RECT { left: p(164), top: p(43), right: all.right - p(150), bottom: p(73) }, color(&s.color, -14), p(30));
        if s.home {
            let mid = (p(BAR) + all.bottom) / 2;
            let r = RECT { left: 0, top: mid - p(60), right: all.right, bottom: mid + p(40) };
            if s.asleep[s.active] {
                text(dc, "Tab tidur. Klik tabnya untuk membangunkan.", r, p(18), "Segoe UI", white, DT_CENTER);
            } else {
                text(dc, "Bromin", r, p(72), "Segoe UI", accent(&s.color), DT_CENTER);
            }
        }
    });
    BitBlt(screen, 0, 0, all.right, all.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp as _);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

/// Kolom alamat dan halaman web mengikuti ukuran jendela.
unsafe fn resize(hwnd: HWND) {
    let r = client(hwnd);
    let p = |v| px(hwnd, v);
    let edit = EDIT.with(|e| e.get().0) as HWND;
    let mut child = GetWindow(hwnd, GW_CHILD);
    while !child.is_null() {
        if child == edit {
            MoveWindow(child, p(178), p(48), (r.right - p(178 + 164)).max(0), p(20), 1);
        } else {
            MoveWindow(child, 0, bar(hwnd), r.right, (r.bottom - bar(hwnd)).max(0), 1);
        }
        child = GetWindow(child, GW_HWNDNEXT);
    }
    InvalidateRect(hwnd, null(), 0);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match msg {
        // Bar judul Windows dibuang, bingkai untuk ubah ukuran tetap ada
        WM_NCCALCSIZE if wp != 0 && SHOT.with(|s| s.try_borrow().is_ok_and(|s| s.full)) => 0,
        WM_TIMER => {
            let ram = extra::memory_mb();
            SHOT.with(|s| if let Ok(mut s) = s.try_borrow_mut() { s.ram = ram });
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_NCCALCSIZE if wp != 0 => {
            let params = &mut *(lp as *mut NCCALCSIZE_PARAMS);
            let top = params.rgrc[0].top;
            DefWindowProcW(hwnd, msg, wp, lp);
            let dpi = GetDpiForWindow(hwnd);
            let frame = GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            params.rgrc[0].top = top + if IsZoomed(hwnd) != 0 { frame } else { 0 };
            0
        }
        WM_NCHITTEST => {
            let default = DefWindowProcW(hwnd, msg, wp, lp);
            if default != HTCLIENT as LRESULT {
                return default;
            }
            let mut pt = POINT { x, y };
            ScreenToClient(hwnd, &mut pt);
            if pt.y < px(hwnd, 5) && IsZoomed(hwnd) == 0 {
                HTTOP as LRESULT
            } else if pt.y < px(hwnd, TOP) && hit(hwnd, pt.x, pt.y).is_none() {
                HTCAPTION as LRESULT
            } else {
                HTCLIENT as LRESULT
            }
        }
        WM_LBUTTONUP => {
            if let Some(h) = hit(hwnd, x, y) {
                push(hwnd, Ev::Click(h));
            }
            0
        }
        WM_PAINT => { paint(hwnd); 0 }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            if wp == SIZE_MINIMIZED as usize {
                push(hwnd, Ev::Minimized(true));
            } else {
                resize(hwnd);
                push(hwnd, Ev::Minimized(false));
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let c = SHOT.with(|s| color(&s.borrow().color, -14));
            SetBkColor(wp as HDC, c);
            SetTextColor(wp as HDC, SHOT.with(|s| ink(&s.borrow().color)));
            let (edit, brush) = EDIT.with(|e| e.get());
            if brush != 0 {
                DeleteObject(brush as _);
            }
            let brush = CreateSolidBrush(c);
            EDIT.with(|e| e.set((edit, brush as isize)));
            brush as LRESULT
        }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Mesin web baru dibuat di sini, saat tab benar-benar membuka website.
/// Halaman web tidak punya IPC, jadi situs tidak bisa memanggil kode aplikasi.
fn open(hwnd: HWND, context: &mut WebContext, id: u32, url: &str, private: bool) -> wry::Result<WebView> {
    let r = client(hwnd);
    let target = hwnd as isize;
    let h = move || target as HWND;
    let view = WebViewBuilder::new_with_web_context(context)
        .with_additional_browser_args("--disable-background-networking")
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, bar(hwnd)).into(),
            size: PhysicalSize::new(r.right.max(0), (r.bottom - bar(hwnd)).max(0)).into(),
        })
        .with_devtools(true)
        .with_incognito(private)
        .with_initialization_script(adblock::YOUTUBE)
        .with_new_window_req_handler(move |url, _| {
            if !adblock::blocked(&url, "https://popup.invalid/", "popup") {
                push(h(), Ev::Popup(url));
            }
            wry::NewWindowResponse::Deny
        })
        .with_navigation_handler(|url| ["http:", "https:", "about:", "data:", "blob:"].iter().any(|p| url.starts_with(p)))
        .with_document_title_changed_handler(move |t| push(h(), Ev::Title(id, t)))
        .with_on_page_load_handler(move |event, url| {
            push(h(), match event {
                PageLoadEvent::Started => Ev::Url(id, url),
                PageLoadEvent::Finished => Ev::Loaded(id, url),
            })
        })
        .with_url(url)
        .build_as_child(&Win(hwnd))?;
    let _ = filter::install(&view);
    let _ = filter::shortcuts(&view, move |c| push(h(), Ev::Key(c)));
    Ok(view)
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Mode portable: ada portable.txt di samping exe, data disimpan di folder itu juga
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    let data = match folder.filter(|f| f.join("portable.txt").exists()) {
        Some(f) => f.join("data"),
        None => std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("BrominRust"),
    };
    let color_file = data.join("warna.txt");
    let theme = std::fs::read_to_string(&color_file)
        .ok()
        .and_then(|t| parse_color(&t))
        .unwrap_or_else(|| COLORS[0].to_string());
    SHOT.with(|s| s.borrow_mut().color = theme);
    let mut context = WebContext::new(Some(data.clone()));
    unsafe { run(&mut context, data) }
}

unsafe fn run(context: &mut WebContext, data: PathBuf) {
    let (color_file, mark_file, history_file) = (data.join("warna.txt"), data.join("bookmark.txt"), data.join("riwayat.txt"));
    let mut closed: Vec<String> = Vec::new();
    let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
    let inst = GetModuleHandleW(null());
    let class = w("Bromin");
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = inst;
    wc.lpszClassName = class.as_ptr();
    wc.hIcon = LoadIconW(inst, 1 as _);
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    RegisterClassW(&wc);
    let dpi = GetDpiForSystem() as i32;
    let hwnd = CreateWindowExW(0, class.as_ptr(), w("Bromin-Rust").as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT, CW_USEDEFAULT, 1100 * dpi / 96, 720 * dpi / 96, null_mut(), null_mut(), inst, null());
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        0, 0, 0, 0, hwnd, null_mut(), inst, null());
    let font = CreateFontW(-px(hwnd, 14), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w("Segoe UI").as_ptr());
    SendMessageW(edit, WM_SETFONT, font as usize, 1);
    EDIT.with(|e| e.set((edit as isize, 0)));

    let mut tabs = vec![Tab::new(0)];
    let (mut active, mut next_id) = (0usize, tabs.len() as u32);
    let mut shown = (u32::MAX, String::new());
    refresh(hwnd, &tabs, active);
    // Memaksa WM_NCCALCSIZE supaya bar judul langsung hilang
    SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
    ShowWindow(hwnd, SW_SHOW);
    SetFocus(edit);
    SetTimer(hwnd, 1, 3000, None);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut typed = None;
        if msg.message == WM_KEYDOWN {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if msg.wParam == VK_RETURN as usize && msg.hwnd == edit {
                let mut buf = [0u16; 2048];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
                typed = clean_url(&String::from_utf16_lossy(&buf[..n.max(0) as usize]));
            } else if msg.wParam == VK_F11 as usize {
                push(hwnd, Ev::Key("full"));
                continue;
            } else if ctrl {
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let key = match msg.wParam as u32 {
                    k if k == 'T' as u32 => Some(if shift { "reopen" } else { "new" }),
                    k if k == 'N' as u32 && shift => Some("private"),
                    k if k == 'W' as u32 => Some("closecur"),
                    k if k == 'L' as u32 => Some("focus"),
                    k if k == VK_TAB as u32 => Some("next"),
                    _ => None,
                };
                if let Some(k) = key {
                    push(hwnd, Ev::Key(k));
                    continue;
                }
            }
        }
        if msg.message != WM_CHAR || msg.wParam != VK_RETURN as usize {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(url) = typed {
            let tab = &mut tabs[active];
            tab.url = url.clone();
            match &tab.view {
                Some(v) => { let _ = v.load_url(&url); let _ = v.focus(); }
                None => match open(hwnd, context, tab.id, &url, tab.private) {
                    Ok(v) => { let _ = v.focus(); tab.view = Some(v); }
                    Err(e) => { MessageBoxW(hwnd, w(&format!("WebView2 gagal dijalankan:\n{e}")).as_ptr(), class.as_ptr(), MB_ICONERROR); }
                },
            }
            tab.asleep = false;
            shown = (u32::MAX, String::new());
        }

        let events: Vec<Ev> = QUEUE.with(|q| q.borrow_mut().drain(..).collect());
        if events.is_empty() && shown.0 != u32::MAX {
            continue;
        }
        let mut todo: std::collections::VecDeque<Ev> = events.into();
        while let Some(ev) = todo.pop_front() {
            let find = |tabs: &[Tab], id| tabs.iter().position(|t| t.id == id);
            let ev = match ev {
                Ev::Key("new") => Ev::Click(Hit::New),
                Ev::Key("closecur") => Ev::Click(Hit::Close(active)),
                Ev::Key("next") => Ev::Click(Hit::Tab((active + 1) % tabs.len())),
                Ev::Key(k @ ("reopen" | "private" | "full")) => {
                    let id = match k { "private" => 2, "reopen" => 3, _ => 7 };
                    command(id, &mut todo);
                    continue;
                }
                Ev::Key(_) => { SetFocus(edit); SendMessageW(edit, 0x00B1 /* EM_SETSEL */, 0, -1); continue; }
                other => other,
            };
            match ev {
                Ev::Click(Hit::Tab(i)) if i < tabs.len() => {
                    active = i;
                    if std::mem::take(&mut tabs[i].asleep) {
                        if let Some(v) = &tabs[i].view { filter::sleep(v, false); }
                        shown.0 = u32::MAX;
                    }
                }
                // Tidur hanya kalau pengguna menekan bulan
                Ev::Click(Hit::Sleep(i)) if i < tabs.len() && tabs[i].view.is_some() => {
                    tabs[i].asleep = !tabs[i].asleep;
                    if let Some(v) = &tabs[i].view {
                        if tabs[i].asleep { let _ = v.set_visible(false); }
                        filter::sleep(v, tabs[i].asleep);
                    }
                    shown.0 = u32::MAX;
                }
                Ev::Click(Hit::Menu) => {
                    let mut at = POINT { x: client(hwnd).right - px(hwnd, 8), y: px(hwnd, BAR) };
                    ClientToScreen(hwnd, &mut at);
                    let (marks, history) = (extra::read(&mark_file), extra::read(&history_file));
                    let choice = extra::menu(hwnd, at, &marks, &history);
                    let link = match choice {
                        100..=199 => marks.get(choice - 100),
                        200..=299 => history.get(choice - 200),
                        _ => None,
                    };
                    if let Some((url, _)) = link {
                        todo.push_back(Ev::Popup(url.clone()));
                    } else {
                        command(choice, &mut todo);
                    }
                }
                Ev::Command(n) => {
                    let tab = &mut tabs[active];
                    match n {
                        2 => {
                            let mut t = Tab::new(next_id);
                            next_id += 1;
                            t.private = true;
                            t.title = "Privat".into();
                            tabs.push(t);
                            active = tabs.len() - 1;
                            SetFocus(edit);
                        }
                        3 => if let Some(url) = closed.pop() { todo.push_back(Ev::Popup(url)); },
                        4..=6 => {
                            tab.zoom = match n { 4 => (tab.zoom + 0.1).min(3.0), 5 => (tab.zoom - 0.1).max(0.5), _ => 1.0 };
                            if let Some(v) = &tab.view { let _ = v.zoom(tab.zoom); }
                        }
                        7 => { toggle_full(hwnd, &mut placement); shown.0 = u32::MAX; }
                        8 if tab.url.starts_with("http") => extra::remember(&mark_file, &tab.url, &tab.title),
                        9 => { let _ = std::fs::remove_file(&history_file); }
                        10 => { let _ = std::process::Command::new("explorer").arg("shell:Downloads").spawn(); }
                        11 => if let Some(v) = &tab.view { let _ = v.evaluate_script("window.print()"); },
                        12 => if let Some(v) = &tab.view { filter::picture_in_picture(v); },
                        13 => {
                            let new = SHOT.with(|s| {
                                let mut s = s.borrow_mut();
                                let i = COLORS.iter().position(|c| *c == s.color).map_or(0, |i| (i + 1) % COLORS.len());
                                s.color = COLORS[i].to_string();
                                s.color.clone()
                            });
                            let _ = std::fs::write(&color_file, new);
                            InvalidateRect(edit, null(), 1);
                        }
                        _ => {}
                    }
                }
                Ev::Click(Hit::New) => {
                    tabs.push(Tab::new(next_id));
                    next_id += 1;
                    active = tabs.len() - 1;
                    SetFocus(edit);
                }
                Ev::Click(Hit::Close(i)) if i < tabs.len() => {
                    if tabs.len() == 1 {
                        DestroyWindow(hwnd);
                        break;
                    }
                    let old = tabs.remove(i);
                    if !old.private && !old.url.is_empty() {
                        closed.push(old.url.clone());
                    }
                    if active > i || active == tabs.len() {
                        active -= 1;
                    }
                }
                Ev::Click(h @ (Hit::Back | Hit::Forward | Hit::Reload)) => {
                    if let Some(v) = &tabs[active].view {
                        let _ = v.evaluate_script(match h { Hit::Back => "history.back()", Hit::Forward => "history.forward()", _ => "location.reload()" });
                    }
                }
                Ev::Click(Hit::Home) => {
                    let private = tabs[active].private;
                    tabs[active] = Tab::new(tabs[active].id);
                    tabs[active].private = private;
                }
                Ev::Click(Hit::Min) => { ShowWindow(hwnd, SW_MINIMIZE); }
                Ev::Click(Hit::Max) => { ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE }); }
                Ev::Click(Hit::Exit) => { DestroyWindow(hwnd); }
                Ev::Url(id, url) => if let Some(i) = find(&tabs, id) { tabs[i].url = url },
                Ev::Title(id, t) => if let Some(i) = find(&tabs, id) {
                    if !t.is_empty() {
                        tabs[i].title = if tabs[i].private { format!("Privat · {t}") } else { t };
                        if !tabs[i].private && tabs[i].url.starts_with("http") {
                            extra::remember(&history_file, &tabs[i].url, &tabs[i].title);
                        }
                    }
                },
                Ev::Loaded(id, url) => if let Some(v) = find(&tabs, id).and_then(|i| tabs[i].view.as_ref()) {
                    if url.starts_with("http") && !adblock::is_local(&url) {
                        let target = hwnd as isize;
                        let _ = v.evaluate_script_with_callback(adblock::COLLECT, move |found| {
                            push(target as HWND, Ev::Names(id, url.clone(), found))
                        });
                    }
                },
                Ev::Names(id, url, found) => if let Some(v) = find(&tabs, id).and_then(|i| tabs[i].view.as_ref()) {
                    if let Some(script) = adblock::hide_script(&url, &found) {
                        let _ = v.evaluate_script(&script);
                    }
                },
                Ev::Popup(url) => if let Some(url) = clean_url(&url) {
                    let mut tab = Tab::new(next_id);
                    next_id += 1;
                    tab.url = url;
                    // Tautan dari tab privat tetap privat
                    tab.private = tabs[active].private;
                    tabs.push(tab);
                    active = tabs.len() - 1;
                },
                Ev::Minimized(min) => if let Some(v) = &tabs[active].view {
                    let _ = v.set_visible(!min && !tabs[active].asleep);
                },
                _ => {}
            }
        }
        if IsWindow(hwnd) == 0 {
            continue;
        }

        let id = tabs[active].id;
        if shown.0 != id {
            if tabs[active].view.is_none() && !tabs[active].url.is_empty() {
                tabs[active].view = open(hwnd, context, id, &tabs[active].url, tabs[active].private).ok();
            }
            for (i, t) in tabs.iter().enumerate() {
                if let Some(v) = &t.view {
                    let _ = v.set_visible(i == active && !t.asleep);
                }
            }
            resize(hwnd);
        }
        // Isi kolom alamat hanya diubah kalau alamatnya berubah, supaya ketikan tidak tertimpa
        if shown != (id, tabs[active].url.clone()) {
            shown = (id, tabs[active].url.clone());
            SetWindowTextW(edit, w(&shown.1).as_ptr());
        }
        refresh(hwnd, &tabs, active);
    }
}

/// Nomor menu diubah menjadi kejadian.
fn command(id: usize, todo: &mut std::collections::VecDeque<Ev>) {
    match id {
        0 => {}
        1 => todo.push_back(Ev::Click(Hit::New)),
        n => todo.push_back(Ev::Command(n)),
    }
}

unsafe fn toggle_full(hwnd: HWND, saved: &mut WINDOWPLACEMENT) {
    let full = SHOT.with(|s| { let mut s = s.borrow_mut(); s.full = !s.full; s.full });
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
    let edit = EDIT.with(|e| e.get().0) as HWND;
    if full {
        saved.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(hwnd, saved);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !frame);
        let r = info.rcMonitor;
        SetWindowPos(hwnd, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
        ShowWindow(edit, SW_HIDE);
    } else {
        SetWindowLongPtrW(hwnd, GWL_STYLE, style | frame);
        SetWindowPlacement(hwnd, saved);
        SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        ShowWindow(edit, SW_SHOW);
    }
}

fn refresh(hwnd: HWND, tabs: &[Tab], active: usize) {
    SHOT.with(|s| {
        let mut s = s.borrow_mut();
        s.titles = tabs.iter().map(|t| t.title.clone()).collect();
        s.asleep = tabs.iter().map(|t| t.asleep).collect();
        s.active = active;
        s.home = tabs[active].view.is_none() || tabs[active].asleep;
    });
    unsafe { InvalidateRect(hwnd, null(), 0) };
}
