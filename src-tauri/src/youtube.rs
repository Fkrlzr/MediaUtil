use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::Mutex;

use crate::bin_manager::{cmd_no_window, notify_windows, resolve_binary};
use crate::settings::load_settings;

pub type ActiveJobs = Arc<Mutex<std::collections::HashMap<String, u32>>>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeMetadata {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
    pub duration: f64,
    pub thumbnail: Option<String>,
    pub resolutions: Vec<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeDownloadRequest {
    pub job_id: String,
    pub url: String,
    pub format: String,      // "mp3" | "mp4"
    pub bitrate: Option<u32>, // 128 | 192 | 320
    pub resolution: Option<u32>, // 360 | 480 | 720 | 1080 | 1440 | 2160
    pub output_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeProgress {
    pub job_id: String,
    pub percent: f64,
    pub speed: String,
    pub eta: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeDownloadResult {
    pub job_id: String,
    pub output_path: String,
}

pub fn is_valid_youtube_url(url: &str) -> bool {
    let trimmed = url.trim().to_lowercase();
    (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && (trimmed.contains("youtube.com/watch")
            || trimmed.contains("youtu.be/")
            || trimmed.contains("youtube.com/shorts/")
            || trimmed.contains("music.youtube.com/watch"))
}

pub fn humanize_ytdlp_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    if lower.contains("private video") || lower.contains("members-only") || lower.contains("sign in to confirm") {
        "Video bersifat pribadi, terbatas, atau memerlukan login.".into()
    } else if lower.contains("video unavailable") || lower.contains("removed") || lower.contains("does not exist") {
        "Video tidak tersedia atau telah dihapus oleh pemiliknya.".into()
    } else if lower.contains("unable to download webpage")
        || lower.contains("timed out")
        || lower.contains("getaddrinfo")
        || lower.contains("connection reset")
        || lower.contains("network")
    {
        "Koneksi terputus. Periksa jaringan internet Anda lalu coba lagi.".into()
    } else if lower.contains("ffmpeg") {
        "FFmpeg diperlukan untuk menggabungkan audio/video atau konversi MP3. Unduh melalui Pengaturan.".into()
    } else if lower.contains("unsupported url") || lower.contains("is not a valid url") {
        "URL tidak valid. Pastikan tautan berasal dari YouTube.".into()
    } else {
        let last_err = stderr
            .lines()
            .rev()
            .find(|l| l.contains("ERROR:") || !l.trim().is_empty())
            .unwrap_or("Terjadi kesalahan saat memproses video YouTube.");
        last_err.replace("ERROR:", "").trim().to_string()
    }
}

pub async fn analyze_youtube(url: String) -> Result<YoutubeMetadata, String> {
    let clean = url.trim().to_string();
    if !is_valid_youtube_url(&clean) {
        return Err("URL tidak valid. Gunakan link youtube.com/watch, youtu.be, atau Shorts.".into());
    }

    let ytdlp = resolve_binary("yt-dlp")
        .ok_or_else(|| "yt-dlp belum terpasang. Buka menu Pengaturan untuk mengunduhnya.".to_string())?;

    let out = cmd_no_window(&ytdlp)
        .args([
            "--dump-single-json",
            "--no-playlist",
            "--no-warnings",
            "--skip-download",
            &clean,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Gagal menjalankan yt-dlp: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(humanize_ytdlp_error(&err));
    }

    let json: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Gagal membaca metadata video dari YouTube.".to_string())?;

    let id = json["id"].as_str().unwrap_or("video").to_string();
    let title = json["title"].as_str().unwrap_or("Tanpa Judul").to_string();
    let channel = json["uploader"]
        .as_str()
        .or_else(|| json["channel"].as_str())
        .unwrap_or("Unknown")
        .to_string();
    let duration = json["duration"].as_f64().unwrap_or(0.0);
    let thumbnail = json["thumbnail"].as_str().map(|s| s.to_string());

    let allowed = [360u32, 480, 720, 1080, 1440, 2160];
    let mut found = BTreeSet::new();
    if let Some(formats) = json["formats"].as_array() {
        for f in formats {
            if let Some(h) = f["height"].as_u64() {
                let h32 = h as u32;
                if allowed.contains(&h32) {
                    found.insert(h32);
                } else if h32 >= 2100 {
                    found.insert(2160);
                } else if h32 >= 1400 {
                    found.insert(1440);
                }
            }
        }
    }
    let resolutions: Vec<u32> = if found.is_empty() {
        vec![360, 480, 720, 1080]
    } else {
        found.into_iter().collect()
    };

    Ok(YoutubeMetadata {
        id,
        url: clean,
        title,
        channel,
        duration,
        thumbnail,
        resolutions,
    })
}

pub async fn download_youtube(
    app: AppHandle,
    jobs: ActiveJobs,
    req: YoutubeDownloadRequest,
) -> Result<YoutubeDownloadResult, String> {
    if !is_valid_youtube_url(&req.url) {
        return Err("URL YouTube tidak valid.".into());
    }

    let ytdlp = resolve_binary("yt-dlp")
        .ok_or_else(|| "yt-dlp belum terpasang. Buka menu Pengaturan untuk mengunduhnya.".to_string())?;
    let ffmpeg = resolve_binary("ffmpeg")
        .ok_or_else(|| "FFmpeg belum terpasang. Buka menu Pengaturan untuk mengunduhnya.".to_string())?;

    let out_dir = PathBuf::from(&req.output_dir);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Gagal membuat folder tujuan: {e}"))?;

    let output_template = out_dir.join("%(title).120B [%(id)s].%(ext)s");
    let ffmpeg_dir = ffmpeg
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut args: Vec<String> = vec![
        "--no-playlist".into(),
        "--newline".into(),
        "--no-warnings".into(),
        "--ffmpeg-location".into(),
        ffmpeg_dir,
        "--progress-template".into(),
        "download:MU_PROG|%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s".into(),
        "--print".into(),
        "after_move:MU_FILE|%(filepath)s".into(),
        "-o".into(),
        output_template.to_string_lossy().to_string(),
    ];

    if req.format == "mp3" {
        let br = req.bitrate.unwrap_or(192);
        args.extend([
            "-x".into(),
            "--audio-format".into(),
            "mp3".into(),
            "--audio-quality".into(),
            format!("{br}K"),
            "--embed-thumbnail".into(),
            "--add-metadata".into(),
        ]);
    } else {
        let h = req.resolution.unwrap_or(1080);
        let fmt = format!(
            "bestvideo[height<={h}][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"
        );
        args.extend([
            "-f".into(),
            fmt,
            "--merge-output-format".into(),
            "mp4".into(),
        ]);
    }

    args.push(req.url.trim().to_string());

    let mut child = cmd_no_window(&ytdlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Gagal memulai yt-dlp: {e}"))?;

    if let Some(pid) = child.id() {
        jobs.lock().await.insert(req.job_id.clone(), pid);
    }

    let stdout = child.stdout.take().ok_or("Gagal membaca output yt-dlp")?;
    let stderr = child.stderr.take().ok_or("Gagal membaca stderr yt-dlp")?;

    let app_clone = app.clone();
    let job_id_clone = req.job_id.clone();

    let stdout_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();
        let mut final_file: Option<String> = None;
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(rest) = line.strip_prefix("MU_PROG|") {
                let parts: Vec<&str> = rest.split('|').collect();
                if parts.len() >= 3 {
                    let pct = parts[0]
                        .trim()
                        .trim_end_matches('%')
                        .parse::<f64>()
                        .unwrap_or(0.0)
                        .clamp(0.0, 100.0);
                    let speed = parts[1].trim().to_string();
                    let eta = parts[2].trim().to_string();
                    let _ = app_clone.emit(
                        "yt-progress",
                        YoutubeProgress {
                            job_id: job_id_clone.clone(),
                            percent: pct,
                            speed,
                            eta,
                            status: "Mengunduh".into(),
                        },
                    );
                }
            } else if let Some(path) = line.strip_prefix("MU_FILE|") {
                final_file = Some(path.trim().to_string());
            } else if line.contains("[ExtractAudio]") || line.contains("[Merger]") {
                let _ = app_clone.emit(
                    "yt-progress",
                    YoutubeProgress {
                        job_id: job_id_clone.clone(),
                        percent: 98.0,
                        speed: "-".into(),
                        eta: "00:00".into(),
                        status: "Mengonversi & menggabungkan".into(),
                    },
                );
            }
        }
        final_file
    });

    let stderr_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        let mut acc = String::new();
        while let Ok(Some(line)) = reader.next_line().await {
            acc.push_str(&line);
            acc.push('\n');
        }
        acc
    });

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Proses yt-dlp gagal: {e}"))?;

    jobs.lock().await.remove(&req.job_id);

    let final_file = stdout_task.await.unwrap_or(None);
    let stderr_text = stderr_task.await.unwrap_or_default();

    if !status.success() {
        return Err(humanize_ytdlp_error(&stderr_text));
    }

    let output_path = final_file.unwrap_or_else(|| out_dir.to_string_lossy().to_string());

    let _ = app.emit(
        "yt-progress",
        YoutubeProgress {
            job_id: req.job_id.clone(),
            percent: 100.0,
            speed: "-".into(),
            eta: "00:00".into(),
            status: "Selesai".into(),
        },
    );

    if load_settings().notify_on_complete {
        notify_windows("Unduhan YouTube Selesai", "File berhasil disimpan ke folder tujuan.");
    }

    Ok(YoutubeDownloadResult {
        job_id: req.job_id,
        output_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_youtube_urls() {
        assert!(is_valid_youtube_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(is_valid_youtube_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_valid_youtube_url("https://youtube.com/shorts/abc123"));
        assert!(!is_valid_youtube_url("https://vimeo.com/12345"));
        assert!(!is_valid_youtube_url("not a url"));
    }

    #[test]
    fn humanizes_common_errors() {
        assert!(humanize_ytdlp_error("ERROR: Private video. Sign in").contains("pribadi"));
        assert!(humanize_ytdlp_error("ERROR: Unable to download webpage: timed out").contains("Koneksi terputus"));
    }
}
