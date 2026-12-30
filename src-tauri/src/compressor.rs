use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::bin_manager::{cmd_no_window, detect_gpu_encoders, notify_windows, resolve_binary};
use crate::settings::{is_id, load_settings};
use crate::youtube::ActiveJobs;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub codec: String,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressRequest {
    pub job_id: String,
    pub input_path: String,
    pub output_dir: String,
    pub target_mb: f64,
    pub codec: String,        // "h264" | "h265"
    pub auto_downscale: bool,
    pub use_gpu: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressProgress {
    pub job_id: String,
    pub percent: f64,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressResult {
    pub output_path: String,
    pub original_bytes: u64,
    pub compressed_bytes: u64,
    pub target_bytes: u64,
    pub saved_percent: f64,
    pub encoder_used: String,
    pub target_height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompressionPlan {
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub downscale_height: Option<u32>,
}

/// Calculates video + audio bitrates with 3% MP4 muxing overhead margin so the
/// resulting 2-pass file stays strictly at or just below the requested target MB.
pub fn calculate_compression_plan(
    duration_sec: f64,
    target_mb: f64,
    orig_height: u32,
    has_audio: bool,
    auto_downscale: bool,
    codec: &str,
) -> Result<CompressionPlan, String> {
    if duration_sec <= 0.1 {
        return Err(if is_id() {
            "Durasi video tidak valid atau terlalu pendek."
        } else {
            "Video duration is invalid or too short."
        }
        .into());
    }
    if target_mb <= 0.2 {
        return Err(if is_id() {
            "Target ukuran minimal 0.2 MB."
        } else {
            "Minimum target size is 0.2 MB."
        }
        .into());
    }

    // 3% safety headroom for MP4 container atoms + muxing variance (keeps output <= target, within 5%)
    let usable_bits = target_mb * 1024.0 * 1024.0 * 8.0 * 0.965;
    let total_kbps = usable_bits / duration_sec / 1000.0;

    let audio_kbps: u32 = if !has_audio {
        0
    } else if total_kbps >= 950.0 {
        128
    } else if total_kbps >= 480.0 {
        96
    } else if total_kbps >= 240.0 {
        64
    } else {
        48
    };

    let video_kbps_f = total_kbps - (audio_kbps as f64);
    if video_kbps_f < 55.0 {
        let min_mb = ((55.0 + audio_kbps as f64) * 1000.0 * duration_sec)
            / (1024.0 * 1024.0 * 8.0 * 0.965);
        return Err(if is_id() {
            format!(
                "Target ukuran terlalu kecil untuk durasi video ini (minimal sekitar {:.1} MB).",
                min_mb.max(0.5)
            )
        } else {
            format!(
                "Target size is too small for this video duration (minimum approx. {:.1} MB).",
                min_mb.max(0.5)
            )
        });
    }

    let video_kbps = video_kbps_f.floor() as u32;

    let downscale_height = if auto_downscale {
        let is_hevc = codec == "h265";
        let thresh_480 = if is_hevc { 280 } else { 420 };
        let thresh_720 = if is_hevc { 750 } else { 1150 };
        if video_kbps < thresh_480 && orig_height > 480 {
            Some(480)
        } else if video_kbps < thresh_720 && orig_height > 720 {
            Some(720)
        } else {
            None
        }
    } else {
        None
    };

    Ok(CompressionPlan {
        video_kbps,
        audio_kbps,
        downscale_height,
    })
}

pub async fn probe_video(path: String) -> Result<VideoInfo, String> {
    let id_lang = is_id();
    let p = Path::new(&path);
    if !p.is_file() {
        return Err(if id_lang { "File video tidak ditemukan." } else { "Video file not found." }.into());
    }

    let ffprobe = resolve_binary("ffprobe").ok_or_else(|| {
        if id_lang {
            "FFprobe belum terpasang. Buka menu Pengaturan untuk mengunduh FFmpeg."
        } else {
            "FFprobe is not installed. Open Settings to download FFmpeg."
        }
        .to_string()
    })?;

    let meta = std::fs::metadata(p).map_err(|e| format!("Gagal membaca ukuran file: {e}"))?;
    let size_bytes = meta.len();

    let out = cmd_no_window(&ffprobe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            &path,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Gagal menjalankan ffprobe: {e}"))?;

    if !out.status.success() {
        return Err("Format video tidak dikenali atau file rusak.".into());
    }

    let json: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| "Gagal membaca informasi stream video.".to_string())?;

    let duration_sec = json["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let mut width = 0u32;
    let mut height = 0u32;
    let mut codec = String::from("unknown");
    let mut has_audio = false;

    if let Some(streams) = json["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str() {
                Some("video") if width == 0 => {
                    width = s["width"].as_u64().unwrap_or(0) as u32;
                    height = s["height"].as_u64().unwrap_or(0) as u32;
                    codec = s["codec_name"].as_str().unwrap_or("unknown").to_string();
                }
                Some("audio") => {
                    has_audio = true;
                }
                _ => {}
            }
        }
    }

    if width == 0 || height == 0 {
        return Err("File tidak memiliki stream video yang valid.".into());
    }

    let filename = p
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".into());

    Ok(VideoInfo {
        path,
        filename,
        size_bytes,
        duration_sec,
        width,
        height,
        codec,
        has_audio,
    })
}

fn pick_encoder(codec: &str, use_gpu: bool, available_gpu: &[String]) -> (String, bool) {
    if use_gpu {
        let preferred: &[&str] = if codec == "h265" {
            &["hevc_nvenc", "hevc_qsv", "hevc_amf"]
        } else {
            &["h264_nvenc", "h264_qsv", "h264_amf"]
        };
        for enc in preferred {
            if available_gpu.iter().any(|g| g == enc) {
                return ((*enc).to_string(), true);
            }
        }
    }
    if codec == "h265" {
        ("libx265".to_string(), false)
    } else {
        ("libx264".to_string(), false)
    }
}

async fn run_ffmpeg_pass(
    ffmpeg: &Path,
    args: &[String],
    duration_sec: f64,
    app: &AppHandle,
    jobs: &ActiveJobs,
    job_id: &str,
    stage: &str,
    pct_start: f64,
    pct_end: f64,
) -> Result<(), String> {
    let mut full_args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
    ];
    full_args.extend_from_slice(args);

    let mut child = cmd_no_window(ffmpeg)
        .args(&full_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Gagal memulai FFmpeg: {e}"))?;

    if let Some(pid) = child.id() {
        jobs.lock().await.insert(job_id.to_string(), pid);
    }

    let stdout = child.stdout.take().ok_or("Gagal membaca progress FFmpeg")?;
    let stderr = child.stderr.take().ok_or("Gagal membaca stderr FFmpeg")?;

    let app_c = app.clone();
    let jid = job_id.to_string();
    let stg = stage.to_string();
    let progress_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    let frac = (us / 1_000_000.0 / duration_sec.max(0.1)).clamp(0.0, 1.0);
                    let pct = pct_start + frac * (pct_end - pct_start);
                    let _ = app_c.emit(
                        "compress-progress",
                        CompressProgress {
                            job_id: jid.clone(),
                            percent: pct,
                            stage: stg.clone(),
                        },
                    );
                }
            }
        }
    });

    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut acc = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            acc.push_str(&line);
            acc.push('\n');
        }
        acc
    });

    let status = child
        .wait()
        .await
        .map_err(|e| format!("FFmpeg terhenti secara tidak terduga: {e}"))?;
    jobs.lock().await.remove(job_id);
    let _ = progress_task.await;
    let err_out = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let msg = err_out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Kompresi video gagal.");
        return Err(format!("FFmpeg error: {msg}"));
    }
    Ok(())
}

