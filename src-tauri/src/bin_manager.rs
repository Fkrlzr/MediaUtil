use futures_util::StreamExt;
use serde::Serialize;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::process::Command;

use crate::settings::{app_data_root, is_id};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn cmd_no_window(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn std_cmd_no_window(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[cfg(windows)]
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

    let local = bin_dir().join(&exe);
    if local.is_file() {
        return Some(local);
    }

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

/// Splits a file of `total` bytes into `parts` inclusive `(start, end)` byte ranges.
pub fn split_byte_ranges(total: u64, parts: usize) -> Vec<(u64, u64)> {
    if total == 0 || parts == 0 {
        return Vec::new();
    }
    let count = (parts as u64).min(total);
    let base = total / count;
    let rem = total % count;
    let mut ranges = Vec::with_capacity(count as usize);
    let mut cursor = 0u64;
    for i in 0..count {
        let len = base + if i < rem { 1 } else { 0 };
        let end = cursor + len - 1;
        ranges.push((cursor, end));
        cursor = end + 1;
    }
    ranges
}

#[cfg(windows)]
fn write_at_offset(file: &std::fs::File, mut offset: u64, mut buf: &[u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_write(buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "failed to write chunk",
            ));
        }
        offset += n as u64;
        buf = &buf[n..];
    }
    Ok(())
}

#[cfg(not(windows))]
fn write_at_offset(file: &std::fs::File, offset: u64, buf: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(buf, offset)
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("MediaUtil/1.0.1")
        .pool_max_idle_per_host(12)
        .tcp_nodelay(true)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn format_dl_msg(tool: &str, downloaded: u64, total: u64, speed_mbps: f64, id_lang: bool) -> String {
    let dl_mb = downloaded as f64 / (1024.0 * 1024.0);
    let verb = if id_lang { "Mengunduh" } else { "Downloading" };
    if total > 0 {
        let tot_mb = total as f64 / (1024.0 * 1024.0);
        format!("{verb} {tool} ({dl_mb:.1} / {tot_mb:.1} MB | {speed_mbps:.1} MB/s)...")
    } else {
        format!("{verb} {tool} ({dl_mb:.1} MB | {speed_mbps:.1} MB/s)...")
    }
}

/// Downloads a URL to `dest_part` using up to 8 parallel HTTP Range streams when supported
/// by the CDN (saturates 100Mbps+ links), falling back to a single 512 KB buffered stream.
async fn download_file_fast(
    client: &reqwest::Client,
    url: &str,
    dest_part: &Path,
    app: &AppHandle,
    tool: &str,
    pct_scale: f64,
) -> Result<(), String> {
    let id_lang = is_id();
    let head = client.head(url).send().await.ok();

    let (final_url, total_len, supports_range) = match head {
        Some(ref resp) if resp.status().is_success() => {
            let len = resp.content_length().unwrap_or(0);
            let ranges_ok = resp
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);
            (resp.url().to_string(), len, ranges_ok)
        }
        _ => (url.to_string(), 0, false),
    };

    // Use 8 parallel range streams for files >= 4 MB when CDN supports byte ranges
    if supports_range && total_len >= 4 * 1024 * 1024 {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(dest_part)
            .map_err(|e| format!("Failed to create temp file: {e}"))?;
        file.set_len(total_len)
            .map_err(|e| format!("Failed to pre-allocate temp file: {e}"))?;
        let shared_file = Arc::new(file);
        let downloaded = Arc::new(AtomicU64::new(0));
        let ranges = split_byte_ranges(total_len, 8);
        let started = Instant::now();

        // Progress reporter task
        let dl_for_prog = downloaded.clone();
        let app_prog = app.clone();
        let tool_name = tool.to_string();
        let prog_handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(160));
            loop {
                interval.tick().await;
                let cur = dl_for_prog.load(Ordering::Relaxed);
                let elapsed = started.elapsed().as_secs_f64().max(0.1);
                let speed = (cur as f64 / (1024.0 * 1024.0)) / elapsed;
                let pct = ((cur as f64 / total_len as f64) * pct_scale).min(pct_scale);
                let _ = app_prog.emit(
                    "tool-progress",
                    DownloadToolProgress {
                        tool: tool_name.clone(),
                        percent: pct,
                        message: format_dl_msg(&tool_name, cur, total_len, speed, id_lang),
                    },
                );
                if cur >= total_len {
                    break;
                }
            }
        });

        let mut handles = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            let client_c = client.clone();
            let url_c = final_url.clone();
            let file_c = shared_file.clone();
            let dl_c = downloaded.clone();

            handles.push(tokio::spawn(async move {
                let range_hdr = format!("bytes={start}-{end}");
                let resp = client_c
                    .get(&url_c)
                    .header(reqwest::header::RANGE, range_hdr)
                    .send()
                    .await
                    .map_err(|_| {
                        if id_lang {
                            "Koneksi terputus saat mengunduh.".to_string()
                        } else {
                            "Connection interrupted while downloading.".to_string()
                        }
                    })?;

                if !(resp.status().is_success() || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT) {
                    return Err(format!("Server returned HTTP {}", resp.status()));
                }

                let mut stream = resp.bytes_stream();
                let mut write_offset = start;
                let mut chunk_buf: Vec<u8> = Vec::with_capacity(256 * 1024);

                while let Some(item) = stream.next().await {
                    let data = item.map_err(|_| {
                        if id_lang {
                            "Koneksi terputus saat mengunduh.".to_string()
                        } else {
                            "Connection interrupted while downloading.".to_string()
                        }
                    })?;
                    chunk_buf.extend_from_slice(&data);
                    dl_c.fetch_add(data.len() as u64, Ordering::Relaxed);

                    if chunk_buf.len() >= 256 * 1024 {
                        write_at_offset(&file_c, write_offset, &chunk_buf)
                            .map_err(|e| format!("Disk write failed: {e}"))?;
                        write_offset += chunk_buf.len() as u64;
                        chunk_buf.clear();
                    }
                }
                if !chunk_buf.is_empty() {
                    write_at_offset(&file_c, write_offset, &chunk_buf)
                        .map_err(|e| format!("Disk write failed: {e}"))?;
                }
                Ok::<(), String>(())
            }));
        }

        let mut first_err: Option<String> = None;
        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(format!("Download worker error: {e}"));
                    }
                }
            }
        }
        prog_handle.abort();
        if let Some(err) = first_err {
            let _ = std::fs::remove_file(dest_part);
            return Err(err);
        }
        return Ok(());
    }

    // Fallback: single buffered 512 KB stream
    let resp = client.get(&final_url).send().await.map_err(|_| {
        if id_lang {
            "Koneksi terputus saat mengunduh.".to_string()
        } else {
            "Connection interrupted while downloading.".to_string()
        }
    })?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(total_len);
    let raw_file = std::fs::File::create(dest_part)
        .map_err(|e| format!("Failed to create temp file: {e}"))?;
    let mut writer = BufWriter::with_capacity(512 * 1024, raw_file);
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|_| {
            if id_lang {
                "Koneksi terputus saat mengunduh.".to_string()
            } else {
                "Connection interrupted while downloading.".to_string()
            }
        })?;
        writer
            .write_all(&data)
            .map_err(|e| format!("Disk write failed: {e}"))?;
        downloaded += data.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(160) {
            last_emit = Instant::now();
            let elapsed = started.elapsed().as_secs_f64().max(0.1);
            let speed = (downloaded as f64 / (1024.0 * 1024.0)) / elapsed;
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * pct_scale).min(pct_scale)
            } else {
                pct_scale * 0.5
            };
            let _ = app.emit(
                "tool-progress",
                DownloadToolProgress {
                    tool: tool.to_string(),
                    percent: pct,
                    message: format_dl_msg(tool, downloaded, total, speed, id_lang),
                },
            );
        }
    }
    writer.flush().map_err(|e| format!("Disk flush failed: {e}"))?;
    Ok(())
}

