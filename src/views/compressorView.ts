import { open } from "@tauri-apps/plugin-dialog";
import { api, esc, formatBytes, formatDuration, uid } from "../api";
import { t } from "../i18n";
import type {
  CompressProgress,
  CompressResult,
  DependencyStatus,
  VideoInfo,
} from "../types";

export interface CompressorViewHost {
  getOutputDir: () => string;
  getDeps: () => DependencyStatus | null;
  goToSettings: () => void;
  showToast: (title: string, body: string, folderPath?: string) => void;
}

export class CompressorView {
  private host: CompressorViewHost;
  private container: HTMLElement | null = null;

  private video: VideoInfo | null = null;
  private probing = false;
  private targetMb = 10;
  private codec: "h264" | "h265" = "h264";
  private autoDownscale = true;
  private useGpu = false;
  private outputDirOverride: string | null = null;

  private runningJobId: string | null = null;
  private progressPct = 0;
  private progressStage = "";
  private error: string | null = null;
  private result: CompressResult | null = null;

  constructor(host: CompressorViewHost) {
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

  public async loadVideoPath(path: string): Promise<void> {
    if (this.runningJobId) return;
    this.probing = true;
    this.error = null;
    this.result = null;
    this.render();

    try {
      this.video = await api.videoProbe(path);
    } catch (err) {
      this.video = null;
      this.error = String(err);
    } finally {
      this.probing = false;
      this.render();
    }
  }

  public onProgress(p: CompressProgress): void {
    if (p.jobId !== this.runningJobId) return;
    this.progressPct = p.percent;
    this.progressStage = p.stage;
    if (!this.container) return;
    const fill = this.container.querySelector<HTMLElement>("[data-comp-fill]");
    const label = this.container.querySelector<HTMLElement>("[data-comp-stage]");
    if (fill) fill.style.width = `${Math.min(100, Math.max(0, p.percent)).toFixed(1)}%`;
    if (label) label.textContent = `${p.stage} (${p.percent.toFixed(0)}%)`;
  }

  private async pickVideo(): Promise<void> {
    const selected = await open({
      multiple: false,
      filters: [
        { name: "Video", extensions: ["mp4", "mkv", "mov", "avi", "webm", "m4v"] },
      ],
    });
    if (typeof selected === "string" && selected) {
      await this.loadVideoPath(selected);
    }
  }

  private async startCompress(): Promise<void> {
    if (!this.video || this.runningJobId) return;
    if (!Number.isFinite(this.targetMb) || this.targetMb <= 0.2) {
      this.error = t("compMinErr");
      this.render();
      return;
    }

    const jobId = uid();
    this.runningJobId = jobId;
    this.progressPct = 0;
    this.progressStage = t("compPreparing");
    this.error = null;
    this.result = null;
    this.render();

    try {
      const res = await api.videoCompress({
        jobId,
        inputPath: this.video.path,
        outputDir: this.effectiveOutputDir,
        targetMb: this.targetMb,
        codec: this.codec,
        autoDownscale: this.autoDownscale,
        useGpu: this.useGpu,
      });
      this.result = res;
      this.host.showToast(
        t("compToastTitle"),
        t("compToastBody", {
          size: formatBytes(res.compressedBytes),
          pct: Math.max(0, res.savedPercent).toFixed(1),
        }),
        res.outputPath
      );
    } catch (err) {
      this.error = String(err);
    } finally {
      this.runningJobId = null;
      this.render();
    }
  }

  public render(): void {
    if (!this.container) return;
    const deps = this.host.getDeps();
    const missingFfmpeg = deps && (!deps.ffmpeg.installed || !deps.ffprobe.installed);
    const gpuEncoders = deps?.gpuEncoders ?? [];
    const hasGpu = gpuEncoders.length > 0;
    const busy = this.runningJobId !== null;

    const presets = [
      { label: "Discord Free", mb: 10 },
      { label: "WhatsApp", mb: 16 },
      { label: "Email", mb: 25 },
      { label: "Discord Nitro", mb: 50 },
      { label: t("compPresetLarge"), mb: 100 },
    ];

    this.container.innerHTML = `
      <div class="view-wrap">
        <div class="page-header">
          <div>
            <h1 class="display page-title">${esc(t("compTitleLeft"))} <span class="page-title-highlight">${esc(t("compTitleRight"))}</span></h1>
            <p class="page-subtitle">${esc(t("compSubtitle"))}</p>
          </div>
        </div>

        ${
          missingFfmpeg
            ? `
          <div class="alert alert-warn" role="alert">
            <div>
              <p class="label" style="margin:0;">${esc(t("compMissingTitle"))}</p>
              <p style="margin:4px 0 0;font-size:13px;">${esc(t("compMissingBody"))}</p>
            </div>
            <button type="button" class="btn btn-sm btn-primary" data-action="go-settings">${esc(t("ytOpenSettings"))}</button>
          </div>
        `
            : ""
        }

        <section class="panel stack">
          ${
            !this.video
              ? `
            <div class="dropzone" data-action="pick-video" role="region" aria-label="${esc(t("compDropAria"))}">
              <div class="label" style="font-size:13px;">${esc(this.probing ? t("compDropProbing") : t("compDropTitle"))}</div>
              <p class="muted" style="margin:0;">${esc(t("compDropHint"))}</p>
              <button type="button" class="btn btn-primary" data-action="pick-video" ${this.probing ? "disabled" : ""}>${esc(t("compPickBtn"))}</button>
            </div>
          `
              : `
            <div class="panel-tight" style="background:var(--color-paper);">
              <div class="row-between">
                <div style="min-width:0;flex:1;">
                  <div class="label" style="color:var(--color-ash);">${esc(t("compSourceLabel"))}</div>
                  <div class="truncate" style="font-weight:700;font-size:15px;margin-top:3px;">${esc(this.video.filename)}</div>
                  <div class="row" style="margin-top:8px;">
                    <span class="badge">${this.video.width}x${this.video.height}</span>
                    <span class="badge">${formatDuration(this.video.durationSec)}</span>
                    <span class="badge badge-accent">${formatBytes(this.video.sizeBytes)}</span>
                    <span class="badge badge-off">${esc(this.video.codec)}</span>
                  </div>
                </div>
                <button type="button" class="btn btn-sm btn-secondary" data-action="pick-video" ${busy ? "disabled" : ""}>${esc(t("compChangeBtn"))}</button>
              </div>
            </div>
          `
          }

          <div class="field">
            <label for="comp-target-mb" class="label">${esc(t("compTargetLabel"))}</label>
            <div class="row-nowrap">
              <input
                id="comp-target-mb"
                type="number"
                min="0.5"
                step="0.5"
                class="input"
                style="max-width:160px;"
                value="${this.targetMb}"
                ${busy ? "disabled" : ""}
              />
              <span class="label" style="color:var(--color-ash);">MB</span>
            </div>
            <div class="row" style="margin-top:4px;">
              ${presets
                .map(
                  (p) => `
                <button
                  type="button"
                  class="btn-chip ${this.targetMb === p.mb ? "active" : ""}"
                  data-preset="${p.mb}"
                  ${busy ? "disabled" : ""}
                >${esc(p.label)} (${p.mb} MB)</button>
              `
                )
                .join("")}
            </div>
          </div>

          <details class="advanced-box">
            <summary>
              <span>${esc(t("compAdvSummary"))}</span>
              <span class="mono" style="font-size:11px;color:var(--color-ash);">${this.codec.toUpperCase()}${this.useGpu ? " + GPU" : ""}</span>
            </summary>
            <div class="advanced-body">
              <div class="grid-2">
                <div class="field">
                  <label for="comp-codec" class="label">${esc(t("compCodecLabel"))}</label>
                  <select id="comp-codec" class="select" ${busy ? "disabled" : ""}>
                    <option value="h264" ${this.codec === "h264" ? "selected" : ""}>${esc(t("compCodecH264"))}</option>
                    <option value="h265" ${this.codec === "h265" ? "selected" : ""}>${esc(t("compCodecH265"))}</option>
                  </select>
                </div>

                <div class="field">
                  <label for="comp-outdir" class="label">${esc(t("ytOutputDirLabel"))}</label>
                  <div class="row-nowrap">
                    <input id="comp-outdir" type="text" class="input" value="${esc(this.effectiveOutputDir)}" readonly />
                    <button type="button" class="btn btn-secondary" data-action="pick-dir" ${busy ? "disabled" : ""}>${esc(t("change"))}</button>
                  </div>
                </div>
              </div>

              <label class="checkbox-label">
                <input type="checkbox" id="comp-downscale" ${this.autoDownscale ? "checked" : ""} ${busy ? "disabled" : ""} />
                <span>${esc(t("compDownscale"))}</span>
              </label>

              <label class="checkbox-label">
                <input type="checkbox" id="comp-gpu" ${this.useGpu && hasGpu ? "checked" : ""} ${busy || !hasGpu ? "disabled" : ""} />
                <span>${esc(t("compGpu", { info: hasGpu ? gpuEncoders.join(", ") : t("compGpuNone") }))}</span>
              </label>
            </div>
          </details>

          <div class="row">
            <button type="button" class="btn btn-primary" data-action="start" ${!this.video || busy ? "disabled" : ""}>
              ${esc(busy ? t("compBusyBtn") : t("compStartBtn"))}
            </button>
            ${
              busy
                ? `<button type="button" class="btn btn-danger" data-action="cancel">${esc(t("cancel"))}</button>`
                : ""
            }
          </div>

          ${
            busy
              ? `
            <div class="stack" style="gap:6px;">
              <div class="progress-track">
                <div class="progress-fill" data-comp-fill style="width:${this.progressPct.toFixed(1)}%;"></div>
              </div>
              <div class="mono" data-comp-stage style="font-size:12px;color:var(--color-ash);">
                ${esc(this.progressStage)} (${this.progressPct.toFixed(0)}%)
              </div>
            </div>
          `
              : ""
          }

          ${
            this.error
              ? `
            <div class="alert alert-error" role="alert">
              <div>
                <p class="label" style="margin:0;">${esc(t("compErrTitle"))}</p>
                <p class="mono" style="margin:4px 0 0;font-size:12px;color:var(--color-ink);">${esc(this.error)}</p>
              </div>
              <button type="button" class="btn btn-sm btn-ghost" data-action="clear-error">${esc(t("close"))}</button>
            </div>
          `
              : ""
          }
        </section>

        ${
          this.result
            ? `
          <section class="stack">
            <div class="row-between">
              <h2 class="label" style="margin:0;">${esc(t("compResultHeading"))}</h2>
              <button type="button" class="btn btn-sm btn-primary" data-action="open-result">${esc(t("openFolder"))}</button>
            </div>
            <div class="compare-grid">
              <div class="compare-cell">
                <div class="label" style="color:var(--color-ash);">${esc(t("compOrigSize"))}</div>
                <div class="compare-val mono">${formatBytes(this.result.originalBytes)}</div>
              </div>
              <div class="compare-cell">
                <div class="label" style="color:var(--color-ash);">${esc(t("compFinalSize"))}</div>
                <div class="compare-val mono" style="color:var(--color-accent);">${formatBytes(this.result.compressedBytes)}</div>
              </div>
              <div class="compare-cell">
                <div class="label" style="color:var(--color-ash);">${esc(t("compSaved"))}</div>
                <div class="compare-val mono" style="color:var(--color-ok);">${Math.max(0, this.result.savedPercent).toFixed(1)}%</div>
              </div>
            </div>
            <div class="row">
              <span class="badge badge-ok">${esc(t("compEncoder", { enc: this.result.encoderUsed }))}</span>
              ${
                this.result.targetHeight
                  ? `<span class="badge badge-accent">${esc(t("compDownscaledTo", { h: this.result.targetHeight }))}</span>`
                  : `<span class="badge">${esc(t("compKeptRes"))}</span>`
              }
              <span class="badge ${this.result.compressedBytes <= this.result.targetBytes ? "badge-ok" : "badge-stop"}">
                ${esc(this.result.compressedBytes <= this.result.targetBytes ? t("compWithinTarget") : t("compOverTarget"))}
              </span>
            </div>
          </section>
        `
            : ""
        }
      </div>
    `;

    this.bindEvents();
  }

  private bindEvents(): void {
    if (!this.container) return;
    const root = this.container;

    root.querySelectorAll('[data-action="pick-video"]').forEach((el) => {
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (!this.runningJobId) void this.pickVideo();
      });
    });

