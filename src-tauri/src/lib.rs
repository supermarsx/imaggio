mod conversion_gate;
mod convert;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

static CONVERSION_BUSY: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn select_file() -> Option<String> {
    rfd::FileDialog::new()
        .pick_file()
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn select_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn list_dir(dir_path: String) -> Result<Vec<String>, String> {
    let dir = PathBuf::from(dir_path);
    let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_file() {
            files.push(path.to_string_lossy().to_string());
        }
    }
    Ok(files)
}

#[tauri::command]
async fn convert(req: convert::ConvertRequest) -> Result<convert::ConvertResponse, String> {
    let permit = conversion_gate::ConversionPermit::acquire(&CONVERSION_BUSY)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        convert::dispatch(req)
    })
    .await
    .map_err(|_| "Conversion worker stopped unexpectedly.".to_owned())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            select_file,
            select_folder,
            list_dir,
            convert
        ])
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
