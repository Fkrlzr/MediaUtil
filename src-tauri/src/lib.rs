mod bin_manager;
mod compressor;
mod image_conv;
mod settings;
mod youtube;

use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tokio::sync::Mutex;

use crate::bin_manager::{
    download_ffmpeg, download_or_update_ytdlp, get_dependency_status, open_path_in_explorer,
    std_cmd_no_window, DependencyStatus, ToolStatus,
};
use crate::compressor::{compress_video, probe_video, CompressRequest, CompressResult, VideoInfo};
use crate::image_conv::{convert_images, ImageConvertBatchResult, ImageConvertRequest};
use crate::settings::{load_settings, save_settings, AppSettings};
use crate::youtube::{
    analyze_youtube, download_youtube, ActiveJobs, YoutubeDownloadRequest, YoutubeDownloadResult,
    YoutubeMetadata,
};

struct AppState {
    jobs: ActiveJobs,
}

#[tauri::command]
fn get_settings() -> AppSettings {
    load_settings()
}

#[tauri::command]
fn update_settings(settings: AppSettings) -> Result<AppSettings, String> {
    save_settings(&settings)?;
    Ok(settings)
}

#[tauri::command]
async fn check_dependencies() -> DependencyStatus {
    get_dependency_status().await
}

#[tauri::command]
async fn update_ytdlp(app: AppHandle) -> Result<ToolStatus, String> {
    download_or_update_ytdlp(&app).await
}

#[tauri::command]
async fn install_ffmpeg(app: AppHandle) -> Result<ToolStatus, String> {
    download_ffmpeg(&app).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FileBasicInfo {
    path: String,
    name: String,
    ext: String,
    size_bytes: u64,
}

#[tauri::command]
fn get_files_info(paths: Vec<String>) -> Vec<FileBasicInfo> {
    paths
        .into_iter()
        .filter_map(|p| {
            let path = std::path::Path::new(&p);
            let meta = std::fs::metadata(path).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some(FileBasicInfo {
                name: path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                ext: path
                    .extension()
                    .map(|s| s.to_string_lossy().to_uppercase())
                    .unwrap_or_default(),
                size_bytes: meta.len(),
                path: p,
            })
        })
        .collect()
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    open_path_in_explorer(&path)
}

#[tauri::command]
async fn cancel_job(state: State<'_, AppState>, job_id: String) -> Result<(), String> {
    let pid = state.jobs.lock().await.remove(&job_id);
    if let Some(pid) = pid {
        #[cfg(windows)]
        {
            let _ = std_cmd_no_window("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .output();
        }
    }
    Ok(())
}

#[tauri::command]
async fn yt_analyze(url: String) -> Result<YoutubeMetadata, String> {
    analyze_youtube(url).await
}

#[tauri::command]
async fn yt_download(
    app: AppHandle,
    state: State<'_, AppState>,
    req: YoutubeDownloadRequest,
) -> Result<YoutubeDownloadResult, String> {
    download_youtube(app, state.jobs.clone(), req).await
}

#[tauri::command]
async fn video_probe(path: String) -> Result<VideoInfo, String> {
    probe_video(path).await
}

#[tauri::command]
async fn video_compress(
    app: AppHandle,
    state: State<'_, AppState>,
    req: CompressRequest,
) -> Result<CompressResult, String> {
    compress_video(app, state.jobs.clone(), req).await
}

#[tauri::command]
async fn image_convert(
    app: AppHandle,
    req: ImageConvertRequest,
) -> Result<ImageConvertBatchResult, String> {
    convert_images(app, req).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            jobs: Arc::new(Mutex::new(HashMap::new())),
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            check_dependencies,
            update_ytdlp,
            install_ffmpeg,
            get_files_info,
            open_folder,
            cancel_job,
            yt_analyze,
            yt_download,
            video_probe,
            video_compress,
            image_convert,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MediaUtil");
}
