fn main() {
    build_engine();
    let mut res = winresource::WindowsResource::new();
    res.set_icon("bromin.ico");
    res.compile().expect("ikon gagal dipasang");
}

/// Aturan iklan diolah sekali saat build, jadi aplikasi tinggal memuat hasilnya.
fn build_engine() {
    use adblock::{lists::{FilterSet, ParseOptions}, Engine};
    let mut set = FilterSet::new(false);
    for name in ["easylist", "easyprivacy", "filters", "privacy"] {
        let path = format!("filter/{name}.txt");
        println!("cargo:rerun-if-changed={path}");
        set.add_filter_list(std::fs::read_to_string(path).unwrap(), ParseOptions::default());
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let data = Engine::new_with_filter_set(set).serialize();
    std::fs::write(out.join("engine.bin"), miniz_oxide::deflate::compress_to_vec(&data, 9)).unwrap();
}
