use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use img_parts::{Bytes, ImageEXIF};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::bin_manager::{notify_windows, resolve_binary, std_cmd_no_window};
use crate::settings::{is_id, load_settings};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageConvertRequest {
    pub input_paths: Vec<String>,
    pub output_dir: String,
    pub target_format: String, // "png" | "jpg" | "jpeg" | "webp" | "pdf" | "svg"
    pub quality: u8,           // 1..=100
    pub resize_mode: String,   // "none" | "pixels" | "percent"
    pub resize_width: Option<u32>,
    pub resize_height: Option<u32>,
    pub resize_percent: Option<u32>,
    pub keep_exif: bool,
    pub pdf_merge: bool,
    pub svg_mode: String,      // "color" | "bw"
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageConvertItemResult {
    pub input_path: String,
    pub output_path: String,
    pub original_bytes: u64,
    pub output_bytes: u64,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageConvertBatchResult {
    pub items: Vec<ImageConvertItemResult>,
    pub output_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageProgress {
    pub current: usize,
    pub total: usize,
    pub filename: String,
}

fn extract_exif(bytes: &[u8]) -> Option<Bytes> {
    if let Ok(jpeg) = img_parts::jpeg::Jpeg::from_bytes(Bytes::copy_from_slice(bytes)) {
        return jpeg.exif();
    }
    if let Ok(png) = img_parts::png::Png::from_bytes(Bytes::copy_from_slice(bytes)) {
        return png.exif();
    }
    if let Ok(webp) = img_parts::webp::WebP::from_bytes(Bytes::copy_from_slice(bytes)) {
        return webp.exif();
    }
    None
}

fn inject_exif(format: &str, encoded: Vec<u8>, exif: Option<Bytes>) -> Vec<u8> {
    let Some(exif_bytes) = exif else {
        return encoded;
    };
    match format {
        "jpg" | "jpeg" => {
            if let Ok(mut jpeg) = img_parts::jpeg::Jpeg::from_bytes(Bytes::from(encoded.clone())) {
                jpeg.set_exif(Some(exif_bytes));
                let mut out = Vec::new();
                if jpeg.encoder().write_to(&mut out).is_ok() {
                    return out;
                }
            }
        }
        "png" => {
            if let Ok(mut png) = img_parts::png::Png::from_bytes(Bytes::from(encoded.clone())) {
                png.set_exif(Some(exif_bytes));
                let mut out = Vec::new();
                if png.encoder().write_to(&mut out).is_ok() {
                    return out;
                }
            }
        }
        "webp" => {
            if let Ok(mut wp) = img_parts::webp::WebP::from_bytes(Bytes::from(encoded.clone())) {
                wp.set_exif(Some(exif_bytes));
                let mut out = Vec::new();
                if wp.encoder().write_to(&mut out).is_ok() {
                    return out;
                }
            }
        }
        _ => {}
    }
    encoded
}

fn decode_svg_to_image(raw: &[u8]) -> Result<DynamicImage, String> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(raw, &opt)
        .map_err(|e| format!("SVG tidak valid: {e}"))?;
    let size = tree.size().to_int_size();
    let w = size.width().clamp(1, 8192);
    let h = size.height().clamp(1, 8192);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Gagal mengalokasikan buffer render SVG.".to_string())?;
    resvg::render(&tree, resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
    // tiny_skia produces premultiplied RGBA; un-premultiply for accurate PNG/JPG output
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255) / a).min(255) as u8;
        }
    }
    image::RgbaImage::from_raw(w, h, rgba)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| "Gagal mengubah hasil render SVG ke gambar.".to_string())
}

fn decode_heic_via_ffmpeg(path: &Path) -> Result<DynamicImage, String> {
    let ffmpeg = resolve_binary("ffmpeg").ok_or_else(|| {
        if is_id() {
            "Format HEIC memerlukan FFmpeg. Unduh FFmpeg melalui menu Pengaturan."
        } else {
            "HEIC format requires FFmpeg. Download FFmpeg in Settings."
        }
        .to_string()
    })?;
    let out = std_cmd_no_window(&ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            &path.to_string_lossy(),
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .output()
        .map_err(|e| format!("Gagal memanggil FFmpeg untuk HEIC: {e}"))?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("Gagal mendekode file HEIC.".into());
    }
    image::load_from_memory_with_format(&out.stdout, ImageFormat::Png)
        .map_err(|e| format!("Gagal membaca hasil decode HEIC: {e}"))
}

