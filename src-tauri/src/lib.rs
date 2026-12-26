pub mod autostart;
pub mod commands;

use std::sync::atomic::{AtomicBool, Ordering};

use launcher_core::settings::AppSettings;
use launcher_core::LauncherContext;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tracing_subscriber::EnvFilter;

/// Runtime-only mirror of settings that window/tray event handlers need synchronously.
#[derive(Debug, Default)]
pub struct RuntimeFlags {
    close_to_tray: AtomicBool,
    tray_available: AtomicBool,
}

impl RuntimeFlags {
    pub fn apply_settings(&self, settings: &AppSettings) {
        self.close_to_tray
            .store(settings.general.close_to_tray, Ordering::Relaxed);
    }

    pub fn close_to_tray(&self) -> bool {
        self.close_to_tray.load(Ordering::Relaxed)
    }

    /// Records whether the system tray icon was created; closing to the tray is only
    /// safe when a tray icon exists to restore the window.
    pub fn set_tray_available(&self, available: bool) {
        self.tray_available.store(available, Ordering::Relaxed);
    }

    pub fn tray_available(&self) -> bool {
        self.tray_available.load(Ordering::Relaxed)
    }

    /// Whether closing the main window should hide it instead of exiting the app.
    pub fn should_hide_on_close(&self) -> bool {
        self.close_to_tray() && self.tray_available()
    }
}

/// Restores, focuses, and shows the main launcher window.
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Creates the system tray icon with Show/Quit actions.
fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Aetheris Launcher", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Aetheris Launcher")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

/// Applies side effects that depend on persisted settings (tray behavior and autostart).
pub fn sync_runtime_settings(app: &AppHandle, previous: &AppSettings, saved: &AppSettings) {
    if let Some(flags) = app.try_state::<RuntimeFlags>() {
        flags.apply_settings(saved);
    }
    if previous.general.launch_on_startup != saved.general.launch_on_startup {
        if let Err(err) = autostart::set_enabled(saved.general.launch_on_startup) {
            tracing::warn!(error = %err, "Failed to update launch-on-startup registration");
        }
    }
}

/// Initializes logging, `LauncherContext`, and the Tauri 2 application runtime.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let ctx = tauri::async_runtime::block_on(LauncherContext::initialize())
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error>)?;
            let settings = tauri::async_runtime::block_on(ctx.settings());
            let flags = RuntimeFlags::default();
            flags.apply_settings(&settings);

            // Re-register or clean up the OS autostart entry so it tracks both the
            // persisted setting and the current executable location.
            if let Err(err) = autostart::set_enabled(settings.general.launch_on_startup) {
                tracing::warn!(error = %err, "Failed to synchronize launch-on-startup registration");
            }

            // A failed tray (for example a Linux desktop without an AppIndicator host)
            // must not break startup; close-to-tray is then disabled at runtime.
            match setup_tray(app.handle()) {
                Ok(()) => flags.set_tray_available(true),
                Err(err) => tracing::warn!(
                    error = %err,
                    "System tray icon could not be created; close-to-tray will exit normally"
                ),
            }

            app.manage(flags);
            app.manage(ctx);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if let Some(flags) = window.app_handle().try_state::<RuntimeFlags>() {
                    if flags.should_hide_on_close() {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap_launcher,
            commands::get_settings,
            commands::update_settings,
            commands::reset_settings,
            commands::get_storage_stats,
            commands::open_launcher_directory,
            commands::open_instance_directory,
            commands::list_accounts,
            commands::begin_microsoft_pkce_login,
            commands::finish_microsoft_pkce_login,
            commands::cancel_microsoft_login,
            commands::create_offline_account,
            commands::switch_account,
            commands::remove_account,
            commands::fetch_version_manifest,
            commands::detect_java_installations,
            commands::install_java_runtime,
            commands::prepare_minecraft_version,
            commands::launch_vanilla_game,
            commands::cancel_active_download,
            commands::list_running_games,
            commands::stop_running_game,
            commands::list_instances,
            commands::create_instance,
            commands::update_instance,
            commands::duplicate_instance,
            commands::delete_instance,
            commands::export_instance,
            commands::import_instance,
            commands::list_loader_versions,
            commands::launch_instance,
            commands::search_mods,
            commands::list_mod_versions,
            commands::install_mod,
            commands::install_content,
            commands::list_installed_content,
            commands::uninstall_content,
            commands::list_installed_mods,
            commands::list_mod_icons,
            commands::toggle_mod,
            commands::remove_mod,
            commands::import_local_mod,
            commands::install_modpack_file,
            commands::install_modpack_url,
            commands::check_modpack_updates,
            commands::switch_modpack_version,
            commands::resolve_instance_icons,
            commands::export_instance_mrpack,
            commands::list_servers,
            commands::save_server,
            commands::delete_server,
            commands::ping_server,
            commands::launch_server,
            commands::list_instance_files,
            commands::import_instance_file,
            commands::delete_instance_file,
            commands::check_launcher_updates,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aetheris Launcher");
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init();
}
