import { open } from "@tauri-apps/plugin-dialog";
import { api, esc } from "../api";
import { t } from "../i18n";
import type {
  AppSettings,
  DependencyStatus,
  DownloadToolProgress,
  Language,
  ThemeMode,
} from "../types";

export interface SettingsViewHost {
  getSettings: () => AppSettings;
  saveSettings: (next: AppSettings) => Promise<void>;
  getDeps: () => DependencyStatus | null;
  refreshDeps: () => Promise<void>;
  showToast: (title: string, body: string, folderPath?: string) => void;
}

export class SettingsView {
  private host: SettingsViewHost;
  private container: HTMLElement | null = null;

  private updatingTool: "yt-dlp" | "ffmpeg" | null = null;
  private toolPct = 0;
  private toolMsg = "";
  private toolError: string | null = null;

  constructor(host: SettingsViewHost) {
    this.host = host;
  }

  public mount(el: HTMLElement): void {
    this.container = el;
    this.render();
  }

  public unmount(): void {
    this.container = null;
  }

  public onToolProgress(p: DownloadToolProgress): void {
    this.toolPct = p.percent;
    this.toolMsg = p.message;
    if (!this.container) return;
    const fill = this.container.querySelector<HTMLElement>("[data-tool-fill]");
    const msg = this.container.querySelector<HTMLElement>("[data-tool-msg]");
    if (fill) fill.style.width = `${Math.min(100, Math.max(0, p.percent)).toFixed(1)}%`;
    if (msg) msg.textContent = p.message;
  }

  private async runUpdateYtdlp(): Promise<void> {
    if (this.updatingTool) return;
    this.updatingTool = "yt-dlp";
    this.toolPct = 3;
    this.toolMsg = t("setYtdlpStarting");
    this.toolError = null;
    this.render();
    try {
      const st = await api.updateYtdlp();
      await this.host.refreshDeps();
      this.host.showToast(
        t("setYtdlpToastTitle"),
        t("setYtdlpToastBody", { ver: st.version ?? "latest" })
      );
    } catch (err) {
      this.toolError = String(err);
    } finally {
      this.updatingTool = null;
      this.render();
    }
  }

  private async runInstallFfmpeg(): Promise<void> {
    if (this.updatingTool) return;
    this.updatingTool = "ffmpeg";
    this.toolPct = 2;
    this.toolMsg = t("setFfmpegStarting");
    this.toolError = null;
    this.render();
    try {
      await api.installFfmpeg();
      await this.host.refreshDeps();
      this.host.showToast(t("setFfmpegToastTitle"), t("setFfmpegToastBody"));
    } catch (err) {
      this.toolError = String(err);
    } finally {
      this.updatingTool = null;
      this.render();
    }
  }