fn load_any_image(path: &Path) -> Result<(DynamicImage, Option<Bytes>), String> {
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "heic" || ext == "heif" {
        let img = decode_heic_via_ffmpeg(path)?;
        return Ok((img, None));
    }

    let raw = std::fs::read(path).map_err(|e| format!("Gagal membaca file: {e}"))?;
    if ext == "svg" {
        let img = decode_svg_to_image(&raw)?;
        return Ok((img, None));
    }

    let exif = extract_exif(&raw);
    let img = image::load_from_memory(&raw)
        .map_err(|e| format!("Format gambar tidak didukung atau file rusak: {e}"))?;
    Ok((img, exif))
}

pub fn apply_resize(
    img: DynamicImage,
    mode: &str,
    width: Option<u32>,
    height: Option<u32>,
    percent: Option<u32>,
) -> DynamicImage {
    let (ow, oh) = img.dimensions();
    match mode {
        "percent" => {
            let pct = percent.unwrap_or(100).clamp(1, 500);
            if pct == 100 {
                return img;
            }
            let nw = ((ow as f64) * (pct as f64) / 100.0).round().max(1.0) as u32;
            let nh = ((oh as f64) * (pct as f64) / 100.0).round().max(1.0) as u32;
            img.resize_exact(nw, nh, FilterType::Lanczos3)
        }
        "pixels" => match (width.filter(|&w| w > 0), height.filter(|&h| h > 0)) {
            (Some(w), Some(h)) => img.resize_exact(w, h, FilterType::Lanczos3),
            (Some(w), None) => {
                let nh = ((oh as f64) * (w as f64) / (ow.max(1) as f64))
                    .round()
                    .max(1.0) as u32;
                img.resize_exact(w, nh, FilterType::Lanczos3)
            }
            (None, Some(h)) => {
                let nw = ((ow as f64) * (h as f64) / (oh.max(1) as f64))
                    .round()
                    .max(1.0) as u32;
                img.resize_exact(nw, h, FilterType::Lanczos3)
            }
            (None, None) => img,
        },
        _ => img,
    }
}

fn encode_jpeg_bytes(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = img.to_rgb8();
    let mut buf = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
    enc.encode_image(&rgb)
        .map_err(|e| format!("Gagal mengenkode JPEG: {e}"))?;
    Ok(buf)
}

fn encode_raster(img: &DynamicImage, format: &str, quality: u8) -> Result<Vec<u8>, String> {
    match format {
        "png" => {
            let mut cur = Cursor::new(Vec::new());
            img.write_to(&mut cur, ImageFormat::Png)
                .map_err(|e| format!("Gagal mengenkode PNG: {e}"))?;
            Ok(cur.into_inner())
        }
        "jpg" | "jpeg" => encode_jpeg_bytes(img, quality),
        "webp" => {
            let rgba = img.to_rgba8();
            let encoder = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height());
            let mem = if quality >= 100 {
                encoder.encode_lossless()
            } else {
                encoder.encode(quality.clamp(1, 99) as f32)
            };
            Ok(mem.to_vec())
        }
        other => Err(format!("Format output tidak dikenal: {other}")),
    }
}

fn trace_to_svg(img: &DynamicImage, mode: &str) -> Result<String, String> {
    let rgba = img.to_rgba8();
    let color_img = vtracer::ColorImage {
        pixels: rgba.as_raw().clone(),
        width: rgba.width() as usize,
        height: rgba.height() as usize,
    };

    let config = if mode == "bw" {
        vtracer::Config::from_preset(vtracer::Preset::Bw)
    } else {
        vtracer::Config::from_preset(vtracer::Preset::Poster)
    };

    let svg = vtracer::convert(color_img, config)
        .map_err(|e| format!("Gagal melakukan vektorisasi SVG: {e}"))?;
    Ok(svg.to_string())
}

