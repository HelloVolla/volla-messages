mod builder;
use builder::setup_builder;
mod app_update;
mod config;
mod logs_export;
mod migration_export;
mod open_files;
mod service_connection;

#[cfg(all(mobile, target_os = "android"))]
mod android_barcode_scanner;

#[allow(unused_mut)]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // After an in-app update, the previous version may still be shutting
    // Holochain down; it must be gone before this one opens the same data.
    app_update::wait_for_previous_instance();

    // Before the conductor opens its databases: with many conversations the
    // default limit runs out, and the window turns white.
    open_files::raise_limit();

    let mut builder = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            migration_export::write_migration_export,
            migration_export::read_migration_export,
            migration_export::set_pending_enable,
            migration_export::get_pending_enable,
            migration_export::write_history_export,
            migration_export::read_history_export,
            migration_export::write_export_image,
            migration_export::list_export_images,
            migration_export::write_image_index,
            app_update::install_kind,
            app_update::install_desktop_update,
            logs_export::read_logs,
            service_connection::connect_holochain_service
        ])
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(
            tauri_plugin_log::Builder::default()
                // The plugin's desktop format, on every platform: on Android
                // it leaves out the time, since logcat has its own, but our
                // log files have to be lined up with other devices' logs.
                // UTC, like the export header.
                .format(|out, message, record| {
                    let now = tauri_plugin_log::TimezoneStrategy::UseUtc.get_now();
                    out.finish(format_args!(
                        "[{:04}-{:02}-{:02}][{:02}:{:02}:{:02}][{}][{}] {}",
                        now.year(),
                        u8::from(now.month()),
                        now.day(),
                        now.hour(),
                        now.minute(),
                        now.second(),
                        record.target(),
                        record.level(),
                        message
                    ))
                })
                // The defaults (one 40 KB file, deleted on rotation) held only
                // the last few seconds of these detailed logs. Two 5 MB files
                // keep about half an hour, and never more than 10 MB in total.
                .max_file_size(5_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(1))
                .level(log::LevelFilter::Warn)
                // Our own startup trace. Without this the default Warn filter
                // silently drops it, which makes a startup stall undiagnosable.
                .level_for("tauri_app_lib", log::LevelFilter::Info)
                .level_for("holochain", log::LevelFilter::Info)
                .level_for("holochain_p2p", log::LevelFilter::Debug)
                .level_for("holochain_runtime", log::LevelFilter::Info)
                .level_for("tauri_plugin_holochain", log::LevelFilter::Debug)
                .level_for("kitsune2_gossip", log::LevelFilter::Debug)
                .level_for("kitsune2_dht", log::LevelFilter::Debug)
                .level_for("kitsune2_core", log::LevelFilter::Debug)
                .level_for("kitsune2_api", log::LevelFilter::Debug)
                .level_for("kitsune2_bootstrap_client", log::LevelFilter::Debug)
                .level_for("kitsune2_transport_iroh", log::LevelFilter::Info)
                .level_for("iroh", log::LevelFilter::Warn)
                .build(),
        );
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    #[cfg(mobile)]
    {
        builder = builder.plugin(tauri_plugin_sharesheet::init());
    }

    setup_builder(builder)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