  public render(): void {
    if (!this.container) return;
    const s = this.host.getSettings();
    const deps = this.host.getDeps();

    this.container.innerHTML = `
      <div class="view-wrap">
        <div class="page-header">
          <div>
            <h1 class="display page-title">${esc(t("setTitleLeft"))} <span class="page-title-highlight">${esc(t("setTitleRight"))}</span></h1>
            <p class="page-subtitle">${esc(t("setSubtitle"))}</p>
          </div>
        </div>

        <section class="panel stack">
          <div class="label">${esc(t("setAppearance"))}</div>

          <div class="grid-2">
            <div class="field">
              <span class="label" style="color:var(--color-ash);">${esc(t("setLangLabel"))}</span>
              <div class="row">
                <button type="button" class="btn-chip ${s.language === "en" ? "active" : ""}" data-lang="en">English (Default)</button>
                <button type="button" class="btn-chip ${s.language === "id" ? "active" : ""}" data-lang="id">Bahasa Indonesia</button>
              </div>
            </div>

            <div class="field">
              <span class="label" style="color:var(--color-ash);">${esc(t("setThemeLabel"))}</span>
              <div class="row">
                ${(["system", "light", "dark"] as ThemeMode[])
                  .map(
                    (mode) => `
                  <button type="button" class="btn-chip ${s.theme === mode ? "active" : ""}" data-theme="${mode}">
                    ${esc(mode === "system" ? t("setThemeSystem") : mode === "light" ? t("setThemeLight") : t("setThemeDark"))}
                  </button>
                `
                  )
                  .join("")}
              </div>
            </div>
          </div>

          <div class="field">
            <label for="set-outdir" class="label" style="color:var(--color-ash);">${esc(t("setOutDirLabel"))}</label>
            <div class="row-nowrap">
              <input id="set-outdir" type="text" class="input" value="${esc(s.outputDir)}" readonly />
              <button type="button" class="btn btn-secondary" data-action="pick-dir">${esc(t("browseFolder"))}</button>
              <button type="button" class="btn btn-ghost" data-action="open-dir">${esc(t("open"))}</button>
            </div>
          </div>

          <label class="checkbox-label">
            <input type="checkbox" id="set-notify" ${s.notifyOnComplete ? "checked" : ""} />
            <span>${esc(t("setNotifyLabel"))}</span>
          </label>
        </section>

        <section class="panel stack">
          <div class="row-between">
            <span class="label">${esc(t("setEnginesHeading"))}</span>
            <button type="button" class="btn btn-sm btn-ghost" data-action="refresh-deps" ${this.updatingTool ? "disabled" : ""}>${esc(t("setRecheck"))}</button>
          </div>

          <div class="list-box">
            <div class="list-item">
              <div style="min-width:0;flex:1;">
                <div class="row">
                  <strong>yt-dlp</strong>
                  <span class="badge ${deps?.ytdlp.installed ? "badge-ok" : "badge-stop"}">${esc(deps?.ytdlp.installed ? t("setInstalled") : t("setNotInstalled"))}</span>
                </div>
                <div class="mono truncate" style="font-size:11px;color:var(--color-ash);margin-top:4px;">
                  ${deps?.ytdlp.installed ? esc(deps.ytdlp.version ?? deps.ytdlp.path ?? "") : esc(t("setYtdlpDesc"))}
                </div>
              </div>
              <button type="button" class="btn btn-sm btn-primary" data-action="update-ytdlp" ${this.updatingTool ? "disabled" : ""}>
                ${esc(this.updatingTool === "yt-dlp" ? t("setDownloading") : deps?.ytdlp.installed ? t("setYtdlpUpdate") : t("setYtdlpInstall"))}
              </button>
            </div>

            <div class="list-item">
              <div style="min-width:0;flex:1;">
                <div class="row">
                  <strong>FFmpeg &amp; FFprobe</strong>
                  <span class="badge ${deps?.ffmpeg.installed && deps?.ffprobe.installed ? "badge-ok" : "badge-stop"}">${esc(deps?.ffmpeg.installed && deps?.ffprobe.installed ? t("setInstalled") : t("setNotInstalled"))}</span>
                </div>
                <div class="mono truncate" style="font-size:11px;color:var(--color-ash);margin-top:4px;">
                  ${
                    deps?.ffmpeg.installed
                      ? esc(deps.ffmpeg.version ?? deps.ffmpeg.path ?? "")
                      : esc(t("setFfmpegDesc"))
                  }
                </div>
                ${
                  deps && deps.gpuEncoders.length > 0
                    ? `<div class="mono" style="font-size:11px;color:var(--color-accent);margin-top:3px;">GPU Encoders: ${esc(deps.gpuEncoders.join(", "))}</div>`
                    : ""
                }
              </div>
              <button type="button" class="btn btn-sm btn-primary" data-action="install-ffmpeg" ${this.updatingTool ? "disabled" : ""}>
                ${esc(this.updatingTool === "ffmpeg" ? t("setDownloading") : deps?.ffmpeg.installed ? t("setFfmpegUpdate") : t("setFfmpegInstall"))}
              </button>
            </div>

            <div class="list-item">
              <div style="min-width:0;flex:1;">
                <div class="row">
                  <strong>${esc(t("setImgEngineName"))}</strong>
                  <span class="badge badge-ok">${esc(t("setBuiltIn"))}</span>
                </div>
                <div class="mono" style="font-size:11px;color:var(--color-ash);margin-top:4px;">
                  ${esc(t("setImgEngineDesc"))}
                </div>
              </div>
            </div>
          </div>

          ${
            this.updatingTool
              ? `
            <div class="stack" style="gap:6px;">
              <div class="progress-track">
                <div class="progress-fill" data-tool-fill style="width:${this.toolPct.toFixed(1)}%;"></div>
              </div>
              <div class="mono" data-tool-msg style="font-size:12px;color:var(--color-ash);">${esc(this.toolMsg)}</div>
            </div>
          `
              : ""
          }

          ${
            this.toolError
              ? `
            <div class="alert alert-error" role="alert">
              <div class="mono" style="font-size:12px;color:var(--color-ink);">${esc(this.toolError)}</div>
              <button type="button" class="btn btn-sm btn-ghost" data-action="clear-err">${esc(t("close"))}</button>
            </div>
          `
              : ""
          }
        </section>

        <section class="panel stack">
          <div class="label">${esc(t("setAboutHeading"))}</div>
          <p style="margin:0;font-size:13px;color:var(--color-ash);">${esc(t("setAboutBody1"))}</p>
          <p style="margin:0;font-size:13px;color:var(--color-ash);">
            <strong>${esc(t("setAboutBody2Label"))}</strong> ${esc(t("setAboutBody2"))}
          </p>
        </section>
      </div>
    `;

    this.bindEvents();
  }

  private bindEvents(): void {
    if (!this.container) return;
    const root = this.container;

    root.querySelectorAll<HTMLButtonElement>("[data-lang]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const language = (btn.dataset.lang === "id" ? "id" : "en") as Language;
        const cur = this.host.getSettings();
        void this.host.saveSettings({ ...cur, language });
      });
    });

    root.querySelectorAll<HTMLButtonElement>("[data-theme]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const theme = btn.dataset.theme as ThemeMode;
        const cur = this.host.getSettings();
        void this.host.saveSettings({ ...cur, theme });
      });
    });

    root.querySelector('[data-action="pick-dir"]')?.addEventListener("click", async () => {
      const dir = await open({ directory: true, multiple: false });
      if (typeof dir === "string" && dir) {
        const cur = this.host.getSettings();
        await this.host.saveSettings({ ...cur, outputDir: dir });
      }
    });

    root.querySelector('[data-action="open-dir"]')?.addEventListener("click", () => {
      void api.openFolder(this.host.getSettings().outputDir);
    });

    root.querySelector<HTMLInputElement>("#set-notify")?.addEventListener("change", (e) => {
      const cur = this.host.getSettings();
      void this.host.saveSettings({
        ...cur,
        notifyOnComplete: (e.target as HTMLInputElement).checked,
      });
    });

    root.querySelector('[data-action="refresh-deps"]')?.addEventListener("click", () => {
      void this.host.refreshDeps();
    });
    root.querySelector('[data-action="update-ytdlp"]')?.addEventListener("click", () => {
      void this.runUpdateYtdlp();
    });
    root.querySelector('[data-action="install-ffmpeg"]')?.addEventListener("click", () => {
      void this.runInstallFfmpeg();
    });
    root.querySelector('[data-action="clear-err"]')?.addEventListener("click", () => {
      this.toolError = null;
      this.render();
    });
  }
}
