fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        embed_resource::compile("resources/parsel.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
    println!("cargo:rerun-if-changed=resources/parsel.rc");
    println!("cargo:rerun-if-changed=resources/parsel.manifest");
}
