fn main() {
    // Listing the commands makes each one need a permission, which `capabilities/main.json` grants.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "load_sign_in",
        "save_sign_in",
        "forget_sign_in",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("the Tauri build script failed");
}