fn unique_output_path(dir: &Path, stem: &str, suffix: &str, ext: &str) -> PathBuf {
    let base = dir.join(format!("{stem}{suffix}.{ext}"));
    if !base.exists() {
        return base;
    }
    for i in 1..1000 {
        let candidate = dir.join(format!("{stem}{suffix}_{i}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base
}

fn cleanup_pass_logs(prefix: &Path) {
    let base = prefix.to_string_lossy().to_string();
    for suffix in [
        "-0.log",
        "-0.log.mbtree",
        "-0.log.temp",
        "-0.log.cutree",
        ".log",
        ".log.mbtree",
    ] {
        let _ = std::fs::remove_file(format!("{base}{suffix}"));
    }
}

pub async fn compress_video(
    app: AppHandle,
    jobs: ActiveJobs,
    req: CompressRequest,
) -> Result<CompressResult, String> {
    let id_lang = is_id();
    let ffmpeg = resolve_binary("ffmpeg").ok_or_else(|| {
        if id_lang {
            "FFmpeg belum terpasang. Buka menu Pengaturan untuk mengunduhnya."
        } else {
            "FFmpeg is not installed. Open Settings to download it."
        }
        .to_string()
    })?;

    let info = probe_video(req.input_path.clone()).await?;
    let plan = calculate_compression_plan(
        info.duration_sec,
        req.target_mb,
        info.height,
        info.has_audio,
        req.auto_downscale,
        &req.codec,
    )?;

    let out_dir = PathBuf::from(&req.output_dir);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Gagal membuat folder tujuan: {e}"))?;

    let input_p = Path::new(&req.input_path);
    let stem = input_p
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".into());
    let output_path = unique_output_path(
        &out_dir,
        &stem,
        &format!("_{}MB", req.target_mb.round() as u32),
        "mp4",
    );

    let gpu_list = if req.use_gpu {
        detect_gpu_encoders(&ffmpeg).await
    } else {
        Vec::new()
    };
    let (encoder, is_gpu) = pick_encoder(&req.codec, req.use_gpu, &gpu_list);

    let vf_args: Vec<String> = match plan.downscale_height {
        Some(h) => vec!["-vf".into(), format!("scale=-2:{h}")],
        None => vec![],
    };

    let video_br = format!("{}k", plan.video_kbps);
    let maxrate = format!("{}k", (plan.video_kbps as f64 * 1.15).round() as u32);
    let bufsize = format!("{}k", plan.video_kbps * 2);

    if is_gpu {
        let mut args = vec![
            "-i".into(),
            req.input_path.clone(),
            "-c:v".into(),
            encoder.clone(),
            "-b:v".into(),
            video_br,
            "-maxrate".into(),
            maxrate,
            "-bufsize".into(),
            bufsize,
            "-pix_fmt".into(),
            "yuv420p".into(),
        ];
        if encoder.ends_with("nvenc") {
            args.extend(["-rc".into(), "vbr".into(), "-multipass".into(), "fullres".into()]);
        }
        args.extend(vf_args);
        if info.has_audio {
            args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", plan.audio_kbps)]);
        } else {
            args.push("-an".into());
        }
        args.extend(["-movflags".into(), "+faststart".into(), output_path.to_string_lossy().to_string()]);

        run_ffmpeg_pass(
            &ffmpeg,
            &args,
            info.duration_sec,
            &app,
            &jobs,
            &req.job_id,
            &format!("Kompresi GPU ({encoder})"),
            0.0,
            100.0,
        )
        .await?;
    } else {
        let passlog = std::env::temp_dir().join(format!("mediautil_pass_{}", req.job_id));
        let passlog_str = passlog.to_string_lossy().to_string();
        let null_sink = if cfg!(windows) { "NUL" } else { "/dev/null" };

        // Pass 1
        let mut p1 = vec![
            "-i".into(),
            req.input_path.clone(),
            "-c:v".into(),
            encoder.clone(),
            "-b:v".into(),
            video_br.clone(),
            "-preset".into(),
            "medium".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ];
        p1.extend(vf_args.clone());
        if encoder == "libx265" {
            p1.extend([
                "-x265-params".into(),
                format!("pass=1:stats={passlog_str}.log:log-level=error"),
            ]);
        } else {
            p1.extend(["-pass".into(), "1".into(), "-passlogfile".into(), passlog_str.clone()]);
        }
        p1.extend(["-an".into(), "-f".into(), "mp4".into(), null_sink.into()]);

        let res1 = run_ffmpeg_pass(
            &ffmpeg,
            &p1,
            info.duration_sec,
            &app,
            &jobs,
            &req.job_id,
            if id_lang { "Pass 1/2 (Analisis bitrate)" } else { "Pass 1/2 (Analyzing bitrate)" },
            0.0,
            42.0,
        )
        .await;
        if let Err(e) = res1 {
            cleanup_pass_logs(&passlog);
            return Err(e);
        }

        // Pass 2
        let mut p2 = vec![
            "-i".into(),
            req.input_path.clone(),
            "-c:v".into(),
            encoder.clone(),
            "-b:v".into(),
            video_br,
            "-maxrate".into(),
            maxrate,
            "-bufsize".into(),
            bufsize,
            "-preset".into(),
            "medium".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ];
        p2.extend(vf_args);
        if encoder == "libx265" {
            p2.extend([
                "-x265-params".into(),
                format!("pass=2:stats={passlog_str}.log:log-level=error"),
                "-tag:v".into(),
                "hvc1".into(),
            ]);
        } else {
            p2.extend(["-pass".into(), "2".into(), "-passlogfile".into(), passlog_str]);
        }
        if info.has_audio {
            p2.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", plan.audio_kbps)]);
        } else {
            p2.push("-an".into());
        }
        p2.extend([
            "-movflags".into(),
            "+faststart".into(),
            output_path.to_string_lossy().to_string(),
        ]);

        let res2 = run_ffmpeg_pass(
            &ffmpeg,
            &p2,
            info.duration_sec,
            &app,
            &jobs,
            &req.job_id,
            if id_lang { "Pass 2/2 (Encoding video)" } else { "Pass 2/2 (Encoding video)" },
            42.0,
            100.0,
        )
        .await;
        cleanup_pass_logs(&passlog);
        res2?;
    }

    let compressed_bytes = std::fs::metadata(&output_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let target_bytes = (req.target_mb * 1024.0 * 1024.0).round() as u64;
    let saved_percent = if info.size_bytes > 0 {
        ((info.size_bytes as f64 - compressed_bytes as f64) / info.size_bytes as f64) * 100.0
    } else {
        0.0
    };

    let _ = app.emit(
        "compress-progress",
        CompressProgress {
            job_id: req.job_id,
            percent: 100.0,
            stage: if id_lang { "Selesai" } else { "Done" }.into(),
        },
    );

    if load_settings().notify_on_complete {
        let mb = compressed_bytes as f64 / (1024.0 * 1024.0);
        if id_lang {
            notify_windows(
                "Kompresi Video Selesai",
                &format!("Ukuran akhir: {mb:.2} MB (hemat {:.1}%).", saved_percent.max(0.0)),
            );
        } else {
            notify_windows(
                "Video Compression Complete",
                &format!("Final size: {mb:.2} MB (saved {:.1}%).", saved_percent.max(0.0)),
            );
        }
    }

    Ok(CompressResult {
        output_path: output_path.to_string_lossy().to_string(),
        original_bytes: info.size_bytes,
        compressed_bytes,
        target_bytes,
        saved_percent,
        encoder_used: encoder,
        target_height: plan.downscale_height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_accurate_bitrate_and_downscale() {
        // 60s video to 10 MB (Discord Free)
        let plan = calculate_compression_plan(60.0, 10.0, 1080, true, true, "h264").unwrap();
        assert_eq!(plan.audio_kbps, 128);
        // Total ~ 1349 kbps -> video ~ 1221 kbps -> stays 1080p
        assert!(plan.video_kbps > 1180 && plan.video_kbps < 1260);
        assert_eq!(plan.downscale_height, None);

        // 180s video to 8 MB -> low bitrate -> auto-downscales to 480p
        let low = calculate_compression_plan(180.0, 8.0, 1080, true, true, "h264").unwrap();
        assert_eq!(low.downscale_height, Some(480));
        assert!(low.audio_kbps <= 96);
    }

    #[test]
    fn rejects_impossibly_small_target() {
        let err = calculate_compression_plan(3600.0, 1.0, 1080, true, true, "h264").unwrap_err();
        assert!(err.contains("too small") || err.contains("terlalu kecil"));
    }
}
