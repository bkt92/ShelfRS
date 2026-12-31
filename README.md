# ShelfRS

Nền tảng tủ sách điện tử **Rust + Svelte 5** (kế thừa từ Calibre-Web & tham khảo Calibre-Web Automated): tương thích drop-in với thư viện Calibre (`metadata.db`), `app.db`, `.key`, mật khẩu Werkzeug (`pbkdf2:sha256` & `scrypt`), hỗ trợ **thư viện cá nhân / dùng chung / tài khoản trẻ em**, **thống kê thư viện & đọc sách**, **OPDS Atom XML**, **Kobo Sync API v1** và **KOReader Sync (không cần plugin ngoài)**.

## Cấu trúc thư mục

```text
/
├── Cargo.toml / Cargo.lock   # Rust workspace (8 crates)
├── crates/
│   ├── shelf-core/              # config, constants, ISO 639-2, title/author sort, i18n, validation
│   ├── shelf-db/                # AppDb (app.db), CalibreDb (metadata.db, FTS, triggers, annotations, LRP)
│   ├── shelf-auth/              # PBKDF2-SHA256, scrypt verify, Basic Auth, Reverse Proxy Auth, Fernet
│   ├── shelf-media/             # đọc 21 định dạng + KFX (boko) + MOBI/AZW cover & CP1252; ghi EPUB/PDF/MP3/FLAC
│   ├── shelf-meta-plugins/      # standalone Rust binary scrapers (amazon, lubimyczytac, scholar)
│   ├── shelf-services/          # hybrid metadata plugins (http_json, http_atom, command), OPF, SMTP/Gmail, LDAP, GDrive
│   ├── shelf-web/               # Axum 0.8 HTTP/HTTPS server, SPA API, OPDS, Kobo, KOSync, SSRF guard, scheduler
│   └── shelf-cli/               # CLI binary `shelfrs`
├── frontend/                 # Svelte 5 + Vite + Tailwind + readest/foliate-js + PDF.js (`/vendor/pdfjs/`)
├── assets/                   # static/, translations/
├── metadata_plugins/         # plugin metadata hot-reload (không phụ thuộc Python)
└── library/                  # thư viện sách Calibre (runtime)
```

## Build & Chạy

```bash
# 1. Build frontend (được embed trực tiếp vào binary Rust)
cd frontend && npm run build && cd ..

# 2. Chạy unit tests
cargo test --offline

# 3. Build binary release
cargo build --offline --release

# 4. Build & cài atomic các Rust metadata scraper plugins (độc lập với binary chính)
./metadata_plugins/build-plugins.sh

# 5. Khởi động server
./target/release/shelfrs -p ./app.db --library ./library -i 0.0.0.0 --port 8083
```

## Tính năng nổi bật
- **Thư viện cá nhân, dùng chung & tài khoản trẻ em**: mỗi người lớn có thư viện riêng (có chế độ Private & Offer sách); tạo thư viện dùng chung (`Kids`, `Comics`, `Work`…); tài khoản trẻ em bắt đầu trống, chỉ thấy thư viện được phép và upload chờ người duyệt.
- **Thống kê thư viện & đọc sách (`/stats`)**: KPI tổng quan, mục tiêu đọc năm, heatmap hoạt động 20 tuần, sức khỏe metadata, phân bố định dạng/ngôn ngữ/đánh giá, sách trùng lặp.
- **KOReader Sync gốc (không cần plugin ngoài)**: mật khẩu riêng theo từng thiết bị (thu hồi từng máy), thanh % tiến độ trên bìa sách, kệ *Send to device* (`/opds/send-to-device`), xuất highlights `.md`/`.csv`.
- **Trình đọc hợp nhất**: `readest/foliate-js` + PDF.js (`/vendor/pdfjs/`) lưu tiến độ & highlight đồng bộ.
- **Đọc & ghi metadata thuần Rust**: đọc 21 định dạng (+ KFX qua `boko`, cover MOBI/AZW & CP1252); ghi metadata trực tiếp vào EPUB/KEPUB, PDF, MP3, FLAC.

## Metadata Plugins (Zero Python, Hot-Reload)
Xem hướng dẫn chi tiết tại [metadata_plugins/README.md](metadata_plugins/README.md).
- Sửa/thêm/tắt các plugin `http_json` (`openlibrary`, `itunes`, `ibdb`, `google_books`, `douban`, `comicvine`) và `http_atom` (`google_atom` port từ Calibre `google.py`) có hiệu lực ngay mà không cần build lại.
- Sửa các scraper HTML (`amazon`, `lubimyczytac`, `scholar`) chỉ cần chạy `./metadata_plugins/build-plugins.sh`, không cần rebuild `shelfrs`.

## Giấy phép (License)
Dự án được phát hành theo giấy phép **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** — xem toàn văn tại [LICENSE](LICENSE).

Một số ý tưởng/thành phần tham khảo từ các dự án mã nguồn mở:
- [Calibre-Web](https://github.com/janeczku/calibre-web) (GPL-3.0)
- [Calibre-Web-Automated (CWA)](https://github.com/crocodilestick/Calibre-Web-Automated) (GPL-3.0)
- [Calibre](https://github.com/kovidgoyal/calibre) (GPL-3.0)
- [readest/foliate-js](https://github.com/readest/foliate-js) (MIT)
- `boko` (crate đọc/convert EPUB/MOBI/AZW3/KFX)
