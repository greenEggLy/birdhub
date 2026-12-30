#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod annotations;
mod archive;
mod atlas;
mod library;
mod maintenance;
#[cfg(test)]
mod tests;

use annotations::{Bird, Catalogue, Changes, Edit, Scope};
use anyhow::{Context, Result};
use archive::FileInfo;
use birdhub_preview::{Preview, Size};
use library::{Library, Report, Snapshot};
use maintenance::{Operation, Pending, Plan, Status};
use std::{path::PathBuf, process::Command};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{Mutex, RwLock, Semaphore};

struct Store {
    library: Library,
    catalogue: Catalogue,
    scans: Semaphore,
    previews: Semaphore,
    access: RwLock<()>,
    pending: Mutex<Option<Pending>>,
}

type Reply<T> = std::result::Result<T, String>;

async fn background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn snapshot(state: State<'_, Store>) -> Reply<Snapshot> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    background(move || lib.snapshot()).await
}

#[tauri::command]
async fn classification(state: State<'_, Store>) -> Reply<atlas::Classification> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    let catalogue = state.catalogue.clone();
    background(move || lib.current(&catalogue)?.classification()).await
}

#[tauri::command]
async fn find_birds(state: State<'_, Store>, term: String, scope: Scope) -> Reply<Vec<Bird>> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    let catalogue = state.catalogue.clone();
    background(move || lib.current(&catalogue)?.search(&lib, &term, scope)).await
}

#[tauri::command]
async fn annotate(state: State<'_, Store>, edit: Edit) -> Reply<Changes> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    let catalogue = state.catalogue.clone();
    background(move || lib.edit(&lib.current(&catalogue)?, edit)).await
}

#[tauri::command]
async fn save_note(state: State<'_, Store>, id: i64, note: String) -> Reply<()> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    background(move || lib.save_note(id, &note)).await
}

#[tauri::command]
async fn import_folder(app: AppHandle, state: State<'_, Store>) -> Reply<Option<Report>> {
    let _access = state.access.read().await;
    let _lock = state
        .scans
        .try_acquire()
        .map_err(|_| "正在扫描目录，请稍候")?;
    let lib = state.library.clone();
    background(move || {
        let Some(path) = app
            .dialog()
            .file()
            .set_title("选择照片目录")
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let path = path.into_path()?;
        app.emit("scan-progress", 0)?;
        Ok(Some(lib.import(&path, |n| {
            let _ = app.emit("scan-progress", n);
        })?))
    })
    .await
}

#[tauri::command]
async fn rescan(
    app: AppHandle,
    state: State<'_, Store>,
    folder_id: Option<i64>,
    verify: bool,
) -> Reply<Report> {
    let _access = state.access.read().await;
    let _lock = state
        .scans
        .try_acquire()
        .map_err(|_| "正在扫描目录，请稍候")?;
    let lib = state.library.clone();
    background(move || {
        lib.rescan(folder_id, verify, |n| {
            let _ = app.emit("scan-progress", n);
        })
    })
    .await
}

#[tauri::command]
async fn preview(state: State<'_, Store>, file_id: i64, size: &str) -> Reply<Preview> {
    let _access = state.access.read().await;
    let size = match size {
        "strip" => Size::Strip,
        "cover" => Size::Cover,
        "annotate" => Size::Annotate,
        "detail" => Size::Detail,
        _ => return Err("不支持的预览尺寸".into()),
    };
    let _permit = state.previews.acquire().await.map_err(|e| e.to_string())?;
    let lib = state.library.clone();
    background(move || {
        let path = lib.file(file_id)?;
        birdhub_preview::render(&path, &lib.cache, size)
    })
    .await
}

fn reveal_path(path: PathBuf) -> Result<()> {
    #[cfg(target_os = "macos")]
    let child = Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let child = Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let child = Command::new("xdg-open")
        .arg(path.parent().context("找不到目录")?)
        .spawn();
    child.context("无法打开文件管理器")?;
    Ok(())
}

#[tauri::command]
async fn reveal(state: State<'_, Store>, file_id: Option<i64>) -> Reply<()> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    background(move || {
        reveal_path(match file_id {
            Some(id) => lib.file(id)?,
            None => lib.db,
        })
    })
    .await
}

