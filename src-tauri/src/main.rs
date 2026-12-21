#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod desktop;
mod startup;
mod updates;

use elsewhere_engine::Node;
use tauri::Manager;

fn main() {
    let profile = std::env::var_os("ELSEWHERE_PROFILE").map(std::path::PathBuf::from);
    let mut builder = tauri::Builder::default();
    if profile.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == startup::ARG) {
                desktop::show(app)
            }
        }));
    }
    #[cfg(not(windows))]
    let builder = builder.plugin(
        tauri_plugin_autostart::Builder::new()
            .arg(startup::ARG)
            .build(),
    );
    let app = builder
        .manage(updates::Updates::default())
        .manage(commands::PreviewScan::default())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let path = profile.unwrap_or(app.path().app_local_data_dir()?);
            let node = tauri::async_runtime::block_on(async {
                if std::env::var_os("ELSEWHERE_LOOPBACK").is_some() {
                    Node::isolated(path).await
                } else {
                    Node::open(path).await
                }
            })?;
            app.manage(node.clone());
            if node.settings().start_at_login {
                // Login registration must never prevent a manual launch.
                if let Err(error) = startup::apply(app.handle(), true) {
                    eprintln!("{error:#}");
                }
            }
            desktop::install(app, node.clone());
            updates::request(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            updates::update_guard,
            updates::update_status,
            startup::startup_warning,
            commands::snapshot,
            commands::action,
            commands::link,
            commands::server_folder,
            commands::invitation,
            commands::pick_folder,
            commands::preview_folder,
            commands::stop_preview,
            commands::test_rules,
            commands::copy_code,
            commands::restart
        ])
        .build(tauri::generate_context!())
        .expect("Unable to start Elsewhere");
    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            desktop::show(app);
        }
        if let tauri::RunEvent::Exit = event {
            let node = app.state::<Node>();
            tauri::async_runtime::block_on(async {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(4), node.shutdown()).await;
            });
        }
    });
}
