//! Indikator RAM, menu, riwayat, dan bookmark.

use std::path::Path;
use std::ptr::null;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::System::{Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::*};

/// RAM Bromin ditambah semua proses turunannya (WebView2), dalam MB.
pub fn memory_mb() -> usize {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut all = Vec::new();
        let mut more = Process32FirstW(snap, &mut entry);
        while more != 0 {
            all.push((entry.th32ProcessID, entry.th32ParentProcessID));
            more = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
        let mut ours = vec![GetCurrentProcessId()];
        let mut i = 0;
        while i < ours.len() {
            for &(pid, parent) in &all {
                if parent == ours[i] && !ours.contains(&pid) {
                    ours.push(pid);
                }
            }
            i += 1;
        }
        let mut total = 0;
        for pid in ours {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                continue;
            }
            let mut m: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
            let size = std::mem::size_of_val(&m) as u32;
            if K32GetProcessMemoryInfo(process, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size) != 0 {
                total += m.PrivateWorkingSetSize;
            }
            CloseHandle(process);
        }
        total / 1_048_576
    }
}

/// Daftar "alamat<TAB>judul", yang terbaru di atas.
pub fn read(path: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(u, t)| (u.to_string(), t.to_string())))
        .collect()
}

pub fn remember(path: &Path, url: &str, title: &str) {
    let mut list = read(path);
    list.retain(|x| x.0 != url);
    list.insert(0, (url.to_string(), title.replace(['\t', '\n', '\r'], " ")));
    let text: String = list.iter().take(200).map(|(u, t)| format!("{u}\t{t}\n")).collect();
    let _ = std::fs::write(path, text);
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn item(menu: HMENU, id: usize, text: &str) {
    AppendMenuW(menu, MF_STRING, id, w(text).as_ptr());
}

unsafe fn submenu(menu: HMENU, text: &str, first: usize, list: &[(String, String)], extra: Option<(usize, &str)>) {
    let sub = CreatePopupMenu();
    for (i, (url, title)) in list.iter().take(15).enumerate() {
        let name = if title.is_empty() { url } else { title };
        let short: String = name.chars().take(50).collect();
        item(sub, first + i, &short.replace('&', "&&"));
    }
    if let Some((id, label)) = extra {
        item(sub, id, label);
    }
    AppendMenuW(menu, MF_POPUP, sub as usize, w(text).as_ptr());
}

/// Menu asli Windows: tidak menambah proses dan hampir tidak memakai RAM.
pub unsafe fn menu(hwnd: HWND, at: POINT, marks: &[(String, String)], history: &[(String, String)]) -> usize {
    let m = CreatePopupMenu();
    let line = |m| AppendMenuW(m, MF_SEPARATOR, 0, null());
    item(m, 1, "Tab baru\tCtrl+T");
    item(m, 2, "Tab privat\tCtrl+Shift+N");
    item(m, 3, "Buka lagi tab tertutup\tCtrl+Shift+T");
    line(m);
    item(m, 4, "Perbesar");
    item(m, 5, "Perkecil");
    item(m, 6, "Zoom 100%");
    item(m, 7, "Layar penuh\tF11");
    line(m);
    item(m, 8, "Bookmark halaman ini");
    submenu(m, "Bookmark", 100, marks, None);
    submenu(m, "Riwayat", 200, history, Some((9, "Hapus riwayat")));
    item(m, 10, "Folder unduhan");
    item(m, 11, "Cetak");
    item(m, 12, "Video di jendela kecil");
    line(m);
    item(m, 13, "Warna hitam / putih");
    let choice = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTALIGN, at.x, at.y, 0, hwnd, null());
    DestroyMenu(m);
    choice as usize
}
