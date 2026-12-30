import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CompressProgress,
  CompressResult,
  DependencyStatus,
  DownloadToolProgress,
  FileBasicInfo,
  ImageConvertBatchResult,
  ImageProgress,
  ToolStatus,
  VideoInfo,
  YoutubeDownloadResult,
  YoutubeMetadata,
  YoutubeProgress,
} from "./types";

export const api = {
  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>("update_settings", { settings }),
  checkDependencies: () => invoke<DependencyStatus>("check_dependencies"),
  updateYtdlp: () => invoke<ToolStatus>("update_ytdlp"),
  installFfmpeg: () => invoke<ToolStatus>("install_ffmpeg"),
  getFilesInfo: (paths: string[]) =>
    invoke<FileBasicInfo[]>("get_files_info", { paths }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  cancelJob: (jobId: string) => invoke<void>("cancel_job", { jobId }),

  ytAnalyze: (url: string) => invoke<YoutubeMetadata>("yt_analyze", { url }),
  ytDownload: (req: {
    jobId: string;
    url: string;
    format: "mp3" | "mp4";
    bitrate?: number;
    resolution?: number;
    outputDir: string;
  }) => invoke<YoutubeDownloadResult>("yt_download", { req }),

  videoProbe: (path: string) => invoke<VideoInfo>("video_probe", { path }),
  videoCompress: (req: {
    jobId: string;
    inputPath: string;
    outputDir: string;
    targetMb: number;
    codec: "h264" | "h265";
    autoDownscale: boolean;
    useGpu: boolean;
  }) => invoke<CompressResult>("video_compress", { req }),

  imageConvert: (req: {
    inputPaths: string[];
    outputDir: string;
    targetFormat: string;
    quality: number;
    resizeMode: "none" | "pixels" | "percent";
    resizeWidth?: number;
    resizeHeight?: number;
    resizePercent?: number;
    keepExif: boolean;
    pdfMerge: boolean;
    svgMode: "color" | "bw";
  }) => invoke<ImageConvertBatchResult>("image_convert", { req }),

  onYtProgress: (cb: (p: YoutubeProgress) => void): Promise<UnlistenFn> =>
    listen<YoutubeProgress>("yt-progress", (e) => cb(e.payload)),
  onCompressProgress: (cb: (p: CompressProgress) => void): Promise<UnlistenFn> =>
    listen<CompressProgress>("compress-progress", (e) => cb(e.payload)),
  onImageProgress: (cb: (p: ImageProgress) => void): Promise<UnlistenFn> =>
    listen<ImageProgress>("image-progress", (e) => cb(e.payload)),
  onToolProgress: (cb: (p: DownloadToolProgress) => void): Promise<UnlistenFn> =>
    listen<DownloadToolProgress>("tool-progress", (e) => cb(e.payload)),
};

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(2)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatDuration(sec: number): string {
  if (!Number.isFinite(sec) || sec <= 0) return "00:00";
  const s = Math.floor(sec);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(r)}` : `${pad(m)}:${pad(r)}`;
}

export function esc(str: string): string {
  return str
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function uid(): string {
  return `${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}
