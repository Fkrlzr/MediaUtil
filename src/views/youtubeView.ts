import { open } from "@tauri-apps/plugin-dialog";
import { api, esc, formatDuration, uid } from "../api";
import { getLanguage, t } from "../i18n";
import type {
  DependencyStatus,
  YoutubeMetadata,
  YoutubeProgress,
  YoutubeQueueItem,
} from "../types";

export interface YoutubeViewHost {
  getOutputDir: () => string;
  getDeps: () => DependencyStatus | null;
  goToSettings: () => void;
  showToast: (title: string, body: string, folderPath?: string) => void;
}

export class YoutubeView {
  private host: YoutubeViewHost;
  private container: HTMLElement | null = null;

  private urlInput = "";
  private analyzing = false;
  private analyzeError: string | null = null;
  private metadata: YoutubeMetadata | null = null;

  private format: "mp3" | "mp4" = "mp4";
  private bitrate = 192;
  private resolution = 1080;
  private outputDirOverride: string | null = null;

  private queue: YoutubeQueueItem[] = [];
  private processingQueue = false;

  constructor(host: YoutubeViewHost) {
    this.host = host;
  }

  private get effectiveOutputDir(): string {
    return this.outputDirOverride ?? this.host.getOutputDir();
  }

  public mount(el: HTMLElement): void {
    this.container = el;
    this.render();
  }

  public unmount(): void {
    this.container = null;
  }

  public onProgress(p: YoutubeProgress): void {
    const item = this.queue.find((q) => q.jobId === p.jobId);
    if (!item) return;
    item.percent = p.percent;
    item.speed = p.speed;
    item.eta = p.eta;
    item.stageText = p.status;
    this.patchQueueRow(item);
  }

  private patchQueueRow(item: YoutubeQueueItem): void {
    if (!this.container) return;
    const row = this.container.querySelector(`[data-job="${item.jobId}"]`);
    if (!row) return;
    const fill = row.querySelector<HTMLElement>(".progress-fill");
    const meta = row.querySelector<HTMLElement>("[data-job-meta]");
    if (fill) {
      fill.style.width = `${Math.min(100, Math.max(0, item.percent)).toFixed(1)}%`;
    }
    if (meta) {
      meta.textContent = `${item.stageText} ${item.percent.toFixed(0)}% | ${item.speed} | ETA ${item.eta}`;
    }
  }

  private async handleAnalyze(pasteFirst: boolean): Promise<void> {
    if (this.analyzing) return;
    if (pasteFirst && !this.urlInput.trim()) {
      try {
        const clip = await navigator.clipboard.readText();
        if (clip.trim()) this.urlInput = clip.trim();
      } catch {
        // Clipboard permission denied or unavailable
      }
    }
    const url = this.urlInput.trim();
    if (!url) {
      this.analyzeError = t("ytPasteFirst");
      this.render();
      return;
    }

    this.analyzing = true;
    this.analyzeError = null;
    this.render();

    try {
      const meta = await api.ytAnalyze(url);
      this.metadata = meta;
      if (meta.resolutions.length > 0 && !meta.resolutions.includes(this.resolution)) {
        this.resolution = meta.resolutions[meta.resolutions.length - 1];
      }
    } catch (err) {
      this.analyzeError = String(err);
      this.metadata = null;
    } finally {
      this.analyzing = false;
      this.render();
    }
  }

  private enqueueCurrent(startNow: boolean): void {
    if (!this.metadata) return;
    const item: YoutubeQueueItem = {
      jobId: uid(),
      url: this.metadata.url,
      title: this.metadata.title,
      channel: this.metadata.channel,
      duration: this.metadata.duration,
      format: this.format,
      bitrate: this.bitrate,
      resolution: this.resolution,
      outputDir: this.effectiveOutputDir,
      status: "queued",
      percent: 0,
      speed: "-",
      eta: "-",
      stageText: t("ytWaiting"),
    };
    this.queue.unshift(item);
    this.render();
    if (startNow) {
      void this.processQueue();
    }
  }

