import "./styles.css";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, esc, uid } from "./api";
import { setLanguage, t } from "./i18n";
import type { AppSettings, DependencyStatus, Language, TabId, ThemeMode } from "./types";
import { YoutubeView } from "./views/youtubeView";
import { CompressorView } from "./views/compressorView";
import { ImageView } from "./views/imageView";
import { SettingsView } from "./views/settingsView";

const VIDEO_EXTS = new Set(["mp4", "mkv", "mov", "avi", "webm", "m4v", "flv"]);
const IMAGE_EXTS = new Set([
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
]);

interface ToastItem {
  id: string;
  title: string;
  body: string;
  folderPath?: string;
}

class MediaUtilApp {
  private activeTab: TabId = "youtube";
  private settings: AppSettings = {
    outputDir: "",
    theme: "system",
    notifyOnComplete: true,
    language: "en",
  };
  private deps: DependencyStatus | null = null;
  private dragActive = false;
  private toasts: ToastItem[] = [];

  private ytView: YoutubeView;
  private compView: CompressorView;
  private imgView: ImageView;
  private setView: SettingsView;

  private mainEl: HTMLElement | null = null;

  constructor() {
    setLanguage("en");

    this.ytView = new YoutubeView({
      getOutputDir: () => this.settings.outputDir,
      getDeps: () => this.deps,
      goToSettings: () => this.switchTab("settings"),
      showToast: (title, body, p) => this.showToast(title, body, p),
    });

    this.compView = new CompressorView({
      getOutputDir: () => this.settings.outputDir,
      getDeps: () => this.deps,
      goToSettings: () => this.switchTab("settings"),
      showToast: (title, body, p) => this.showToast(title, body, p),
    });

    this.imgView = new ImageView({
      getOutputDir: () => this.settings.outputDir,
      showToast: (title, body, p) => this.showToast(title, body, p),
    });

    this.setView = new SettingsView({
      getSettings: () => this.settings,
      saveSettings: async (next) => {
        const prevLang = this.settings.language;
        this.settings = next;
        setLanguage(next.language);
        this.applyTheme(next.theme);
        if (prevLang !== next.language) {
          this.renderShell();
          this.mountActiveView();
        } else {
          this.renderShellMeta();
          if (this.activeTab === "settings") this.setView.render();
        }
        try {
          this.settings = await api.updateSettings(next);
        } catch {
          // Preview fallback when running outside Tauri runtime
        }
      },
      getDeps: () => this.deps,
      refreshDeps: async () => {
        await this.loadDependencies();
      },
      showToast: (title, body, p) => this.showToast(title, body, p),
    });
  }