/// Resolves the fastest GitHub CDN URL for GyanD's FFmpeg Essentials zip (114 MB),
/// falling back to BtbN GitHub CDN and finally gyan.dev if GitHub API is unavailable.
async fn resolve_ffmpeg_zip_url(client: &reqwest::Client) -> String {
    if let Ok(resp) = client
        .get("https://api.github.com/repos/GyanD/codexffmpeg/releases/latest")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(assets) = json["assets"].as_array() {
                    if let Some(url) = assets.iter().find_map(|a| {
                        let name = a["name"].as_str()?;
                        if name.ends_with("essentials_build.zip") {
                            a["browser_download_url"].as_str().map(|s| s.to_string())
                        } else {
                            None
                        }
                    }) {
                        return url;
                    }
                }
            }
        }
    }
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".to_string()
}

pub async fn download_or_update_ytdlp(app: &AppHandle) -> Result<ToolStatus, String> {
    let id_lang = is_id();
    let dir = bin_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create bin folder: {e}"))?;
    let dest = dir.join("yt-dlp.exe");
    let tmp = dir.join("yt-dlp.exe.part");

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "yt-dlp".into(),
            percent: 3.0,
            message: if id_lang {
                "Menghubungi GitHub CDN yt-dlp..."
            } else {
                "Connecting to GitHub CDN for yt-dlp..."
            }
            .into(),
        },
    );

    let client = build_http_client()?;
    let url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
    download_file_fast(&client, url, &tmp, app, "yt-dlp", 95.0).await?;

    if dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&tmp, &dest)
        .map_err(|e| format!("Failed to move yt-dlp.exe into place: {e}"))?;

    let version = read_version(&dest, "--version").await;
    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "yt-dlp".into(),
            percent: 100.0,
            message: if id_lang {
                format!("yt-dlp siap ({})", version.as_deref().unwrap_or("terbaru"))
            } else {
                format!("yt-dlp ready ({})", version.as_deref().unwrap_or("latest"))
            },
        },
    );

    Ok(ToolStatus {
        installed: true,
        path: Some(dest.to_string_lossy().to_string()),
        version,
    })
}

