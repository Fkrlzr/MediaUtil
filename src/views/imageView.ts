import { open } from "@tauri-apps/plugin-dialog";
import { api, esc, formatBytes } from "../api";
import { t } from "../i18n";
import type {
  FileBasicInfo,
  ImageConvertBatchResult,
  ImageProgress,
} from "../types";

export interface ImageViewHost {
  getOutputDir: () => string;
  showToast: (title: string, body: string, folderPath?: string) => void;
}

const TARGET_FORMATS = ["png", "jpg", "jpeg", "webp", "pdf", "svg"] as const;
type TargetFormat = (typeof TARGET_FORMATS)[number];

export class ImageView {
  private host: ImageViewHost;
  private container: HTMLElement | null = null;

  private files: FileBasicInfo[] = [];
  private targetFormat: TargetFormat = "webp";
  private quality = 85;
  private resizeMode: "none" | "pixels" | "percent" = "none";
  private resizeWidth = "";
  private resizeHeight = "";
  private resizePercent = 100;
  private keepExif = false;
  private pdfMerge = false;
  private svgMode: "color" | "bw" = "color";
  private outputDirOverride: string | null = null;

  private converting = false;
  private progressText = "";
  private progressPct = 0;
  private error: string | null = null;
  private batchResult: ImageConvertBatchResult | null = null;