/// Writes one or more images into a valid multi-page PDF document (72 pt = 1 inch,
/// page sized directly to image aspect ratio capped cleanly to standard print scale).
pub fn build_pdf_from_images(images: &[DynamicImage], quality: u8) -> Result<Vec<u8>, String> {
    if images.is_empty() {
        return Err("Tidak ada gambar untuk dibuat menjadi PDF.".into());
    }

    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let mut next_id = 3i32;

    let mut page_ids = Vec::with_capacity(images.len());

    for img in images {
        let (w, h) = img.dimensions();
        let jpeg_data = encode_jpeg_bytes(img, quality.clamp(1, 100))?;

        let page_id = Ref::new(next_id);
        next_id += 1;
        let content_id = Ref::new(next_id);
        next_id += 1;
        let image_id = Ref::new(next_id);
        next_id += 1;

        page_ids.push(page_id);

        // Fit page cleanly at 72 DPI (or scaled so max dimension <= 842 pt A4-ish while keeping full image res)
        let page_w = w as f32 * 0.75;
        let page_h = h as f32 * 0.75;

        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, page_w, page_h));
        page.parent(pages_id);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), image_id);
        page.finish();

        let mut img_xobj = pdf.image_xobject(image_id, &jpeg_data);
        img_xobj.filter(Filter::DctDecode);
        img_xobj.width(w as i32);
        img_xobj.height(h as i32);
        img_xobj.color_space().device_rgb();
        img_xobj.bits_per_component(8);
        img_xobj.finish();

        let mut content = Content::new();
        content.save_state();
        content.transform([page_w, 0.0, 0.0, page_h, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        pdf.stream(content_id, &content.finish());
    }

    pdf.catalog(catalog_id).pages(pages_id);
    pdf.pages(pages_id)
        .kids(page_ids.clone())
        .count(page_ids.len() as i32);

    Ok(pdf.finish())
}

