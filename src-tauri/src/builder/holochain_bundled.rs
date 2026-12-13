use crate::config::{APP_ID, HAPP_BUNDLE_BYTES};
#[cfg(target_os = "android")]
use crate::android_barcode_scanner;
use crate::happ_update;
use holochain_types::prelude::{AppBundleSource, AppStatus, InstallAppPayload};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Builder, Listener, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_holochain::{
    vec_to_locked, HolochainExt, HolochainPluginConfig, NetworkConfig, WindowOptions, EVENT_READY,
    EVENT_SETUP_FAILED,
};
use uuid::Uuid;

pub const BOOTSTRAP_URL: &'static str = "https://relay2.volla.tech/";

pub const IROH_RELAY_URL: &'static str = "https://iroh-relay.volla.tech/";

pub fn setup_builder<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    // Before the plugin starts lair, so the conductor opens the carried 1.x
    // keystore instead of creating an empty one. If carrying fails, the
    // conductor must not start at all: it would create that empty keystore,
    // and the carry would never be tried again.
    if let Err(e) = crate::migration_identity::carry_keystore_forward(&holochain_dir()) {
        return builder.setup(move |app| {
            report_setup_failure(app.handle().clone(), &e);
            Ok(())
        });
    }

    builder
        .plugin(tauri_plugin_holochain::init(
            vec_to_locked(vec![]),
            HolochainPluginConfig::new(holochain_dir(), network_config()),
        ))
        .setup(|app| {
            crate::migration_identity::report_carry_outcome();

            let handle = app.handle().clone();
            let handle_fail = app.handle().clone();
            app.handle().listen(EVENT_SETUP_FAILED, move |event| {
                let error = anyhow::anyhow!("holochain setup failed: {}", event.payload());
                report_setup_failure(handle_fail.clone(), &error);
            });

            let handle_event = handle.clone();
            app.handle().listen(EVENT_READY, move |_event| {
                open_main_window_once(handle_event.clone());
            });

            // The plugin can become ready *before* Tauri runs this setup hook —
            // the conductor boots in about a second on a warm machine, while
            // this closure only runs after every plugin has initialised. When
            // that happens EVENT_READY is emitted before the listener above
            // exists, the event is lost (Tauri events have no replay), and the
            // app waits on the splashscreen forever.
            //
            // So also check whether the runtime is already up. Whichever path
            // fires first wins; `open_main_window_once` makes sure the work
            // happens exactly once.
            //
            // Ask for the runtime itself: with the 0.7 plugin `holochain()`
            // succeeds as soon as the plugin is registered, before the
            // conductor has started, and `runtime()` then panics — killing the
            // startup task and leaving the splashscreen up. A boot that already
            // failed is lost the same way as EVENT_READY, so it is reported
            // here too. When it is still booting, the listeners above cover it.
            let boot = handle
                .holochain()
                .and_then(|holochain| holochain.try_runtime());
            match boot {
                Ok(_) => {
                    log::info!(
                        "holochain runtime was already running when the setup hook ran; \
                         starting the main window without waiting for the event"
                    );
                    open_main_window_once(handle.clone());
                }
                Err(tauri_plugin_holochain::Error::SetupFailed(cause)) => {
                    let error = anyhow::anyhow!("holochain setup failed: {cause}");
                    report_setup_failure(handle.clone(), &error);
                }
                Err(_) => {}
            }

            Ok(())
        })
}

/// Guards against running the startup sequence twice when both EVENT_READY and
/// the already-running check fire.
static MAIN_WINDOW_STARTED: AtomicBool = AtomicBool::new(false);

fn open_main_window_once<R: Runtime>(handle: AppHandle<R>) {
    if MAIN_WINDOW_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    tauri::async_runtime::spawn(async move {
        if let Err(e) = setup(handle.clone()).await {
            report_setup_failure(handle, &e);
            return;
        }

        let mut window_options = WindowOptions::default();
        #[cfg(desktop)]
        {
            window_options.title = Some(String::from("Volla Messages"));
        }

        #[cfg_attr(not(debug_assertions), allow(unused_variables))]
        let main_window = handle
            .holochain()
            .expect("Failed to get holochain")
            .main_window_builder(String::from("main"), Some(APP_ID.into()), window_options)
            .await
            .expect("Failed to build window")
            .build()
            .expect("Failed to open main window");

        // Open devtools for debugging (dev builds only; never in production/release builds)
        #[cfg(debug_assertions)]
        main_window.open_devtools();

        #[cfg(desktop)]
        {
            // After it's done, close the splashscreen and display the main window
            if let Some(splashscreen_window) = handle.get_webview_window("splashscreen") {
                let _ = splashscreen_window.close();
            }
        }

        // Load barcode scanner plugin if on supported platform
        // It is necessary to load this after we have created the new 'main' webview
        //  which will be calling into it
        #[cfg(target_os = "android")]
        handle
            .plugin(android_barcode_scanner::init())
            .expect("Failed to initialize android_barcode_scanner");

        #[cfg(all(mobile, not(target_os = "android")))]
        handle
            .plugin(tauri_plugin_barcode_scanner::init())
            .expect("Failed to initialize tauri_plugin_barcode_scanner");
    });
}