#[tauri::command]
async fn maintenance_status(state: State<'_, Store>) -> Reply<Status> {
    let _access = state.access.read().await;
    let lib = state.library.clone();
    let cat = state.catalogue.clone();
    background(move || lib.status(&cat)).await
}

#[tauri::command]
async fn create_backup(
    app: AppHandle,
    state: State<'_, Store>,
    external: bool,
) -> Reply<Option<FileInfo>> {
    let lib = state.library.clone();
    let cat = state.catalogue.clone();
    let _access = state.access.write().await;
    background(move || {
        let path = if external {
            let Some(path) = app
                .dialog()
                .file()
                .set_title("选择保存备份的目录")
                .blocking_pick_folder()
            else {
                return Ok(None);
            };
            path.into_path()?
        } else {
            lib.backups()
        };
        Ok(Some(lib.backup(&lib.current(&cat)?, &path, "manual")?))
    })
    .await
}

#[tauri::command]
async fn reveal_backup(state: State<'_, Store>, name: String) -> Reply<()> {
    let lib = state.library.clone();
    background(move || reveal_path(lib.local_backup(&name)?)).await
}

#[tauri::command]
async fn check_change(
    app: AppHandle,
    state: State<'_, Store>,
    operation: Operation,
    name: Option<String>,
) -> Reply<Option<Plan>> {
    let _access = state.access.write().await;
    let lib = state.library.clone();
    let cat = state.catalogue.clone();
    let mut slot = state.pending.lock().await;
    *slot = None;
    let candidate = background(move || {
        let path = match operation {
            Operation::Restore if name.is_some() => {
                Some(lib.local_backup(name.as_deref().unwrap())?)
            }
            Operation::Update | Operation::Restore => {
                let picker = app.dialog().file();
                let picker = if operation == Operation::Update {
                    picker
                        .set_title("选择 BirdHub 离线名录 taxonomy.db")
                        .add_filter("离线名录", &["db"])
                } else {
                    picker
                        .set_title("选择 BirdHub 图库备份")
                        .add_filter("图库备份", &["birdhub", "db"])
                };
                let Some(path) = picker.blocking_pick_file() else {
                    return Ok(None);
                };
                Some(path.into_path()?)
            }
            _ => None,
        };
        Ok(Some(lib.prepare(&cat, operation, path.as_deref())?))
    })
    .await?;
    *slot = candidate;
    Ok(slot.as_ref().map(|p| p.plan.clone()))
}

#[tauri::command]
async fn finish_change(
    state: State<'_, Store>,
    token: String,
    confirm: bool,
) -> Reply<Option<FileInfo>> {
    let _access = state.access.write().await;
    let mut slot = state.pending.lock().await;
    if !slot.as_ref().is_some_and(|p| p.plan.token == token) {
        return Err("预览已失效，请重新选择文件".into());
    }
    let pending = slot.take().unwrap();
    if !confirm {
        return Ok(None);
    }
    let lib = state.library.clone();
    let cat = state.catalogue.clone();
    background(move || lib.apply(&cat, pending).map(Some)).await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                if let Ok(Some(monitor)) = window.current_monitor() {
                    let area = monitor
                        .work_area()
                        .size
                        .to_logical::<f64>(monitor.scale_factor());
                    let width = (area.width - 48.).clamp(860., 1260.);
                    let height = (area.height - 76.).clamp(580., 824.);
                    window.set_size(tauri::LogicalSize::new(width, height))?;
                    window.center()?;
                }
            }
            let library = Library::open(
                &app.path().app_data_dir()?,
                app.path().app_cache_dir()?.join("previews"),
            )?;
            let catalogue = app.path().resource_dir()?.join("taxonomy.db");
            #[cfg(debug_assertions)]
            let catalogue = if catalogue.is_file() {
                catalogue
            } else {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.cache/public/taxonomy.db")
            };
            app.manage(Store {
                catalogue: Catalogue(catalogue),
                library,
                scans: Semaphore::new(1),
                previews: Semaphore::new(2),
                access: RwLock::new(()),
                pending: Mutex::new(None),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            maintenance_status,
            create_backup,
            reveal_backup,
            check_change,
            finish_change,
            classification,
            find_birds,
            annotate,
            save_note,
            import_folder,
            rescan,
            preview,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("BirdHub 启动失败");
}
