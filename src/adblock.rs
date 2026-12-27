//! Mesin pemblokir milik Brave (adblock-rust) dengan daftar EasyList, EasyPrivacy, dan uBlock.

use adblock::{request::Request, Engine};
use std::collections::HashSet;

thread_local! {
    static ENGINE: Engine = {
        let mut engine = Engine::default();
        // Kalau data rusak, browser tetap jalan tanpa aturan
        let packed = include_bytes!(concat!(env!("OUT_DIR"), "/engine.bin"));
        if let Ok(data) = miniz_oxide::inflate::decompress_to_vec(packed) {
            let _ = engine.deserialize(&data);
        }
        engine
    };
}

/// Halaman lokal tidak disentuh supaya tidak mengganggu pengembangan.
pub fn is_local(url: &str) -> bool {
    let rest = url.split_once("://").map_or("", |x| x.1);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").split(':').next().unwrap_or("");
    host == "localhost" || host == "127.0.0.1" || host.ends_with(".test") || host.ends_with(".localhost")
}

pub fn blocked(url: &str, source: &str, kind: &str) -> bool {
    if is_local(source) || is_local(url) {
        return false;
    }
    let Ok(request) = Request::new(url, source, kind, "get") else { return false };
    ENGINE.with(|e| e.check_network_request(&request).should_block())
}

/// JavaScript yang menyembunyikan kotak iklan. `names` = hasil COLLECT, boleh kosong.
pub fn hide_script(url: &str, names: &str) -> Option<String> {
    if is_local(url) {
        return None;
    }
    let (classes, ids): (Vec<String>, Vec<String>) = serde_json::from_str(names).unwrap_or_default();
    let selectors: HashSet<String> = ENGINE.with(|e| {
        let page = e.url_cosmetic_resources(url);
        let mut found = page.hide_selectors;
        if !page.generichide {
            found.extend(e.hidden_class_id_selectors(&classes, &ids, &page.exceptions));
        }
        found
    });
    let css: String = selectors.iter().map(|s| format!("{s}{{display:none!important}}\n")).collect();
    let css = serde_json::to_string(&css).ok()?;
    Some(format!(
        "(()=>{{let s=document.getElementById('bromin-hide');if(!s){{s=document.createElement('style');s.id='bromin-hide';document.documentElement.appendChild(s)}}s.textContent={css}}})()"
    ))
}

/// Mengumpulkan nama class dan id di halaman untuk aturan umum.
pub const COLLECT: &str = "(()=>{const c=new Set(),i=new Set();for(const e of document.querySelectorAll('[class],[id]')){e.classList.forEach(x=>c.add(x));if(e.id)i.add(e.id)}return[[...c],[...i]]})()";

/// YouTube: iklan video dilompati ke akhir dan tombol lewati diklik.
pub const YOUTUBE: &str = r#"
if (location.hostname.endsWith('youtube.com')) {
  // Format yang bisa dikerjakan GPU, supaya CPU lebih ringan
  if (window.MediaSource) {
    const supported = MediaSource.isTypeSupported.bind(MediaSource);
    MediaSource.isTypeSupported = t => !/vp0?9|vp8|av01/i.test(t) && supported(t);
  }
  setInterval(() => {
    document.querySelector('.ytp-skip-ad-button,.ytp-ad-skip-button,.ytp-ad-skip-button-modern')?.click();
    const v = document.querySelector('.ad-showing video');
    if (v && isFinite(v.duration)) { v.muted = true; v.currentTime = v.duration; }
  }, 300);
}
"#;
