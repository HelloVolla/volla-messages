use crate::config::{APP_ID, HAPP_BUNDLE_BYTES};
#[cfg(target_os = "android")]
use crate::android_barcode_scanner;
use tauri::{AppHandle, Builder, Runtime};
use tauri_plugin_holochain_service_client::{HolochainServiceClientExt, SetupAppConfig};
use uuid::Uuid;
use std::collections::HashMap;
use std::sync::Mutex;

pub fn setup_builder<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder
        .plugin(tauri_plugin_holochain_service_client::init())
        .setup(|app| {
            // Open the window without connection details: the UI asks for
            // fresh ones (`connect_holochain_service`) and keeps trying while
            // Volla Cloud Services is unreachable. Details fixed here would go
            // stale when it restarts, and a failure here left the window
            // without any.
            app.handle()
                .holochain_service_client()
                .main_window_builder(APP_ID.into(), None)?
                .build()?;

            // Load Android-local barcode scanner plugin
            // It is necessary to load this after we have created the new 'main' webview
            //  which will be calling into it
            #[cfg(target_os = "android")]
            app.handle()
                .plugin(android_barcode_scanner::init())
                .expect("Failed to initialize android_barcode_scanner");

            // Load upstream barcode scanner plugin on non-Android mobile platforms (iOS)
            #[cfg(all(mobile, not(target_os = "android")))]
            app.handle()
                .plugin(tauri_plugin_barcode_scanner::init())
                .expect("Failed to initialize tauri_plugin_barcode_scanner");

            Ok(())
        })
}

/// One call to Volla Cloud Services at a time. A reloaded page asks again
/// while an earlier call may still be running, and two calls could both try
/// to install the app. A call that Volla Cloud Services never answers keeps
/// the lock, and Lite then waits on "Connecting..." until it is restarted.
static CONNECTING: Mutex<()> = Mutex::new(());

/// Connect to Volla Cloud Services, install the app there if it is missing,
/// and return where the UI can reach it.
pub fn connect_service<R: Runtime>(handle: &AppHandle<R>) -> Result<serde_json::Value, String> {
    let _connecting = CONNECTING.lock().unwrap_or_else(|e| e.into_inner());
    let auth = handle
        .holochain_service_client()
        .connect_setup_app(SetupAppConfig {
            app_id: APP_ID.into(),
            happ_bundle_bytes: HAPP_BUNDLE_BYTES.into(),
            // Only used when the app is installed by this call.
            network_seed: Uuid::new_v4().to_string(),
            roles_settings: HashMap::new(),
            enable_after_install: true,
        })
        .map_err(|e| {
            log::warn!("could not connect to Volla Cloud Services: {e}");
            e.to_string()
        })?;

    Ok(serde_json::json!({
        "appId": APP_ID,
        "port": auth.port,
        "token": auth.authentication.token,
    }))
}
