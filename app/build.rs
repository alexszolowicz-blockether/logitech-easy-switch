fn main() {
    println!("cargo::rerun-if-changed=../icon/icon.ico");
    println!("cargo::rerun-if-changed=../icon/icon.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        embed_resource::compile("../icon/icon.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
