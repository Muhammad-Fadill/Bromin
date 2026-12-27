//! Fungsi kecil untuk kolom alamat, warna, dan halaman awal.

/// Alamat web dibuka langsung, selain itu dicari di Google.
pub fn clean_url(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(s.to_string());
    }
    if !s.contains(' ') && !s.contains("://") && (s.contains(['.', ':', '/']) || lower == "localhost") {
        return Some(format!("http://{s}"));
    }
    let query: String = s
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    Some(format!("https://www.google.com/search?q={query}"))
}

/// Warna "rrggbb". Selain itu ditolak, karena teksnya dimasukkan ke HTML.
pub fn parse_color(s: &str) -> Option<String> {
    let s = s.trim();
    (s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_string())
}