  private async processQueue(): Promise<void> {
    if (this.processingQueue) return;
    this.processingQueue = true;

    try {
      while (true) {
        const next = [...this.queue].reverse().find((q) => q.status === "queued");
        if (!next) break;
        next.status = "running";
        next.stageText = t("ytStarting");
        this.render();

        try {
          const res = await api.ytDownload({
            jobId: next.jobId,
            url: next.url,
            format: next.format,
            bitrate: next.format === "mp3" ? next.bitrate : undefined,
            resolution: next.format === "mp4" ? next.resolution : undefined,
            outputDir: next.outputDir,
          });
          next.status = "done";
          next.percent = 100;
          next.stageText = t("ytDone");
          next.outputPath = res.outputPath;
          this.host.showToast(
            t("ytToastTitle"),
            `${next.title} (${next.format.toUpperCase()})`,
            res.outputPath
          );
        } catch (err) {
          next.status = "error";
          next.error = String(err);
          next.stageText = t("ytFailed");
        }
        this.render();
      }
    } finally {
      this.processingQueue = false;
    }
  }

  public render(): void {
    if (!this.container) return;
    const deps = this.host.getDeps();
    const missingTools: string[] = [];
    if (deps && !deps.ytdlp.installed) missingTools.push("yt-dlp");
    if (deps && !deps.ffmpeg.installed) missingTools.push("FFmpeg");
    const joiner = getLanguage() === "id" ? " dan " : " and ";
    const hasQueued = this.queue.some((q) => q.status === "queued");

    this.container.innerHTML = `
      <div class="view-wrap">
        <div class="page-header">
          <div>
            <h1 class="display page-title">${esc(t("ytTitleLeft"))} <span class="page-title-highlight">${esc(t("ytTitleRight"))}</span></h1>
            <p class="page-subtitle">${esc(t("ytSubtitle"))}</p>
          </div>
        </div>

        ${
          missingTools.length > 0
            ? `
          <div class="alert alert-warn" role="alert">
            <div>
              <p class="label" style="margin:0;">${esc(t("ytMissingTitle"))}</p>
              <p style="margin:4px 0 0;font-size:13px;">${esc(t("ytMissingBody", { tools: missingTools.join(joiner) }))}</p>
            </div>
            <button type="button" class="btn btn-sm btn-primary" data-action="go-settings">${esc(t("ytOpenSettings"))}</button>
          </div>
        `
            : ""
        }

        <section class="panel stack">
          <div class="field">
            <label for="yt-url-input" class="label">${esc(t("ytUrlLabel"))}</label>
            <div class="row-nowrap">
              <input
                id="yt-url-input"
                type="url"
                class="input"
                placeholder="${esc(t("ytUrlPlaceholder"))}"
                value="${esc(this.urlInput)}"
                ${this.analyzing ? "disabled" : ""}
              />
              <button type="button" class="btn btn-primary" data-action="analyze" ${this.analyzing ? "disabled" : ""}>
                ${esc(this.analyzing ? t("ytAnalyzing") : t("ytAnalyze"))}
              </button>
            </div>
          </div>

          ${
            this.analyzeError
              ? `
            <div class="alert alert-error" role="alert">
              <div>
                <p class="label" style="margin:0;">${esc(t("ytAnalyzeErrTitle"))}</p>
                <p class="mono" style="margin:4px 0 0;font-size:12px;color:var(--color-ink);">${esc(this.analyzeError)}</p>
              </div>
              <button type="button" class="btn btn-sm btn-ghost" data-action="clear-error">${esc(t("close"))}</button>
            </div>
          `
              : ""
          }

          ${
            this.metadata
              ? `
            <div class="panel-tight stack" style="background:var(--color-paper);">
              <div class="yt-preview">
                ${
                  this.metadata.thumbnail
                    ? `<img class="yt-thumb" src="${esc(this.metadata.thumbnail)}" alt="Thumbnail ${esc(this.metadata.title)}" width="210" height="118" />`
                    : `<div class="yt-thumb" style="display:flex;align-items:center;justify-content:center;"><span class="label">${esc(t("ytNoPreview"))}</span></div>`
                }
                <div class="stack" style="flex:1;min-width:0;gap:6px;">
                  <div style="font-weight:700;font-size:15px;">${esc(this.metadata.title)}</div>
                  <div class="row">
                    <span class="badge">${esc(this.metadata.channel)}</span>
                    <span class="badge badge-accent mono">${formatDuration(this.metadata.duration)}</span>
                  </div>
                </div>
              </div>

              <div class="grid-2" style="padding-top:6px;border-top:2px solid var(--color-hair);">
                <div class="field">
                  <span class="label">${esc(t("ytFormatLabel"))}</span>
                  <div class="row">
                    <button type="button" class="btn-chip ${this.format === "mp4" ? "active" : ""}" data-fmt="mp4">MP4 (Video)</button>
                    <button type="button" class="btn-chip ${this.format === "mp3" ? "active" : ""}" data-fmt="mp3">MP3 (Audio)</button>
                  </div>
                </div>

                ${
                  this.format === "mp3"
                    ? `
                  <div class="field">
                    <label for="yt-bitrate" class="label">${esc(t("ytBitrateLabel"))}</label>
                    <select id="yt-bitrate" class="select">
                      ${[128, 192, 320]
                        .map(
                          (b) =>
                            `<option value="${b}" ${this.bitrate === b ? "selected" : ""}>${b} kbps</option>`
                        )
                        .join("")}
                    </select>
                  </div>
                `
                    : `
                  <div class="field">
                    <label for="yt-res" class="label">${esc(t("ytResLabel"))}</label>
                    <select id="yt-res" class="select">
                      ${this.metadata.resolutions
                        .map(
                          (r) =>
                            `<option value="${r}" ${this.resolution === r ? "selected" : ""}>${r === 2160 ? "4K (2160p)" : r === 1440 ? "2K (1440p)" : `${r}p`}</option>`
                        )
                        .join("")}
                    </select>
                  </div>
                `
                }
              </div>

              <div class="field">
                <label for="yt-outdir" class="label">${esc(t("ytOutputDirLabel"))}</label>
                <div class="row-nowrap">
                  <input id="yt-outdir" type="text" class="input" value="${esc(this.effectiveOutputDir)}" readonly />
                  <button type="button" class="btn btn-secondary" data-action="pick-dir">${esc(t("browseFolder"))}</button>
                </div>
              </div>

              <div class="row">
                <button type="button" class="btn btn-primary" data-action="download-now">${esc(t("ytDownloadNow"))}</button>
                <button type="button" class="btn btn-secondary" data-action="enqueue-only">${esc(t("ytAddQueue"))}</button>
              </div>
            </div>
          `
              : ""
          }
        </section>

        <section class="stack">
          <div class="row-between">
            <h2 class="label" style="margin:0;">${esc(t("ytQueueHeading", { count: this.queue.length }))}</h2>
            <div class="row">
              ${
                hasQueued && !this.processingQueue
                  ? `<button type="button" class="btn btn-sm btn-primary" data-action="start-queue">${esc(t("ytStartQueue"))}</button>`
                  : ""
              }
              ${
                this.queue.some((q) => q.status === "done" || q.status === "error")
                  ? `<button type="button" class="btn btn-sm btn-ghost" data-action="clear-finished">${esc(t("ytClearFinished"))}</button>`
                  : ""
              }
            </div>
          </div>

          ${
            this.queue.length === 0
              ? `<div class="empty-box">${esc(t("ytQueueEmpty"))}</div>`
              : `
            <div class="list-box">
              ${this.queue
                .map(
                  (item) => `
                <div class="list-item" data-job="${item.jobId}" style="flex-direction:column;align-items:stretch;gap:8px;">
                  <div class="row-between">
                    <div style="min-width:0;flex:1;">
                      <div class="truncate" style="font-weight:600;">${esc(item.title)}</div>
                      <div class="mono" style="font-size:11px;color:var(--color-ash);margin-top:2px;">
                        ${item.format.toUpperCase()} ${item.format === "mp3" ? `${item.bitrate}kbps` : `${item.resolution}p`} | ${formatDuration(item.duration)}
                      </div>
                    </div>
                    <div class="row">
                      <span class="badge ${
                        item.status === "done"
                          ? "badge-ok"
                          : item.status === "error"
                          ? "badge-stop"
                          : item.status === "running"
                          ? "badge-accent"
                          : "badge-off"
                      }">${esc(item.status === "done" ? t("ytDone") : item.status === "error" ? t("ytFailed") : item.status === "running" ? t("ytRunning") : t("ytQueued"))}</span>
                      ${
                        item.status === "running"
                          ? `<button type="button" class="btn btn-sm btn-danger" data-cancel="${item.jobId}">${esc(t("cancel"))}</button>`
                          : ""
                      }
                      ${
                        item.status === "done" && item.outputPath
                          ? `<button type="button" class="btn btn-sm btn-secondary" data-open="${esc(item.outputPath)}">${esc(t("openFolder"))}</button>`
                          : ""
                      }
                      ${
                        item.status === "error"
                          ? `<button type="button" class="btn btn-sm btn-secondary" data-retry="${item.jobId}">${esc(t("retry"))}</button>`
                          : ""
                      }
                      ${
                        item.status !== "running"
                          ? `<button type="button" class="btn btn-sm btn-ghost" data-remove="${item.jobId}">${esc(t("remove"))}</button>`
                          : ""
                      }
                    </div>
                  </div>
                  ${
                    item.status === "running" || item.status === "done"
                      ? `
                    <div>
                      <div class="progress-track">
                        <div class="progress-fill ${item.status === "done" ? "done" : ""}" style="width:${item.percent.toFixed(1)}%;"></div>
                      </div>
                      <div class="mono" data-job-meta style="font-size:11px;color:var(--color-ash);margin-top:4px;">
                        ${esc(item.stageText)} ${item.percent.toFixed(0)}% | ${esc(item.speed)} | ETA ${esc(item.eta)}
                      </div>
                    </div>
                  `
                      : ""
                  }
                  ${
                    item.error
                      ? `<div class="mono" style="font-size:11px;color:var(--color-stop);">${esc(item.error)}</div>`
                      : ""
                  }
                </div>
              `
                )
                .join("")}
            </div>
          `
          }
        </section>
      </div>
    `;

    this.bindEvents();
  }

