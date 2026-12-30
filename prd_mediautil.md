# Product Requirements Document (PRD): MediaUtil

| Informasi Dokumen | Detail |
| :--- | :--- |
| **Nama Produk** | MediaUtil |
| **Platform** | Windows (Windows 10 & Windows 11, 64-bit) |
| **Versi Dokumen** | 1.0 (MVP) |
| **Status** | Draft |

---

## 1. Ringkasan Eksekutif (Executive Summary)
**MediaUtil** adalah aplikasi desktop utilitas *all-in-one* untuk sistem operasi Windows yang dirancang untuk menyederhanakan pengolahan file media sehari-hari. Pengguna sering kali harus membuka berbagai situs web penuh iklan atau menginstal banyak aplikasi terpisah hanya untuk mengunduh video YouTube, mengecilkan ukuran video agar bisa dikirim via chat, atau mengubah format gambar. 

MediaUtil menyelesaikan masalah ini dengan menyediakan tiga modul inti yang cepat, bersih, dan aman dalam satu antarmuka lokal:
1. **YouTube Converter** (Link YouTube ke MP3/MP4).
2. **Video Compressor** (Fokus utama pada *Target File Size*).
3. **Image Converter** (Konversi antar format gambar termasuk ke PDF dan SVG).

---

## 2. Tujuan Produk & Metrik Keberhasilan
### Tujuan Utama
* Memberikan alternatif lokal (offline-first untuk kompresi & konversi) yang lebih aman dan cepat dibandingkan *online converter*.
* Menyediakan akurasi tinggi pada fitur kompresi video berbasis target ukuran file (MB).
* Menawarkan antarmuka pengguna (UI) yang modern, minimalis, dan ramah pengguna (drag-and-drop).

### Metrik Keberhasilan (KPI)
* **Akurasi Kompresi:** Ukuran file hasil kompresi video tidak melebihi batas target yang ditentukan pengguna (margin error $\le 5\%$ di bawah target).
* **Kecepatan Konversi:** Konversi gambar tunggal selesai dalam waktu $< 2$ detik (kecuali *tracing* SVG kompleks).
* **Stabilitas:** Tingkat keberhasilan unduhan dan konversi $> 98\%$ tanpa *crash*.

---

## 3. Target Pengguna
* **Pekerja Kantoran & Pelajar:** Membutuhkan kompresi video cepat untuk dikirim via WhatsApp/Email dan konversi gambar ke PDF untuk tugas/laporan.
* **Content Creator & Desainer:** Membutuhkan pengunduhan referensi audio/video dari YouTube dan konversi format gambar (WebP, PNG, SVG) secara massal (*batch*).
* **Pengguna Umum Windows:** Menginginkan alat utilitas ringan tanpa iklan dan tanpa batas ukuran unggahan (*upload limit*).

---

## 4. Persyaratan Fungsional (Functional Requirements)

### 4.1 Modul 1: YouTube to MP3 / MP4
Memungkinkan pengguna mengunduh konten dari tautan YouTube menjadi file audio atau video lokal.

* **Input:**
  * Kolom *paste* URL YouTube (mendukung format `youtube.com/watch?v=...`, `youtu.be/...`, dan YouTube Shorts).
  * Tombol "Paste & Analyze" otomatis mengambil metadata (Judul, Thumbnail, Durasi).
* **Opsi Output:**
  * **Audio (MP3):** Pilihan bitrate (128 kbps, 192 kbps, 320 kbps).
  * **Video (MP4):** Pilihan resolusi yang tersedia (360p, 480p, 720p, 1080p, 1440p/4K jika tersedia).
* **Fitur Pendukung:**
  * Pemilihan folder tujuan (*output directory*).
  * Indikator progres unduhan (persentase, kecepatan unduh, estimasi waktu sisa).
  * Opsi *Download Queue* (antrean beberapa link sekaligus).

### 4.2 Modul 2: Video Compressor (Target File Size)
Memungkinkan pengguna memperkecil ukuran file video dengan prioritas utama mencapai ukuran file tertentu.

* **Input:**
  * *Drag-and-drop* atau *file picker* untuk format video umum (MP4, MKV, MOV, AVI, WebM).
  * Menampilkan informasi video asli (Resolusi, Durasi, Ukuran File Asli).
* **Pengaturan Target Ukuran (Fitur Utama):**
  * Input manual target ukuran dalam **MB** (contoh: `8 MB`, `15 MB`, `50 MB`).
  * **Preset Cepat:**
    * *Discord Free* (10 MB)
    * *WhatsApp* (16 MB)
    * *Email Attachment* (25 MB)
    * *Discord Nitro / Custom* (50 MB / 100 MB)
* **Opsi Lanjutan (Opsional/Collapsible):**
  * *Auto-downscale resolution* (menurunkan resolusi otomatis ke 720p/480p jika bitrate terlalu rendah agar video tidak pecah parah).
  * Pilihan Codec (H.264 untuk kompatibilitas maksimal, H.265/HEVC untuk efisiensi ukuran lebih baik).
  * *Hardware Acceleration* (NVENC / QuickSync / AMF) jika didukung GPU pengguna.
* **Mekanisme:** Menggunakan perhitungan *2-Pass Encoding* untuk memastikan bitrate audio + video menghasilkan ukuran file akhir yang sangat mendekati (dan tidak melebihi) target MB.
* **Output:** Menampilkan perbandingan ukuran *Before vs After* beserta persentase penghematan.

### 4.3 Modul 3: Image Format Converter
Memungkinkan konversi satu atau banyak gambar (*batch conversion*) ke berbagai format target.

