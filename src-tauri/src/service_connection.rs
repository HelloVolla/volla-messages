//! Lite reaches its Holochain conductor inside Volla Cloud Services (VCS). The
//! port and token change whenever VCS restarts, so the UI asks for them at
//! every start and after losing the connection, rather than relying on values
//! fixed when the window was built.

/// Connect to VCS and return fresh connection details (`appId`, `port` and
/// `token`), installing the app first if it is missing. Lite only.
#[tauri::command]
pub async fn connect_holochain_service(
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    #[cfg(all(feature = "holochain_service", mobile))]
    {
        // The plugin call blocks until VCS answers, which takes a while on a
        // first install.
        tauri::async_runtime::spawn_blocking(move || crate::builder::connect_service(&app))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(all(feature = "holochain_service", mobile)))]
    {
        let _ = app;
        Err("only the Lite app uses Volla Cloud Services".into())
    }
}