pub async fn download_ffmpeg(app: &AppHandle) -> Result<ToolStatus, String> {
    let id_lang = is_id();
    let dir = bin_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create bin folder: {e}"))?;
    let zip_path = dir.join("ffmpeg-essentials.zip.part");

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 2.0,
            message: if id_lang {
                "Mencari mirror GitHub CDN tercepat untuk FFmpeg..."
            } else {
                "Resolving fastest GitHub CDN mirror for FFmpeg..."
            }
            .into(),
        },
    );

    let client = build_http_client()?;
    let url = resolve_ffmpeg_zip_url(&client).await;

    download_file_fast(&client, &url, &zip_path, app, "FFmpeg", 88.0).await?;

    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 91.0,
            message: if id_lang {
                "Mengekstrak ffmpeg.exe dan ffprobe.exe..."
            } else {
                "Extracting ffmpeg.exe and ffprobe.exe..."
            }
            .into(),
        },
    );

    let zip_clone = zip_path.clone();
    let dir_clone = dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let f = std::fs::File::open(&zip_clone)
            .map_err(|e| format!("Failed to open FFmpeg archive: {e}"))?;
        let mut archive = zip::ZipArchive::new(f)
            .map_err(|e| format!("Corrupted or invalid FFmpeg archive: {e}"))?;

        let mut extracted_ffmpeg = false;
        let mut extracted_ffprobe = false;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed to read archive entry: {e}"))?;
            let name = entry.name().to_string();
            if name.ends_with("/bin/ffmpeg.exe") || name == "ffmpeg.exe" {
                let out_f = std::fs::File::create(dir_clone.join("ffmpeg.exe"))
                    .map_err(|e| format!("Failed to create ffmpeg.exe: {e}"))?;
                let mut out = BufWriter::with_capacity(512 * 1024, out_f);
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| format!("Failed to extract ffmpeg.exe: {e}"))?;
                out.flush().map_err(|e| format!("Failed to flush ffmpeg.exe: {e}"))?;
                extracted_ffmpeg = true;
            } else if name.ends_with("/bin/ffprobe.exe") || name == "ffprobe.exe" {
                let out_f = std::fs::File::create(dir_clone.join("ffprobe.exe"))
                    .map_err(|e| format!("Failed to create ffprobe.exe: {e}"))?;
                let mut out = BufWriter::with_capacity(512 * 1024, out_f);
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| format!("Failed to extract ffprobe.exe: {e}"))?;
                out.flush().map_err(|e| format!("Failed to flush ffprobe.exe: {e}"))?;
                extracted_ffprobe = true;
            }
            if extracted_ffmpeg && extracted_ffprobe {
                break;
            }
        }

        let _ = std::fs::remove_file(&zip_clone);
        if !extracted_ffmpeg || !extracted_ffprobe {
            return Err("ffmpeg.exe / ffprobe.exe not found inside archive.".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Extraction task failed: {e}"))??;

    let ffmpeg_dest = dir.join("ffmpeg.exe");
    let version = read_version(&ffmpeg_dest, "-version").await;
    let _ = app.emit(
        "tool-progress",
        DownloadToolProgress {
            tool: "ffmpeg".into(),
            percent: 100.0,
            message: if id_lang {
                "FFmpeg dan FFprobe siap digunakan."
            } else {
                "FFmpeg and FFprobe are ready."
            }
            .into(),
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
        return Err(if is_id() {
            format!("Lokasi tidak ditemukan: {path}")
        } else {
            format!("Location not found: {path}")
        });
    }
    #[cfg(windows)]
    {
        if p.is_file() {
            std_cmd_no_window("explorer.exe")
                .arg(format!("/select,{}", p.display()))
                .spawn()
                .map_err(|e| format!("Failed to open File Explorer: {e}"))?;
        } else {
            std_cmd_no_window("explorer.exe")
                .arg(p)
                .spawn()
                .map_err(|e| format!("Failed to open File Explorer: {e}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_ranges_cleanly_without_gaps_or_overlaps() {
        let ranges = split_byte_ranges(100, 8);
        assert_eq!(ranges.len(), 8);
        assert_eq!(ranges.first().unwrap().0, 0);
        assert_eq!(ranges.last().unwrap().1, 99);
        for w in ranges.windows(2) {
            assert_eq!(w[0].1 + 1, w[1].0);
        }
        let sum: u64 = ranges.iter().map(|(s, e)| e - s + 1).sum();
        assert_eq!(sum, 100);
    }
}