* **Format Input yang Didukung:** PNG, JPG/JPEG, WebP, BMP, TIFF, GIF (frame pertama), ICO, HEIC, SVG.
* **Format Output yang Didukung:**
  * **Raster:** `PNG`, `JPG`, `JPEG`, `WebP`.
  * **Dokumen:** `PDF` (mendukung opsi *1 gambar = 1 PDF* atau *Gabungkan semua gambar menjadi 1 file PDF*).
  * **Vektor:** `SVG` (menggunakan algoritma *image tracing* / vektorisasi untuk mengubah gambar raster menjadi vektor, dengan opsi preset warna/hitam-putih).
* **Pengaturan Tambahan:**
  * Slider kualitas (1–100%) untuk format *lossy* (JPG, JPEG, WebP).
  * Opsi *Resize* (ubah dimensi piksel atau persentase) secara opsional.
  * Opsi pertahankan/hapus metadata EXIF.

### 4.4 Fitur Umum Aplikasi
* **Sidebar Navigasi:** Berpindah dengan mudah antar 3 modul utama + menu Pengaturan (*Settings*).
* **Theme:** Mendukung *Dark Mode* dan *Light Mode* (mengikuti tema Windows secara default).
* **Dependency Updater:** Tombol khusus di pengaturan untuk memperbarui *core engine* (terutama `yt-dlp`) secara otomatis agar fitur unduh YouTube tetap berfungsi saat YouTube mengubah algoritmanya.
* **Notifikasi:** Notifikasi toast Windows saat proses selesai, dengan tombol pintas "Open Folder".

---

## 5. Persyaratan Non-Fungsional (Non-Functional Requirements)
* **Performa:** Aplikasi harus ringan saat *idle* (penggunaan RAM $< 150\text{ MB}$). Proses *encoding* berjalan di *background thread* agar UI tidak membeku (*not responding*).
* **Desain UI/UX:** Mengikuti estetika modern Windows 11 (*Fluent Design*), bersih, bebas iklan, dan mendukung *drag-and-drop* di seluruh area kerja.
* **Privasi & Keamanan:** Semua pemrosesan video dan gambar dilakukan 100% secara lokal di komputer pengguna. Tidak ada file pengguna yang diunggah ke server eksternal.
* **Penanganan Error:** Pesan error yang mudah dipahami manusia (misal: *"Koneksi terputus"*, *"Video bersifat pribadi/terbatas"*, *"Target ukuran terlalu kecil untuk durasi video ini"*).

---

## 6. Rekomendasi Arsitektur & Tech Stack
Untuk membangun aplikasi Windows yang cepat dan mudah dikelola, berikut adalah rekomendasi *stack*:

* **Core Engines (CLI Bundled):**
  * **YouTube Downloader:** `yt-dlp` (standar industri yang paling aktif diperbarui).
  * **Video Processing & Compression:** `FFmpeg` (untuk *2-pass encoding*, *muxing* audio/video, dan akselerasi GPU).
  * **Image Conversion:** `ImageMagick` atau library native (`Pillow` / `Sharp` / `ImageSharp`).
  * **Raster to SVG Tracing:** `VTracer` (berbasis Rust, sangat cepat dan mendukung warna) atau `Potrace` (untuk hitam-putih).
* **Desktop Framework (Pilih salah satu):**
  * **Opsi A (Modern & Ringan):** **Tauri** (Frontend: React/Vue/Svelte + Backend: Rust) — ukuran installer sangat kecil dan performa tinggi.
  * **Opsi B (Native Windows):** **C# / .NET 8 (WinUI 3 atau WPF)** — integrasi paling mulus dengan ekosistem Windows.
  * **Opsi C (Pengembangan Cepat):** **Python (PySide6 / PyQt6)** atau **Electron**.

---

## 7. Risiko & Batasan (Risks & Constraints)
1. **Perubahan Sistem YouTube:** YouTube sering memperbarui sistem enkripsi/throttling mereka. *Mitigasi:* Menyediakan fitur *auto-update* untuk binary `yt-dlp` di dalam aplikasi.
2. **Kualitas Konversi Raster ke SVG:** Mengubah foto kompleks (seperti foto pemandangan) menjadi SVG dapat menghasilkan file yang sangat besar atau kurang akurat. *Mitigasi:* Memberikan informasi/peringatan singkat di UI bahwa konversi SVG paling optimal untuk logo, ikon, dan ilustrasi.
3. **Ukuran Installer:** Menyertakan `FFmpeg` akan menambah ukuran aplikasi sekitar 50–80 MB. *Mitigasi:* Gunakan *build* FFmpeg yang esensial atau unduh *binary* saat instalasi pertama kali.
4. **Hak Cipta:** Menyertakan *disclaimer* di menu "About" bahwa pengguna bertanggung jawab penuh atas hak cipta konten yang diunduh dari YouTube.

---

## 8. Roadmap Pengembangan

### Fase 1: MVP (Minimum Viable Product)
* UI dasar dengan 3 tab utama (YouTube, Video Compressor, Image Converter).
* Integrasi `yt-dlp` untuk unduh single link MP3/MP4.
* Integrasi `FFmpeg` untuk kompresi video berbasis *Target File Size* (2-pass).
* Konversi gambar dasar (PNG, JPG, JPEG, WebP, PDF, SVG).

### Fase 2: Peningkatan & Optimasi (Post-MVP)
* Dukungan unduh *YouTube Playlist* dan *Batch URL*.
* Fitur *Auto-update* untuk aplikasi dan `yt-dlp`.
* Dukungan *Hardware Acceleration* (GPU) untuk kompresi video lebih cepat.
* Integrasi *Windows Context Menu* (klik kanan file di File Explorer $\rightarrow$ *"Compress with MediaUtil"* atau *"Convert with MediaUtil"*).