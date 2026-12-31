# Metadata Source Plugins (Zero Python, Hot-Reloadable)

Hệ thống dùng kiến trúc **Hybrid** lấy cảm hứng từ `calibre/src/calibre/ebooks/metadata/sources/base.py`, **không phụ thuộc Python**:

1. **Declarative plugins (`engine: "http_json"` / `"http_atom"`)** — chạy trực tiếp trong Rust (`shelf-services`), cấu hình URL + mapping hoàn toàn bằng `manifest.json`. Sửa/thêm/tắt **có hiệu lực ngay**, không cần build gì cả:
   - **`google_atom`** *(port từ Calibre `google.py`)* — Google Books Atom XML feed (không cần API key, tránh HTTP 429).
   - **`openlibrary`** — Open Library Search API + cover `cover_i` / `isbn`.
   - **`goodreads`** — Goodreads public autocomplete JSON API (không cần API key, hỗ trợ tốt tiếng Anh, tiếng Việt và ISBN, tự nâng cấp cover gốc từ `._SY75_`, lấy rating và mô tả ngắn).
   - **`itunes`** *(học từ CWA `itunes.py`)* — Apple Books qua iTunes Search API (không cần API key, nâng cấp cover `600x600bb`, tự lọc tag `"Books"` và bỏ HTML; đổi cửa hàng qua `config.country`: `"us"`, `"gb"`, `"vn"`, `"jp"`, `"fr"`…).
   - **`ibdb`** *(học từ CWA `ibdb.py`)* — Internet Book Database (`ibdb.dev/api/search`, không cần API key, có synopsis, publisher, release date và cover `isbndb`).
   - **`google_books`** — Google Books JSON v1 API (dùng API key nếu có).
   - **`douban`** — Douban Book JSON API.
   - **`comicvine`** — ComicVine JSON API (`requires_api_key: true`).
2. **Rust standalone binary plugins (`engine: "command"`)** — dùng cho các nguồn scrape HTML phức tạp, nằm ở crate riêng `crates/shelf-meta-plugins` (không phụ thuộc `shelf-web`/`shelf-db`/`shelf-services`, nên sửa & rebuild scraper **không cần rebuild `shelfrs`**):
   - **`amazon`** (`config.domain`: `"com"`, `"co.uk"`, `"co.jp"`, `"de"`, `"fr"`…)
   - **`scholar`** *(CrossRef REST API)*

*(Lưu ý: Nếu binary `./plugin` của 3 nguồn built-in trên chưa được build, `shelf-services` tự fallback về implementation built-in sẵn có. `engine: "command"` vẫn chấp nhận bất kỳ file thực thi nào giao tiếp JSON qua `stdin`/`stdout`.)*

## Tự nhận khi thêm / bớt nguồn
App gọi `discover_plugins()` đọc lại thư mục plugin **mỗi lần** gọi `GET /api/v1/metadata/providers` và `POST /api/v1/metadata/search`:
- Thêm thư mục plugin mới → tự hiện trong dropdown `MetadataModal` lần mở sau.
- Đặt `"enabled": false` → ẩn khỏi dropdown và ngừng chạy ngay.
- Xóa thư mục plugin → gỡ ngay *(nếu trùng ID built-in sẽ fallback hiện lại bản Rust built-in; muốn ẩn hẳn hãy giữ thư mục và đặt `"enabled": false`)*.

## Build các Rust scraper plugins (độc lập với `shelfrs`)
```bash
./metadata_plugins/build-plugins.sh
```
Script này chỉ chạy `cargo build --offline --release -p shelf-meta-plugins` và thay atomic (`cp` → `mv`) các file `metadata_plugins/{amazon,scholar}/plugin`, **không rebuild `shelfrs`**.

## Thử nhanh một Rust binary plugin
```bash
echo '{"action":"search","query":"Dune","limit":3,"config":{"domain":"com"}}' | ./metadata_plugins/amazon/plugin
```

## Ghi chú nguồn `kovidgoyal/calibre` & `Calibre-Web-Automated`
- **`edelweiss`**: chưa bật tìm kiếm từ khóa vì chính upstream Calibre (`edelweiss.py`) hiện đã vô hiệu hóa với ghi chú *"Currently Edelweiss returns random books for search queries"*.
- **`kobo`** (CWA): trả về HTTP 403 / Cloudflare bot challenge khi gọi bằng HTTP client thường, nên không bật mặc định để tránh kết quả lỗi giả.
- **`hardcover`** (CWA): yêu cầu API token cá nhân + GraphQL `POST` (response `search.results` là chuỗi JSON lồng nhau). Có thể bổ sung thành binary plugin trong `shelf-meta-plugins` nếu người dùng có token Hardcover.