  constructor(host: ImageViewHost) {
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

  public async addImagePaths(paths: string[]): Promise<void> {
    const existing = new Set(this.files.map((f) => f.path));
    const fresh = paths.filter((p) => !existing.has(p));
    if (fresh.length === 0) return;

    try {
      const infos = await api.getFilesInfo(fresh);
      this.files.push(...infos);
      this.batchResult = null;
      this.error = null;
      this.render();
    } catch (err) {
      this.error = String(err);
      this.render();
    }
  }

  public onProgress(p: ImageProgress): void {
    if (!this.converting) return;
    this.progressPct = p.total > 0 ? (p.current / p.total) * 100 : 0;
    this.progressText = t("imgProcessing", {
      cur: p.current,
      tot: p.total,
      name: p.filename,
    });
    if (!this.container) return;
    const fill = this.container.querySelector<HTMLElement>("[data-img-fill]");
    const txt = this.container.querySelector<HTMLElement>("[data-img-txt]");
    if (fill) fill.style.width = `${this.progressPct.toFixed(1)}%`;
    if (txt) txt.textContent = this.progressText;
  }

  private async pickImages(): Promise<void> {
    const selected = await open({
      multiple: true,
      filters: [
        {
          name: "Images",
          extensions: [
            "png",
            "jpg",
            "jpeg",
            "webp",
            "bmp",
            "tiff",
            "tif",
            "gif",
            "ico",
            "heic",
            "heif",
            "svg",
          ],
        },
      ],
    });
    if (Array.isArray(selected) && selected.length > 0) {
      await this.addImagePaths(selected);
    } else if (typeof selected === "string" && selected) {
      await this.addImagePaths([selected]);
    }
  }

  private async startConvert(): Promise<void> {
    if (this.files.length === 0 || this.converting) return;
    this.converting = true;
    this.progressPct = 5;
    this.progressText = t("imgStarting");
    this.error = null;
    this.batchResult = null;
    this.render();

    try {
      const w = Number(this.resizeWidth);
      const h = Number(this.resizeHeight);
      const res = await api.imageConvert({
        inputPaths: this.files.map((f) => f.path),
        outputDir: this.effectiveOutputDir,
        targetFormat: this.targetFormat,
        quality: this.quality,
        resizeMode: this.resizeMode,
        resizeWidth: this.resizeMode === "pixels" && w > 0 ? w : undefined,
        resizeHeight: this.resizeMode === "pixels" && h > 0 ? h : undefined,
        resizePercent: this.resizeMode === "percent" ? this.resizePercent : undefined,
        keepExif: this.keepExif,
        pdfMerge: this.pdfMerge,
        svgMode: this.svgMode,
      });
      this.batchResult = res;
      const okCount = res.items.filter((i) => i.ok).length;
      if (okCount > 0) {
        this.host.showToast(
          t("imgToastTitle"),
          t("imgToastBody", { count: okCount, fmt: this.targetFormat.toUpperCase() }),
          res.items.find((i) => i.ok)?.outputPath ?? res.outputDir
        );
      }
    } catch (err) {
      this.error = String(err);
    } finally {
      this.converting = false;
      this.render();
    }
  }

  public render(): void {
    if (!this.container) return;
    const isLossy = ["jpg", "jpeg", "webp", "pdf"].includes(this.targetFormat);
    const supportsExif = ["png", "jpg", "jpeg", "webp"].includes(this.targetFormat);

    this.container.innerHTML = `
      <div class="view-wrap">
        <div class="page-header">
          <div>
            <h1 class="display page-title">${esc(t("imgTitleLeft"))} <span class="page-title-highlight">${esc(t("imgTitleRight"))}</span></h1>
            <p class="page-subtitle">${esc(t("imgSubtitle"))}</p>
          </div>
        </div>

        <section class="panel stack">
          <div class="dropzone" data-action="pick-images" role="region" aria-label="${esc(t("imgDropAria"))}">
            <div class="label" style="font-size:13px;">${esc(t("imgDropTitle"))}</div>
            <p class="muted" style="margin:0;">${esc(t("imgDropHint"))}</p>
            <button type="button" class="btn btn-primary" data-action="pick-images" ${this.converting ? "disabled" : ""}>${esc(t("imgPickBtn"))}</button>
          </div>

          ${
            this.files.length > 0
              ? `
            <div class="stack" style="gap:8px;">
              <div class="row-between">
                <span class="label">${esc(t("imgListHeading", { count: this.files.length }))}</span>
                <button type="button" class="btn btn-sm btn-ghost" data-action="clear-files" ${this.converting ? "disabled" : ""}>${esc(t("imgClearAll"))}</button>
              </div>
              <div class="list-box" style="max-height:210px;overflow-y:auto;">
                ${this.files
                  .map(
                    (f, idx) => `
                  <div class="list-item" style="padding:8px 12px;">
                    <div class="row" style="min-width:0;flex:1;">
                      <span class="badge badge-off">${esc(f.ext || "IMG")}</span>
                      <span class="truncate" style="font-weight:500;">${esc(f.name)}</span>
                    </div>
                    <div class="row">
                      <span class="mono" style="font-size:12px;color:var(--color-ash);">${formatBytes(f.sizeBytes)}</span>
                      <button type="button" class="btn btn-sm btn-ghost" data-rm-idx="${idx}" ${this.converting ? "disabled" : ""}>${esc(t("remove"))}</button>
                    </div>
                  </div>
                `
                  )
                  .join("")}
              </div>
            </div>
          `
              : ""
          }

          <div class="field">
            <span class="label">${esc(t("imgTargetFormat"))}</span>
            <div class="row">
              ${TARGET_FORMATS.map(
                (fmt) => `
                <button
                  type="button"
                  class="btn-chip ${this.targetFormat === fmt ? "active" : ""}"
                  data-target-fmt="${fmt}"
                  ${this.converting ? "disabled" : ""}
                >${fmt.toUpperCase()}</button>
              `
              ).join("")}
            </div>
          </div>

          ${
            this.targetFormat === "svg"
              ? `
            <div class="alert alert-warn">
              <div>
                <p class="label" style="margin:0;">${esc(t("imgSvgNoteTitle"))}</p>
                <p style="margin:4px 0 0;font-size:13px;">${esc(t("imgSvgNoteBody"))}</p>
              </div>
            </div>
            <div class="field">
              <span class="label">${esc(t("imgSvgPresetLabel"))}</span>
              <div class="row">
                <button type="button" class="btn-chip ${this.svgMode === "color" ? "active" : ""}" data-svg-mode="color">${esc(t("imgSvgColor"))}</button>
                <button type="button" class="btn-chip ${this.svgMode === "bw" ? "active" : ""}" data-svg-mode="bw">${esc(t("imgSvgBw"))}</button>
              </div>
            </div>
          `
              : ""
          }

          ${
            this.targetFormat === "pdf"
              ? `
            <div class="field">
              <span class="label">${esc(t("imgPdfModeLabel"))}</span>
              <div class="row">
                <button type="button" class="btn-chip ${!this.pdfMerge ? "active" : ""}" data-pdf-merge="false">${esc(t("imgPdfSingle"))}</button>
                <button type="button" class="btn-chip ${this.pdfMerge ? "active" : ""}" data-pdf-merge="true">${esc(t("imgPdfMerge"))}</button>
              </div>
            </div>
          `
              : ""
          }

          ${
            isLossy
              ? `
            <div class="field">
              <div class="row-between">
                <label for="img-quality" class="label">${esc(t("imgQualityLabel", { fmt: this.targetFormat.toUpperCase() }))}</label>
                <span class="mono" data-quality-val style="font-size:12px;font-weight:700;">${this.quality}%</span>
              </div>
              <input id="img-quality" type="range" class="range" min="1" max="100" value="${this.quality}" ${this.converting ? "disabled" : ""} />
            </div>
          `
              : ""
          }

          <div class="grid-2">
            <div class="field">
              <label for="img-resize-mode" class="label">${esc(t("imgResizeLabel"))}</label>
              <select id="img-resize-mode" class="select" ${this.converting ? "disabled" : ""}>
                <option value="none" ${this.resizeMode === "none" ? "selected" : ""}>${esc(t("imgResizeNone"))}</option>
                <option value="percent" ${this.resizeMode === "percent" ? "selected" : ""}>${esc(t("imgResizePercent"))}</option>
                <option value="pixels" ${this.resizeMode === "pixels" ? "selected" : ""}>${esc(t("imgResizePixels"))}</option>
              </select>
            </div>

            ${
              this.resizeMode === "percent"
                ? `
              <div class="field">
                <label for="img-resize-pct" class="label">${esc(t("imgPercentLabel"))}</label>
                <input id="img-resize-pct" type="number" min="5" max="400" class="input" value="${this.resizePercent}" ${this.converting ? "disabled" : ""} />
              </div>
            `
                : this.resizeMode === "pixels"
                ? `
              <div class="grid-2">
                <div class="field">
                  <label for="img-resize-w" class="label">${esc(t("imgWidthLabel"))}</label>
                  <input id="img-resize-w" type="number" min="1" class="input" placeholder="Auto" value="${esc(this.resizeWidth)}" ${this.converting ? "disabled" : ""} />
                </div>
                <div class="field">
                  <label for="img-resize-h" class="label">${esc(t("imgHeightLabel"))}</label>
                  <input id="img-resize-h" type="number" min="1" class="input" placeholder="Auto" value="${esc(this.resizeHeight)}" ${this.converting ? "disabled" : ""} />
                </div>
              </div>
            `
                : `
              <div class="field">
                <label for="img-outdir" class="label">${esc(t("ytOutputDirLabel"))}</label>
                <div class="row-nowrap">
                  <input id="img-outdir" type="text" class="input" value="${esc(this.effectiveOutputDir)}" readonly />
                  <button type="button" class="btn btn-secondary" data-action="pick-dir" ${this.converting ? "disabled" : ""}>${esc(t("change"))}</button>
                </div>
              </div>
            `
            }
          </div>

          ${
            this.resizeMode !== "none"
              ? `
            <div class="field">
              <label for="img-outdir" class="label">${esc(t("ytOutputDirLabel"))}</label>
              <div class="row-nowrap">
                <input id="img-outdir" type="text" class="input" value="${esc(this.effectiveOutputDir)}" readonly />
                <button type="button" class="btn btn-secondary" data-action="pick-dir" ${this.converting ? "disabled" : ""}>${esc(t("change"))}</button>
              </div>
            </div>
          `
              : ""
          }

          ${
            supportsExif
              ? `
            <label class="checkbox-label">
              <input type="checkbox" id="img-exif" ${this.keepExif ? "checked" : ""} ${this.converting ? "disabled" : ""} />
              <span>${esc(t("imgExifLabel"))}</span>
            </label>
          `
              : ""
          }

          <div class="row">
            <button type="button" class="btn btn-primary" data-action="convert" ${this.files.length === 0 || this.converting ? "disabled" : ""}>
              ${esc(this.converting ? t("imgConvertingBtn") : this.files.length > 0 ? t("imgConvertCountBtn", { count: this.files.length }) : t("imgConvertBtn"))}
            </button>
          </div>

          ${
            this.converting
              ? `
            <div class="stack" style="gap:6px;">
              <div class="progress-track">
                <div class="progress-fill" data-img-fill style="width:${this.progressPct.toFixed(1)}%;"></div>
              </div>
              <div class="mono" data-img-txt style="font-size:12px;color:var(--color-ash);">${esc(this.progressText)}</div>
            </div>
          `
              : ""
          }

          ${
            this.error
              ? `
            <div class="alert alert-error" role="alert">
              <div>
                <p class="label" style="margin:0;">${esc(t("imgErrTitle"))}</p>
                <p class="mono" style="margin:4px 0 0;font-size:12px;color:var(--color-ink);">${esc(this.error)}</p>
              </div>
              <button type="button" class="btn btn-sm btn-ghost" data-action="clear-error">${esc(t("close"))}</button>
            </div>
          `
              : ""
          }
        </section>

        ${
          this.batchResult
            ? `
          <section class="stack">
            <div class="row-between">
              <h2 class="label" style="margin:0;">${esc(t("imgResultHeading", { ok: this.batchResult.items.filter((i) => i.ok).length, total: this.batchResult.items.length }))}</h2>
              <button type="button" class="btn btn-sm btn-primary" data-action="open-out-dir">${esc(t("imgOpenOutputDir"))}</button>
            </div>
            <div class="list-box">
              ${this.batchResult.items
                .map(
                  (item) => `
                <div class="list-item">
                  <div style="min-width:0;flex:1;">
                    <div class="truncate" style="font-weight:600;">${esc(item.ok ? item.outputPath.split(/[\\/]/).pop() ?? item.outputPath : item.inputPath)}</div>
                    <div class="mono" style="font-size:11px;color:${item.ok ? "var(--color-ash)" : "var(--color-stop)"};margin-top:2px;">
                      ${
                        item.ok
                          ? `${formatBytes(item.originalBytes)} -> ${formatBytes(item.outputBytes)}`
                          : esc(item.error ?? t("imgFail"))
                      }
                    </div>
                  </div>
                  <div class="row">
                    <span class="badge ${item.ok ? "badge-ok" : "badge-stop"}">${esc(item.ok ? t("imgOk") : t("imgFail"))}</span>
                    ${
                      item.ok
                        ? `<button type="button" class="btn btn-sm btn-secondary" data-open-item="${esc(item.outputPath)}">${esc(t("imgShow"))}</button>`
                        : ""
                    }
                  </div>
                </div>
              `
                )
                .join("")}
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

    root.querySelectorAll('[data-action="pick-images"]').forEach((el) => {
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        if (!this.converting) void this.pickImages();
      });
    });

