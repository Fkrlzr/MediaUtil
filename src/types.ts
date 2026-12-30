export type TabId = "youtube" | "compress" | "image" | "settings";

export type ThemeMode = "system" | "light" | "dark";
export type Language = "en" | "id";

export interface AppSettings {
  outputDir: string;
  theme: ThemeMode;
  notifyOnComplete: boolean;
  language: Language;
}

export interface ToolStatus {
  installed: boolean;
  path: string | null;
  version: string | null;
}

export interface DependencyStatus {
  ytdlp: ToolStatus;
  ffmpeg: ToolStatus;
  ffprobe: ToolStatus;
  gpuEncoders: string[];
}

export interface DownloadToolProgress {
  tool: string;
  percent: number;
  message: string;
}

export interface YoutubeMetadata {
  id: string;
  url: string;
  title: string;
  channel: string;
  duration: number;
  thumbnail: string | null;
  resolutions: number[];
}

export interface YoutubeProgress {
  jobId: string;
  percent: number;
  speed: string;
  eta: string;
  status: string;
}

export interface YoutubeDownloadResult {
  jobId: string;
  outputPath: string;
}

export interface YoutubeQueueItem {
  jobId: string;
  url: string;
  title: string;
  channel: string;
  duration: number;
  format: "mp3" | "mp4";
  bitrate: number;
  resolution: number;
  outputDir: string;
  status: "queued" | "running" | "done" | "error";
  percent: number;
  speed: string;
  eta: string;
  stageText: string;
  outputPath?: string;
  error?: string;
}

export interface VideoInfo {
  path: string;
  filename: string;
  sizeBytes: number;
  durationSec: number;
  width: number;
  height: number;
  codec: string;
  hasAudio: boolean;
}

export interface CompressProgress {
  jobId: string;
  percent: number;
  stage: string;
}

export interface CompressResult {
  outputPath: string;
  originalBytes: number;
  compressedBytes: number;
  targetBytes: number;
  savedPercent: number;
  encoderUsed: string;
  targetHeight: number | null;
}

export interface FileBasicInfo {
  path: string;
  name: string;
  ext: string;
  sizeBytes: number;
}

export interface ImageConvertItemResult {
  inputPath: string;
  outputPath: string;
  originalBytes: number;
  outputBytes: number;
  ok: boolean;
  error: string | null;
}

export interface ImageConvertBatchResult {
  items: ImageConvertItemResult[];
  outputDir: string;
}

export interface ImageProgress {
  current: number;
  total: number;
  filename: string;
}
