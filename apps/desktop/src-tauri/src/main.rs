// Without this, release builds on Windows open a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sign_in;

use sign_in::{Keychain, SavedSignIn};
use tauri::{Manager, State};

fn main() {
    let profile = development_profile();
    let mut builder = tauri::Builder::default();

    // Two copies would share a refresh token that works only once, so a second launch focuses
    // the first. A development profile is a separate sign-in, so it may run beside it.
    if profile.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                // Best effort: if the window cannot be raised, the second launch still exits.
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }

    builder
        .manage(Keychain::new(profile.as_deref()))
        .invoke_handler(tauri::generate_handler![
            load_sign_in,
            save_sign_in,
            forget_sign_in
        ])
        .setup(move |app| {
            let config = app
                .config()
                .app
                .windows
                .first()
                .ok_or("tauri.conf.json defines no window")?
                .clone();
            let mut window = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
            if let Some(profile) = &profile {
                // Its own web storage too, so the theme and anything else saved stays apart.
                let dir = app
                    .path()
                    .app_local_data_dir()?
                    .join("profiles")
                    .join(profile);
                window = window
                    .data_directory(dir)
                    .title(format!("Murmur ({profile})"));
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the desktop app failed to start");
}

/// `MURMUR_PROFILE=<name>` runs another copy with its own sign-in. Only development builds read it.
fn development_profile() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("MURMUR_PROFILE").ok().filter(|name| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

// Keychains can be slow or ask the person something, so these run off the main thread.

#[tauri::command]
async fn load_sign_in(keychain: State<'_, Keychain>) -> Result<Option<SavedSignIn>, String> {
    let keychain = keychain.inner().clone();
    run_blocking(move || keychain.load()).await
}

#[tauri::command]
async fn save_sign_in(keychain: State<'_, Keychain>, sign_in: SavedSignIn) -> Result<(), String> {
    let keychain = keychain.inner().clone();
    run_blocking(move || keychain.save(&sign_in)).await
}

#[tauri::command]
async fn forget_sign_in(keychain: State<'_, Keychain>) -> Result<(), String> {
    let keychain = keychain.inner().clone();
    run_blocking(move || keychain.forget()).await
}

async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}