// Very simple setup for now:
// - On app start:
//   - If our hApp is not installed, this is the first time the app is opened: install our hApp
//   - If our hApp **is** installed, check whether the bundled hApp changed since the
//     last run and update the coordinator zomes if it did
async fn setup<R: Runtime>(handle: AppHandle<R>) -> anyhow::Result<()> {
    // `try_runtime` rather than `runtime`: an error is reported, a panic in
    // this spawned task would silently leave the app on the splashscreen.
    let runtime = handle.holochain()?.try_runtime()?;

    if !runtime.is_app_installed(APP_ID.into()).await? {
        let install_payload = |agent_key| InstallAppPayload {
            source: AppBundleSource::Bytes(HAPP_BUNDLE_BYTES.to_vec().into()),
            agent_key,
            installed_app_id: Some(APP_ID.into()),
            // Generate a random network seed so every user has their own private DHT for storing contacts
            network_seed: Some(Uuid::new_v4().to_string()),
            roles_settings: Some(HashMap::new()),
            ignore_genesis_failure: false,
            restore_from_dht: false,
        };

        // Install under the 1.x agent when its keystore was carried over, so
        // membrane proofs naming that agent still admit it to its private
        // conversations. A failure here is never answered with a new agent:
        // that would lose the old identity for good, so the next launch tries
        // again instead.
        let agent_key =
            crate::migration_identity::agent_to_install_under(&runtime, &holochain_dir()).await?;
        runtime.install_app_if_missing(install_payload(agent_key), true).await?;
        happ_update::record_installed_bundle_hash(&holochain_dir(), APP_ID, HAPP_BUNDLE_BYTES)?;
    } else {
        happ_update::update_app_if_necessary(&runtime, &holochain_dir(), APP_ID, HAPP_BUNDLE_BYTES)
            .await?;
    }

    ensure_app_enabled(&runtime).await
}

/// Enable the app if an earlier launch left it disabled.
///
/// `install_app_if_missing` installs and then enables in two steps, and only
/// enables an app it has just installed; a coordinator update disables and
/// re-enables it. A launch cut short between either pair leaves the app
/// disabled, and nothing else would ever enable it again. This app has no way for the user to
/// disable it, so a disabled app is always one of those.
async fn ensure_app_enabled(runtime: &tauri_plugin_holochain::Runtime) -> anyhow::Result<()> {
    let app = runtime
        .list_apps()
        .await?
        .into_iter()
        .find(|app| app.installed_app_id == APP_ID)
        .ok_or_else(|| anyhow::anyhow!("{APP_ID} is not installed"))?;

    if let AppStatus::Disabled(reason) = app.status {
        log::warn!("{APP_ID} was left disabled ({reason:?}); enabling it");
        // Not fatal: refusing to start would gain nothing, while an open app
        // still shows the user what they have, and the next launch tries again.
        if let Err(e) = runtime.enable_app(APP_ID.into()).await {
            log::error!("could not enable {APP_ID}: {e:?}");
        }
    }
    Ok(())
}

/// Guards against showing the failure dialog twice when both
/// EVENT_SETUP_FAILED and the already-failed check fire.
static SETUP_FAILURE_REPORTED: AtomicBool = AtomicBool::new(false);

/// Tell the user startup failed, then quit. Without this a failed setup
/// leaves the splashscreen up forever with no explanation.
fn report_setup_failure<R: Runtime>(handle: AppHandle<R>, error: &anyhow::Error) {
    log::error!("setup failed: {error:?}");
    if SETUP_FAILURE_REPORTED.swap(true, Ordering::SeqCst) {
        return;
    }

    let message = format!(
        "Volla Messages could not finish starting. Your account and messages are kept \
         as they are.\n\nPlease open the app again. If this keeps happening, please \
         contact support.\n\nDetails: {error:#}"
    );
    handle
        .dialog()
        .message(message)
        .title("Volla Messages")
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}

fn network_config() -> NetworkConfig {
    let mut config = NetworkConfig::default();
    config.bootstrap_url = url2::url2!("{}", BOOTSTRAP_URL);
    config.relay_url = url2::url2!("{}", IROH_RELAY_URL);
    config
}

fn holochain_dir() -> PathBuf {
    if tauri::is_dev() {
        #[cfg(target_os = "android")]
        {
            app_dirs2::app_root(
                app_dirs2::AppDataType::UserCache,
                &app_dirs2::AppInfo {
                    name: APP_ID,
                    author: std::env!("CARGO_PKG_AUTHORS"),
                },
            )
            .expect("Could not get the UserCache directory")
        }
        #[cfg(not(target_os = "android"))]
        {
            let tmp_dir =
                tempdir::TempDir::new(APP_ID).expect("Could not create temporary directory");

            // Convert `tmp_dir` into a `Path`, destroying the `TempDir`
            // without deleting the directory.
            let tmp_path = tmp_dir.into_path();
            tmp_path
        }
    } else {
        app_dirs2::app_root(
            app_dirs2::AppDataType::UserData,
            &app_dirs2::AppInfo {
                name: APP_ID,
                author: std::env!("CARGO_PKG_AUTHORS"),
            },
        )
        .expect("Could not get app root")
        .join("holochain")
        .join(get_version())
    }
}

fn get_version() -> String {
    let semver = std::env!("CARGO_PKG_VERSION");

    if semver.starts_with("0.0.") {
        return semver.to_string();
    }

    if semver.starts_with("0.") {
        let v: Vec<&str> = semver.split(".").collect();
        return format!("{}.{}", v[0], v[1]);
    }
    let v: Vec<&str> = semver.split(".").collect();
    return format!("{}", v[0]);
}