  public async init(): Promise<void> {
    this.renderShell();
    this.mountActiveView();

    const media = window.matchMedia("(prefers-color-scheme: dark)");
    media.addEventListener("change", () => {
      if (this.settings.theme === "system") {
        this.applyTheme("system");
      }
    });

    try {
      const loaded = await api.getSettings();
      this.settings = {
        ...loaded,
        language: loaded.language === "id" ? "id" : "en",
      };
      setLanguage(this.settings.language);
      this.applyTheme(this.settings.theme);
      this.renderShell();
    } catch {
      this.applyTheme("system");
    }

    await this.loadDependencies();
    this.mountActiveView();

    try {
      await api.onYtProgress((p) => this.ytView.onProgress(p));
      await api.onCompressProgress((p) => this.compView.onProgress(p));
      await api.onImageProgress((p) => this.imgView.onProgress(p));
      await api.onToolProgress((p) => this.setView.onToolProgress(p));

      await getCurrentWebview().onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          if (!this.dragActive) {
            this.dragActive = true;
            this.updateDragOverlay();
          }
        } else if (event.payload.type === "leave") {
          this.dragActive = false;
          this.updateDragOverlay();
        } else if (event.payload.type === "drop") {
          this.dragActive = false;
          this.updateDragOverlay();
          void this.handleDroppedFiles(event.payload.paths);
        }
      });
    } catch {
      // Running in browser preview without Tauri runtime
    }
  }

  private async loadDependencies(): Promise<void> {
    try {
      this.deps = await api.checkDependencies();
    } catch {
      this.deps = null;
    }
    this.renderShellMeta();
    this.refreshActiveView();
  }

  private applyTheme(mode: ThemeMode): void {
    const prefersDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
    const dark = mode === "dark" || (mode === "system" && prefersDark);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }

  private cycleTheme(): void {
    const order: ThemeMode[] = ["system", "light", "dark"];
    const idx = order.indexOf(this.settings.theme);
    const nextTheme = order[(idx + 1) % order.length];
    const next = { ...this.settings, theme: nextTheme };
    this.settings = next;
    this.applyTheme(nextTheme);
    this.renderShellMeta();
    if (this.activeTab === "settings") this.setView.render();
    void api.updateSettings(next).catch(() => {});
  }

  private toggleLanguage(): void {
    const nextLang: Language = this.settings.language === "en" ? "id" : "en";
    const next = { ...this.settings, language: nextLang };
    this.settings = next;
    setLanguage(nextLang);
    this.renderShell();
    this.mountActiveView();
    void api.updateSettings(next).catch(() => {});
  }

  private async handleDroppedFiles(paths: string[]): Promise<void> {
    if (!paths || paths.length === 0) return;
    const videoPaths: string[] = [];
    const imagePaths: string[] = [];

    for (const p of paths) {
      const ext = p.split(".").pop()?.toLowerCase() ?? "";
      if (VIDEO_EXTS.has(ext)) videoPaths.push(p);
      else if (IMAGE_EXTS.has(ext)) imagePaths.push(p);
    }

    if (imagePaths.length > 0 && (this.activeTab === "image" || videoPaths.length === 0)) {
      this.switchTab("image");
      await this.imgView.addImagePaths(imagePaths);
    } else if (videoPaths.length > 0) {
      this.switchTab("compress");
      await this.compView.loadVideoPath(videoPaths[0]);
    } else {
      this.showToast(t("unsupportedTitle"), t("unsupportedBody"));
    }
  }

  private switchTab(tab: TabId): void {
    if (this.activeTab === tab) return;
    this.unmountAll();
    this.activeTab = tab;
    this.updateNavActive();
    this.mountActiveView();
  }

  private unmountAll(): void {
    this.ytView.unmount();
    this.compView.unmount();
    this.imgView.unmount();
    this.setView.unmount();
  }

  private mountActiveView(): void {
    if (!this.mainEl) return;
    switch (this.activeTab) {
      case "youtube":
        this.ytView.mount(this.mainEl);
        break;
      case "compress":
        this.compView.mount(this.mainEl);
        break;
      case "image":
        this.imgView.mount(this.mainEl);
        break;
      case "settings":
        this.setView.mount(this.mainEl);
        break;
    }
  }

  private refreshActiveView(): void {
    switch (this.activeTab) {
      case "youtube":
        this.ytView.render();
        break;
      case "compress":
        this.compView.render();
        break;
      case "image":
        this.imgView.render();
        break;
      case "settings":
        this.setView.render();
        break;
    }
  }

  private showToast(title: string, body: string, folderPath?: string): void {
    const id = uid();
    this.toasts.push({ id, title, body, folderPath });
    if (this.toasts.length > 3) this.toasts.shift();
    this.renderToasts();
    window.setTimeout(() => {
      this.toasts = this.toasts.filter((item) => item.id !== id);
      this.renderToasts();
    }, 6500);
  }

  private renderToasts(): void {
    const stack = document.getElementById("toast-stack");
    if (!stack) return;
    stack.innerHTML = this.toasts
      .map(
        (toast) => `
      <div class="toast" role="status">
        <div class="toast-header">
          <span class="label" style="color:var(--color-ok);">${esc(toast.title)}</span>
          <button type="button" class="btn btn-sm btn-ghost" data-dismiss-toast="${toast.id}" aria-label="${esc(t("dismissNotif"))}">X</button>
        </div>
        <div style="font-size:13px;">${esc(toast.body)}</div>
        ${
          toast.folderPath
            ? `<div><button type="button" class="btn btn-sm btn-primary" data-toast-open="${esc(toast.folderPath)}">${esc(t("openFolder"))}</button></div>`
            : ""
        }
      </div>
    `
      )
      .join("");

    stack.querySelectorAll<HTMLButtonElement>("[data-dismiss-toast]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.toasts = this.toasts.filter((item) => item.id !== btn.dataset.dismissToast);
        this.renderToasts();
      });
    });
    stack.querySelectorAll<HTMLButtonElement>("[data-toast-open]").forEach((btn) => {
      btn.addEventListener("click", () => {
        void api.openFolder(btn.dataset.toastOpen!);
      });
    });
  }

  private updateDragOverlay(): void {
    const el = document.getElementById("drag-overlay");
    if (!el) return;
    el.style.display = this.dragActive ? "flex" : "none";
  }

  private updateNavActive(): void {
    document.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.tab === this.activeTab);
    });
  }

  private renderShellMeta(): void {
    const metaEl = document.getElementById("topbar-meta");
    if (!metaEl) return;
    const d = this.deps;
    const themeLabel =
      this.settings.theme === "system"
        ? t("themeAuto")
        : this.settings.theme === "dark"
        ? t("themeDark")
        : t("themeLight");

    metaEl.innerHTML = `
      <button type="button" class="badge ${d?.ytdlp.installed ? "badge-ok" : "badge-stop"}" data-meta-settings title="yt-dlp">
        YT-DLP: ${d ? (d.ytdlp.installed ? t("statusReady") : t("statusMissing")) : "..."}
      </button>
      <button type="button" class="badge ${d?.ffmpeg.installed ? "badge-ok" : "badge-stop"}" data-meta-settings title="FFmpeg">
        FFMPEG: ${d ? (d.ffmpeg.installed ? t("statusReady") : t("statusMissing")) : "..."}
      </button>
      ${
        d && d.gpuEncoders.length > 0
          ? `<span class="badge badge-accent">GPU: ${esc(d.gpuEncoders[0].split("_")[1]?.toUpperCase() ?? "ON")}</span>`
          : ""
      }
      <button type="button" class="btn btn-sm btn-ghost" id="btn-toggle-lang">${esc(t("langToggle"))}</button>
      <button type="button" class="btn btn-sm btn-ghost" id="btn-cycle-theme">${esc(themeLabel)}</button>
    `;

    metaEl.querySelectorAll("[data-meta-settings]").forEach((b) => {
      b.addEventListener("click", () => this.switchTab("settings"));
    });
    metaEl.querySelector("#btn-toggle-lang")?.addEventListener("click", () => {
      this.toggleLanguage();
    });
    metaEl.querySelector("#btn-cycle-theme")?.addEventListener("click", () => {
      this.cycleTheme();
    });
  }

  private renderShell(): void {
    const root = document.getElementById("app")!;
    root.innerHTML = `
      <div class="shell">
        <header class="topbar">
          <div class="brand">
            <span class="brand-mark" aria-hidden="true"></span>
            <span class="display brand-name">MediaUtil</span>
            <span class="badge badge-off">LOCAL</span>
          </div>
          <div id="topbar-meta" class="topbar-meta"></div>
        </header>

        <div class="workspace">
          <aside class="sidebar" aria-label="${esc(t("navAria"))}">
            <nav class="nav-list">
              <button type="button" class="nav-btn ${this.activeTab === "youtube" ? "active" : ""}" data-tab="youtube">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                  <rect x="2" y="5" width="20" height="14" />
                  <polygon points="10,9 16,12 10,15" fill="currentColor" stroke="none" />
                </svg>
                <span>${esc(t("navYoutube"))}</span>
              </button>
              <button type="button" class="nav-btn ${this.activeTab === "compress" ? "active" : ""}" data-tab="compress">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                  <rect x="3" y="4" width="18" height="16" />
                  <path d="M9 12h6M9 9l-3 3 3 3M15 9l3 3-3 3" />
                </svg>
                <span>${esc(t("navCompress"))}</span>
              </button>
              <button type="button" class="nav-btn ${this.activeTab === "image" ? "active" : ""}" data-tab="image">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                  <rect x="3" y="3" width="18" height="18" />
                  <circle cx="8.5" cy="8.5" r="1.5" fill="currentColor" stroke="none" />
                  <polyline points="21,16 15,10 5,21" />
                </svg>
                <span>${esc(t("navImage"))}</span>
              </button>
            </nav>

            <div class="sidebar-footer">
              <button type="button" class="nav-btn ${this.activeTab === "settings" ? "active" : ""}" data-tab="settings">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                  <circle cx="12" cy="12" r="3" />
                  <path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1L7 17M17 7l2.1-2.1" />
                </svg>
                <span>${esc(t("navSettings"))}</span>
              </button>
              <div class="mono" style="font-size:10px;color:var(--color-mute);padding:0 12px;">
                v1.0.0 | Offline-First
              </div>
            </div>
          </aside>

          <main id="main-area" class="main-area"></main>
        </div>

        <div id="drag-overlay" class="drag-overlay" style="display:none;">
          <div class="drag-overlay-box">
            <div class="display" style="font-size:28px;">${esc(t("dragTitle"))}</div>
            <p class="mono" style="margin:8px 0 0;font-size:12px;color:#B4B4BE;">
              ${esc(t("dragSubtitle"))}
            </p>
          </div>
        </div>

        <div id="toast-stack" class="toast-stack" aria-live="polite"></div>
      </div>
    `;

    this.mainEl = document.getElementById("main-area");
    this.renderShellMeta();
    this.renderToasts();

    root.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.switchTab(btn.dataset.tab as TabId);
      });
    });
  }
}

const app = new MediaUtilApp();
void app.init();
