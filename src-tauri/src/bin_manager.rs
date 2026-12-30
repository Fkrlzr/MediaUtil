use futures_util::StreamExt;
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter};
use tokio::process::Command;

use crate::settings::app_data_root;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn cmd_no_window(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn std_cmd_no_window(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn bin_dir() -> PathBuf {
    app_data_root().join("bin")
}

pub fn resolve_binary(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    // 1. Local app bin directory
    let local = bin_dir().join(&exe);
    if local.is_file() {
        return Some(local);
    }

    // 2. Adjacent to executable (portable bundle)
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            let sibling = dir.join("bin").join(&exe);
            if sibling.is_file() {
                return Some(sibling);
            }
            let direct = dir.join(&exe);
            if direct.is_file() {
                return Some(direct);
            }
        }
    }

    // 3. System PATH
    if let Ok(paths) = std::env::var("PATH") {
        for p in std::env::split_paths(&paths) {
            let candidate = p.join(&exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyStatus {
    pub ytdlp: ToolStatus,
    pub ffmpeg: ToolStatus,
    pub ffprobe: ToolStatus,
    pub gpu_encoders: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadToolProgress {
    pub tool: String,
    pub percent: f64,
    pub message: String,
}

async fn read_version(path: &Path, arg: &str) -> Option<String> {
    let out = cmd_no_window(path)
        .arg(arg)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        None
    } else {
        Some(first.chars().take(64).collect())
    }
}

pub async fn detect_gpu_encoders(ffmpeg: &Path) -> Vec<String> {
    let out = match cmd_no_window(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await
    {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let candidates = [
        "h264_nvenc",
        "hevc_nvenc",
        "h264_qsv",
        "hevc_qsv",
        "h264_amf",
        "hevc_amf",
    ];
    candidates
        .iter()
        .filter(|enc| text.contains(*enc))
        .map(|s| s.to_string())
        .collect()
}

pub async fn get_dependency_status() -> DependencyStatus {
    let ytdlp_path = resolve_binary("yt-dlp");
    let ffmpeg_path = resolve_binary("ffmpeg");
    let ffprobe_path = resolve_binary("ffprobe");

    let ytdlp_ver = match &ytdlp_path {
        Some(p) => read_version(p, "--version").await,
        None => None,
    };
    let ffmpeg_ver = match &ffmpeg_path {
        Some(p) => read_version(p, "-version").await,
        None => None,
    };
    let ffprobe_ver = match &ffprobe_path {
        Some(p) => read_version(p, "-version").await,
        None => None,
    };
    let gpu_encoders = match &ffmpeg_path {
        Some(p) => detect_gpu_encoders(p).await,
        None => Vec::new(),
    };

    DependencyStatus {
        ytdlp: ToolStatus {
            installed: ytdlp_path.is_some(),
            path: ytdlp_path.map(|p| p.to_string_lossy().to_string()),
            version: ytdlp_ver,
        },
        ffmpeg: ToolStatus {
            installed: ffmpeg_path.is_some(),
            path: ffmpeg_path.map(|p| p.to_string_lossy().to_string()),
            version: ffmpeg_ver,
        },
        ffprobe: ToolStatus {
            installed: ffprobe_path.is_some(),
            path: ffprobe_path.map(|p| p.to_string_lossy().to_string()),
            version: ffprobe_ver,
        },
        gpu_encoders,
    }
}

pub async fn download_or_update_ytdlp(app: &AppHandle) -> Result<ToolStatus, String> {
    let dir = bin_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder bin: {e}"))?;
    let dest = dir.join("yt-dlp.exe");
    let tmp = dir.join("yt-dlp.exe.part");

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "yt-dlp".into(),
            percent: 5.0,
            message: "Menghubungi GitHub Releases yt-dlp...".into(),
        },
    );

    let client = reqwest::Client::builder()
        .user_agent("MediaUtil/1.0")
        .build()
        .map_err(|e| format!("Gagal inisialisasi HTTP client: {e}"))?;

    let url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|_| "Koneksi terputus saat mengunduh yt-dlp.".to_string())?;

    if !resp.status().is_success() {
        return Err(format!("Server mengembalikan status {} saat mengunduh yt-dlp.", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut stream = resp.bytes_stream();
    let mut file = std::fs::File::create(&tmp)
        .map_err(|e| format!("Gagal membuat file sementara yt-dlp: {e}"))?;
    let mut downloaded: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|_| "Koneksi terputus saat mengunduh yt-dlp.".to_string())?;
        file.write_all(&data)
            .map_err(|e| format!("Gagal menulis yt-dlp.exe: {e}"))?;
        downloaded += data.len() as u64;
        let pct = if total > 0 {
            (downloaded as f64 / total as f64) * 95.0
        } else {
            50.0
        };
        let _ = app.emit(
            "tool-progress",
            DownloadToolProgress {
                tool: "yt-dlp".into(),
                percent: pct,
                message: format!(
                    "Mengunduh yt-dlp ({:.1} MB)...",
                    downloaded as f64 / (1024.0 * 1024.0)
                ),
            },
        );
    }
    drop(file);

    if dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("Gagal memindahkan yt-dlp.exe ke lokasi akhir: {e}"))?;

    let version = read_version(&dest, "--version").await;
    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "yt-dlp".into(),
            percent: 100.0,
            message: format!("yt-dlp siap ({})", version.as_deref().unwrap_or("terbaru")),
        },
    );

    Ok(ToolStatus {
        installed: true,
        path: Some(dest.to_string_lossy().to_string()),
        version,
    })
}

pub async fn download_ffmpeg(app: &AppHandle) -> Result<ToolStatus, String> {
    let dir = bin_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder bin: {e}"))?;
    let zip_path = dir.join("ffmpeg-essentials.zip.part");

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 2.0,
            message: "Mengunduh FFmpeg Essentials (~80 MB)...".into(),
        },
    );

    let client = reqwest::Client::builder()
        .user_agent("MediaUtil/1.0")
        .build()
        .map_err(|e| format!("Gagal inisialisasi HTTP client: {e}"))?;

    let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|_| "Koneksi terputus saat mengunduh FFmpeg.".to_string())?;

    if !resp.status().is_success() {
        return Err(format!("Server mengembalikan status {} saat mengunduh FFmpeg.", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut stream = resp.bytes_stream();
    let mut file = std::fs::File::create(&zip_path)
        .map_err(|e| format!("Gagal membuat arsip sementara FFmpeg: {e}"))?;
    let mut downloaded: u64 = 0;
    let mut last_pct: i32 = -1;

    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|_| "Koneksi terputus saat mengunduh FFmpeg.".to_string())?;
        file.write_all(&data)
            .map_err(|e| format!("Gagal menulis arsip FFmpeg: {e}"))?;
        downloaded += data.len() as u64;
        let pct = if total > 0 {
            (downloaded as f64 / total as f64) * 85.0
        } else {
            45.0
        };
        let ipct = pct as i32;
        if ipct != last_pct {
            last_pct = ipct;
            let _ = app.emit(
                "tool-progress",
                DownloadToolProgress {
                    tool: "ffmpeg".into(),
                    percent: pct,
                    message: format!(
                        "Mengunduh FFmpeg ({:.1} / {:.1} MB)...",
                        downloaded as f64 / (1024.0 * 1024.0),
                        total as f64 / (1024.0 * 1024.0)
                    ),
                },
            );
        }
    }
    drop(file);

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 90.0,
            message: "Mengekstrak ffmpeg.exe dan ffprobe.exe...".into(),
        },
    );

    let zip_clone = zip_path.clone();
    let dir_clone = dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let f = std::fs::File::open(&zip_clone)
            .map_err(|e| format!("Gagal membuka arsip FFmpeg: {e}"))?;
        let mut archive = zip::ZipArchive::new(f)
            .map_err(|e| format!("Arsip FFmpeg rusak atau tidak valid: {e}"))?;

        let mut extracted_ffmpeg = false;
        let mut extracted_ffprobe = false;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("Gagal membaca isi arsip: {e}"))?;
            let name = entry.name().to_string();
            if name.ends_with("/bin/ffmpeg.exe") || name == "ffmpeg.exe" {
                let mut out = std::fs::File::create(dir_clone.join("ffmpeg.exe"))
                    .map_err(|e| format!("Gagal menulis ffmpeg.exe: {e}"))?;
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| format!("Gagal mengekstrak ffmpeg.exe: {e}"))?;
                extracted_ffmpeg = true;
            } else if name.ends_with("/bin/ffprobe.exe") || name == "ffprobe.exe" {
                let mut out = std::fs::File::create(dir_clone.join("ffprobe.exe"))
                    .map_err(|e| format!("Gagal menulis ffprobe.exe: {e}"))?;
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| format!("Gagal mengekstrak ffprobe.exe: {e}"))?;
                extracted_ffprobe = true;
            }
            if extracted_ffmpeg && extracted_ffprobe {
                break;
            }
        }

        let _ = std::fs::remove_file(&zip_clone);
        if !extracted_ffmpeg || !extracted_ffprobe {
            return Err("Binary ffmpeg.exe / ffprobe.exe tidak ditemukan di dalam arsip.".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Task ekstraksi gagal: {e}"))??;

    let ffmpeg_dest = dir.join("ffmpeg.exe");
    let version = read_version(&ffmpeg_dest, "-version").await;
    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 100.0,
            message: "FFmpeg dan FFprobe siap digunakan.".into(),
        },
    );

    Ok(ToolStatus {
        installed: true,
        path: Some(ffmpeg_dest.to_string_lossy().to_string()),
        version,
    })
}

pub fn open_path_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("Lokasi tidak ditemukan: {path}"));
    }
    #[cfg(windows)]
    {
        if p.is_file() {
            std_cmd_no_window("explorer.exe")
                .arg(format!("/select,{}", p.display()))
                .spawn()
                .map_err(|e| format!("Gagal membuka File Explorer: {e}"))?;
        } else {
            std_cmd_no_window("explorer.exe")
                .arg(p)
                .spawn()
                .map_err(|e| format!("Gagal membuka File Explorer: {e}"))?;
        }
    }
    Ok(())
}

pub fn notify_windows(title: &str, body: &str) {
    #[cfg(windows)]
    {
        let _ = tauri_winrt_notification::Toast::new(
            tauri_winrt_notification::Toast::POWERSHELL_APP_ID,
        )
        .title(title)
        .text1(body)
        .show();
    }
}