    root.querySelector('[data-action="clear-files"]')?.addEventListener("click", () => {
      this.files = [];
      this.batchResult = null;
      this.render();
    });

    root.querySelectorAll<HTMLButtonElement>("[data-rm-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.rmIdx);
        this.files.splice(idx, 1);
        this.render();
      });
    });

    root.querySelectorAll<HTMLButtonElement>("[data-target-fmt]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.targetFormat = btn.dataset.targetFmt as TargetFormat;
        this.render();
      });
    });

    root.querySelectorAll<HTMLButtonElement>("[data-svg-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.svgMode = btn.dataset.svgMode === "bw" ? "bw" : "color";
        this.render();
      });
    });

    root.querySelectorAll<HTMLButtonElement>("[data-pdf-merge]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.pdfMerge = btn.dataset.pdfMerge === "true";
        this.render();
      });
    });

    root.querySelector<HTMLInputElement>("#img-quality")?.addEventListener("input", (e) => {
      this.quality = Number((e.target as HTMLInputElement).value);
      const valEl = root.querySelector<HTMLElement>("[data-quality-val]");
      if (valEl) valEl.textContent = `${this.quality}%`;
    });

    root.querySelector<HTMLSelectElement>("#img-resize-mode")?.addEventListener("change", (e) => {
      this.resizeMode = (e.target as HTMLSelectElement).value as "none" | "pixels" | "percent";
      this.render();
    });
    root.querySelector<HTMLInputElement>("#img-resize-pct")?.addEventListener("input", (e) => {
      this.resizePercent = Number((e.target as HTMLInputElement).value);
    });
    root.querySelector<HTMLInputElement>("#img-resize-w")?.addEventListener("input", (e) => {
      this.resizeWidth = (e.target as HTMLInputElement).value;
    });
    root.querySelector<HTMLInputElement>("#img-resize-h")?.addEventListener("input", (e) => {
      this.resizeHeight = (e.target as HTMLInputElement).value;
    });
    root.querySelector<HTMLInputElement>("#img-exif")?.addEventListener("change", (e) => {
      this.keepExif = (e.target as HTMLInputElement).checked;
    });

    root.querySelector('[data-action="pick-dir"]')?.addEventListener("click", async () => {
      const dir = await open({ directory: true, multiple: false });
      if (typeof dir === "string" && dir) {
        this.outputDirOverride = dir;
        this.render();
      }
    });

    root.querySelector('[data-action="convert"]')?.addEventListener("click", () => {
      void this.startConvert();
    });
    root.querySelector('[data-action="clear-error"]')?.addEventListener("click", () => {
      this.error = null;
      this.render();
    });
    root.querySelector('[data-action="open-out-dir"]')?.addEventListener("click", () => {
      if (this.batchResult) void api.openFolder(this.batchResult.outputDir);
    });
    root.querySelectorAll<HTMLButtonElement>("[data-open-item]").forEach((btn) => {
      btn.addEventListener("click", () => {
        void api.openFolder(btn.dataset.openItem!);
      });
    });
  }
}