  private bindEvents(): void {
    if (!this.container) return;
    const root = this.container;

    const urlEl = root.querySelector<HTMLInputElement>("#yt-url-input");
    urlEl?.addEventListener("input", (e) => {
      this.urlInput = (e.target as HTMLInputElement).value;
    });
    urlEl?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        void this.handleAnalyze(false);
      }
    });

    root.querySelector('[data-action="analyze"]')?.addEventListener("click", () => {
      void this.handleAnalyze(true);
    });
    root.querySelector('[data-action="clear-error"]')?.addEventListener("click", () => {
      this.analyzeError = null;
      this.render();
    });
    root.querySelector('[data-action="go-settings"]')?.addEventListener("click", () => {
      this.host.goToSettings();
    });

    root.querySelectorAll<HTMLButtonElement>("[data-fmt]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.format = btn.dataset.fmt === "mp3" ? "mp3" : "mp4";
        this.render();
      });
    });

    root.querySelector<HTMLSelectElement>("#yt-bitrate")?.addEventListener("change", (e) => {
      this.bitrate = Number((e.target as HTMLSelectElement).value);
    });
    root.querySelector<HTMLSelectElement>("#yt-res")?.addEventListener("change", (e) => {
      this.resolution = Number((e.target as HTMLSelectElement).value);
    });

    root.querySelector('[data-action="pick-dir"]')?.addEventListener("click", async () => {
      const dir = await open({ directory: true, multiple: false });
      if (typeof dir === "string" && dir) {
        this.outputDirOverride = dir;
        this.render();
      }
    });

    root.querySelector('[data-action="download-now"]')?.addEventListener("click", () => {
      this.enqueueCurrent(true);
    });
    root.querySelector('[data-action="enqueue-only"]')?.addEventListener("click", () => {
      this.enqueueCurrent(false);
    });
    root.querySelector('[data-action="start-queue"]')?.addEventListener("click", () => {
      void this.processQueue();
    });
    root.querySelector('[data-action="clear-finished"]')?.addEventListener("click", () => {
      this.queue = this.queue.filter((q) => q.status === "queued" || q.status === "running");
      this.render();
    });

    root.querySelectorAll<HTMLButtonElement>("[data-cancel]").forEach((btn) => {
      btn.addEventListener("click", () => {
        void api.cancelJob(btn.dataset.cancel!);
      });
    });
    root.querySelectorAll<HTMLButtonElement>("[data-open]").forEach((btn) => {
      btn.addEventListener("click", () => {
        void api.openFolder(btn.dataset.open!);
      });
    });
    root.querySelectorAll<HTMLButtonElement>("[data-retry]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const item = this.queue.find((q) => q.jobId === btn.dataset.retry);
        if (item) {
          item.status = "queued";
          item.error = undefined;
          item.percent = 0;
          item.stageText = t("ytWaiting");
          this.render();
          void this.processQueue();
        }
      });
    });
    root.querySelectorAll<HTMLButtonElement>("[data-remove]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.queue = this.queue.filter((q) => q.jobId !== btn.dataset.remove);
        this.render();
      });
    });
  }
}