    root.querySelector('[data-action="go-settings"]')?.addEventListener("click", () => {
      this.host.goToSettings();
    });

    root.querySelector<HTMLInputElement>("#comp-target-mb")?.addEventListener("input", (e) => {
      this.targetMb = Number((e.target as HTMLInputElement).value);
    });

    root.querySelectorAll<HTMLButtonElement>("[data-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.targetMb = Number(btn.dataset.preset);
        this.render();
      });
    });

    root.querySelector<HTMLSelectElement>("#comp-codec")?.addEventListener("change", (e) => {
      this.codec = (e.target as HTMLSelectElement).value === "h265" ? "h265" : "h264";
      this.render();
    });

    root.querySelector<HTMLInputElement>("#comp-downscale")?.addEventListener("change", (e) => {
      this.autoDownscale = (e.target as HTMLInputElement).checked;
    });

    root.querySelector<HTMLInputElement>("#comp-gpu")?.addEventListener("change", (e) => {
      this.useGpu = (e.target as HTMLInputElement).checked;
      this.render();
    });

    root.querySelector('[data-action="pick-dir"]')?.addEventListener("click", async () => {
      const dir = await open({ directory: true, multiple: false });
      if (typeof dir === "string" && dir) {
        this.outputDirOverride = dir;
        this.render();
      }
    });

    root.querySelector('[data-action="start"]')?.addEventListener("click", () => {
      void this.startCompress();
    });
    root.querySelector('[data-action="cancel"]')?.addEventListener("click", () => {
      if (this.runningJobId) void api.cancelJob(this.runningJobId);
    });
    root.querySelector('[data-action="clear-error"]')?.addEventListener("click", () => {
      this.error = null;
      this.render();
    });
    root.querySelector('[data-action="open-result"]')?.addEventListener("click", () => {
      if (this.result) void api.openFolder(this.result.outputPath);
    });
  }
}