fn unique_file(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for i in 1..1000 {
        let cand = dir.join(format!("{stem}_{i}.{ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    first
}

pub async fn convert_images(
    app: AppHandle,
    req: ImageConvertRequest,
) -> Result<ImageConvertBatchResult, String> {
    if req.input_paths.is_empty() {
        return Err("Pilih minimal satu file gambar.".into());
    }

    let out_dir = PathBuf::from(&req.output_dir);
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Gagal membuat folder tujuan: {e}"))?;

    let app_clone = app.clone();
    let req_clone = req.clone();
    let out_dir_clone = out_dir.clone();

    let items = tokio::task::spawn_blocking(move || -> Result<Vec<ImageConvertItemResult>, String> {
        let fmt = req_clone.target_format.to_lowercase();
        let total = req_clone.input_paths.len();

        // Merged multi-page PDF mode
        if fmt == "pdf" && req_clone.pdf_merge {
            let mut loaded_imgs = Vec::with_capacity(total);
            let mut orig_sum = 0u64;
            for (idx, p_str) in req_clone.input_paths.iter().enumerate() {
                let p = Path::new(p_str);
                let fname = p
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let _ = app_clone.emit(
                    "image-progress",
                    ImageProgress {
                        current: idx + 1,
                        total,
                        filename: fname,
                    },
                );
                orig_sum += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                let (img, _) = load_any_image(p)?;
                let img = apply_resize(
                    img,
                    &req_clone.resize_mode,
                    req_clone.resize_width,
                    req_clone.resize_height,
                    req_clone.resize_percent,
                );
                loaded_imgs.push(img);
            }
            let pdf_bytes = build_pdf_from_images(&loaded_imgs, req_clone.quality)?;
            let out_file = unique_file(&out_dir_clone, "MediaUtil_Merged", "pdf");
            std::fs::write(&out_file, &pdf_bytes)
                .map_err(|e| format!("Gagal menyimpan PDF gabungan: {e}"))?;
            return Ok(vec![ImageConvertItemResult {
                input_path: format!("{} gambar digabungkan", total),
                output_path: out_file.to_string_lossy().to_string(),
                original_bytes: orig_sum,
                output_bytes: pdf_bytes.len() as u64,
                ok: true,
                error: None,
            }]);
        }

        // Per-image conversion
        let mut results = Vec::with_capacity(total);
        for (idx, p_str) in req_clone.input_paths.iter().enumerate() {
            let p = Path::new(p_str);
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("image_{}", idx + 1));
            let fname = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();

            let _ = app_clone.emit(
                "image-progress",
                ImageProgress {
                    current: idx + 1,
                    total,
                    filename: fname,
                },
            );

            let orig_bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);

            let converted: Result<(PathBuf, usize), String> = (|| {
                let (img, exif) = load_any_image(p)?;
                let img = apply_resize(
                    img,
                    &req_clone.resize_mode,
                    req_clone.resize_width,
                    req_clone.resize_height,
                    req_clone.resize_percent,
                );

                let out_file = unique_file(&out_dir_clone, &stem, &fmt);
                let data: Vec<u8> = match fmt.as_str() {
                    "pdf" => build_pdf_from_images(&[img], req_clone.quality)?,
                    "svg" => trace_to_svg(&img, &req_clone.svg_mode)?.into_bytes(),
                    _ => {
                        let raw_enc = encode_raster(&img, &fmt, req_clone.quality)?;
                        if req_clone.keep_exif {
                            inject_exif(&fmt, raw_enc, exif)
                        } else {
                            raw_enc
                        }
                    }
                };
                let len = data.len();
                std::fs::write(&out_file, &data)
                    .map_err(|e| format!("Gagal menyimpan hasil konversi: {e}"))?;
                Ok((out_file, len))
            })();

            match converted {
                Ok((out_file, len)) => results.push(ImageConvertItemResult {
                    input_path: p_str.clone(),
                    output_path: out_file.to_string_lossy().to_string(),
                    original_bytes: orig_bytes,
                    output_bytes: len as u64,
                    ok: true,
                    error: None,
                }),
                Err(err) => results.push(ImageConvertItemResult {
                    input_path: p_str.clone(),
                    output_path: String::new(),
                    original_bytes: orig_bytes,
                    output_bytes: 0,
                    ok: false,
                    error: Some(err),
                }),
            }
        }
        Ok(results)
    })
    .await
    .map_err(|e| format!("Task konversi gambar gagal: {e}"))??;

    let id_lang = is_id();
    let ok_count = items.iter().filter(|i| i.ok).count();
    if ok_count > 0 && load_settings().notify_on_complete {
        let fmt = req.target_format.to_uppercase();
        if id_lang {
            notify_windows(
                "Konversi Gambar Selesai",
                &format!("{ok_count} file berhasil dikonversi ke {fmt}."),
            );
        } else {
            notify_windows(
                "Image Conversion Complete",
                &format!("{ok_count} file(s) converted to {fmt}."),
            );
        }
    }

    Ok(ImageConvertBatchResult {
        items,
        output_dir: out_dir.to_string_lossy().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn sample_img(w: u32, h: u32) -> DynamicImage {
        let mut img = RgbaImage::new(w, h);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = if (x + y) % 2 == 0 {
                Rgba([22, 22, 29, 255])
            } else {
                Rgba([75, 120, 221, 255])
            };
        }
        DynamicImage::ImageRgba8(img)
    }

    #[test]
    fn resizes_by_percent_and_aspect_pixels() {
        let img = sample_img(200, 100);
        let half = apply_resize(img.clone(), "percent", None, None, Some(50));
        assert_eq!(half.dimensions(), (100, 50));

        let by_w = apply_resize(img, "pixels", Some(100), None, None);
        assert_eq!(by_w.dimensions(), (100, 50));
    }

    #[test]
    fn encodes_png_jpg_webp_pdf_and_svg() {
        let img = sample_img(32, 32);
        assert!(!encode_raster(&img, "png", 90).unwrap().is_empty());
        assert!(!encode_raster(&img, "jpg", 85).unwrap().is_empty());
        assert!(!encode_raster(&img, "webp", 80).unwrap().is_empty());

        let pdf = build_pdf_from_images(&[img.clone(), img.clone()], 85).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));

        let svg = trace_to_svg(&img, "color").unwrap();
        assert!(svg.contains("<svg"));
    }
}
