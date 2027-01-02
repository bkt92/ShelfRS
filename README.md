# ShelfRS

**Enhanced Ebook Management With Calibre Database in Rust**

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-9a3412.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-1.0.1-b45309.svg)](https://github.com/bkt92/ShelfRS/releases)
[![GitHub Pages](https://img.shields.io/badge/docs-GitHub%20Pages-7c2d12.svg)](https://bkt92.github.io/ShelfRS/)
[![Built with Rust & Svelte 5](https://img.shields.io/badge/stack-Rust%20%2B%20Svelte%205-2c261f.svg)](#architecture)

**ShelfRS** is a fast, single-binary ebook library server written in **Rust (Axum 0.8)** with an embedded **Svelte 5 + Tailwind v4** web interface. Inspired by Calibre-Web and Calibre-Web Automated, it is drop-in compatible with existing **Calibre (`metadata.db`)** libraries while shipping modern multi-user libraries, full-text search, a built-in reader, native KOReader/Kobo/OPDS sync, SSO (OIDC/Authelia & LDAP), and hot-reloadable metadata plugins — **with zero Python runtime required**.

---

## Highlights

- **Single Binary & Zero Python**: Frontend assets are compiled and embedded directly into the `shelfrs` binary. Fast startup, low memory usage (~20 MB idle RSS).
- **Drop-in Calibre `metadata.db` Compatibility**: Reads and writes Calibre libraries directly, supports full-text search (FTS5), custom columns, OPF sidecars, format conversion (`boko` built-in + optional Calibre `ebook-convert` / `kepubify`), and 21+ ebook/audio formats.
- **Warm Literary UI & E-Ink Mode**: Responsive parchment/espresso/terracotta palette with **Light / Dark / Follow System** themes, **E-Ink** high-contrast mode, a compact icon toolbar, and a **Simple Theme** (`/basic`) fallback for low-power devices.
- **Personal, Shared & Children's Libraries**:
  - Enable Personal Libraries so users open directly into **My Library** while still searching across all permitted books (or scoping search per library).
  - Create shared libraries (e.g., *Family*, *Kids*, *Comics*, *Work*) with admin-managed assignments.
  - Child accounts start empty, see only approved shared libraries, and hold uploads for adult review.
- **Multi-Select Facet Filters**: Searchable multi-select dropdowns for **Authors**, **Categories / Tags**, **Series**, **Publishers**, and **Languages**, plus Format pills, Rating filters, collapsible Metadata Completeness checks, and Date/File Size ranges.
- **Full Admin Workspace (`/admin`)**:
  - **Catalog & Tags (`/admin/taxonomy`)**: Create, rename (auto-merge on conflict), delete (automatically unlinks from all books), and assign/remove books across Authors, Tags, Series, Publishers, Languages, and Ratings.
  - **Metadata & Plugins (`/admin/metadata`)**: Manage API keys (Fernet-encrypted), default provider, editable fallback chain, and live test search.
  - **Reader Assets (`/admin/reader`)**: Multi-file drag-and-drop upload with byte progress for **custom fonts** (automatic family grouping for `Regular`, `Bold`, `Italic`, `BoldItalic`, `VariableFont`), paper backgrounds, and dictionaries (`.mdx`/`.bgl`/`.json`).
  - **Performance & FTS (`/admin/perf`)**: Network-share/SMB tuning, local SSD cover caching, and SQLite FTS5 indexing.
  - **About & Stats (`/admin/stats`)**: Library KPIs, metadata health, duplicate detection, format/language distribution, and reading activity.
- **Dedicated Profile Page (`/me`)**: Personal reading stats, shelves, library privacy toggle, theme & books-per-page overrides, SSO linking, Kobo token management, OPDS URL, and **native KOReader Sync** credentials.
- **Unified In-Browser Reader**: Powered by `readest/foliate-js` + PDF.js with auto-hide/pin/hide chrome, separated click-edge vs. arrow page turns, custom grouped font families (real bold/italic weights), highlights, annotations, TTS, and cross-device reading progress.
- **Security & SSO**: Local accounts (`pbkdf2:sha256` & `scrypt` verification), **Custom OAuth2 / OIDC** (Authelia, Authentik, Keycloak, etc. with PKCE S256 & group mapping), **LDAP / Active Directory** (Plain & LDAPS), and **Reverse Proxy Header Auth**.
- **Device & Protocol Sync**: **OPDS Atom XML** (`/opds/`), **Kobo Sync API v1**, **KOReader Sync** (no external plugin needed, per-device revocable passwords), and SMTP / Gmail OAuth2 **Send to eReader**.

---

## Metadata Plugins (Zero Python, Hot-Reloadable)

Declarative manifests in `metadata_plugins/` are picked up immediately without restarting `shelfrs`. Standalone Rust scraper binaries are compiled independently via `./metadata_plugins/build-plugins.sh`.

| Provider ID | Engine | API Key | Included in `All` | Notes |
|---|---|---|---|---|
| `google_atom` | `http_atom` | No | Yes | Google Books Atom feed (avoids v1 anonymous 429 quota limits) |
| `openlibrary` | `http_json` | No | Yes | Open Library Search API + covers |
| `goodreads` | `http_json` | No | Yes | Public autocomplete JSON, EN/VI/ISBN, upgraded covers & ratings |
| `itunes` | `http_json` | No | Yes | Apple Books / iTunes Search API (600px covers, store country configurable) |
| `ibdb` | `http_json` | No | Yes | Internet Book Database API (synopsis, publisher, ISBNdb covers) |
| `amazon` | `command` | No | No | Standalone Rust scraper with parallel `/dp/{ASIN}` enrichment (title, authors, full-res cover, description, tags, publisher, language, rating) |
| `douban` | `http_json` | No | No | Douban public suggest JSON (Chinese & international books, large covers) |
| `scholar` | `command` | No | No | Academic books & papers via CrossRef REST API |
| `google_books` | `http_json` | **Required** | No | Google Books JSON v1 API (locked until a key is entered) |
| `comicvine` | `http_json` | **Required** | No | ComicVine API (locked until a key is entered) |

> Providers marked **Required** cannot be enabled or added to the fallback chain until an API key is configured in **Admin → Metadata & Plugins**.

See [metadata_plugins/README.md](metadata_plugins/README.md) for manifest documentation and plugin authoring.

---

## Architecture

```text
ShelfRS/
├── Cargo.toml / Cargo.lock      # Rust workspace (8 crates)
├── crates/
│   ├── shelf-core/              # Config, constants, ISO 639-2, sort helpers, i18n, validation
│   ├── shelf-db/                # AppDb (app.db), CalibreDb (metadata.db, taxonomy CRUD, FTS5)
│   ├── shelf-auth/              # PBKDF2-SHA256, scrypt verify, Basic/Proxy Auth, Fernet crypto
│   ├── shelf-media/             # 21+ format reader, KFX (boko), EPUB/PDF/MP3/FLAC writer, dicts
│   ├── shelf-meta-plugins/      # Standalone Rust scraper binaries (amazon, scholar)
│   ├── shelf-services/          # Hybrid metadata plugins, OIDC, LDAP, SMTP/Gmail, OPF, GDrive
│   ├── shelf-web/               # Axum 0.8 HTTP/HTTPS server, SPA API, OPDS, Kobo, KOSync, CSRF
│   └── shelf-cli/               # `shelfrs` CLI binary
├── frontend/                    # Svelte 5 + Vite + Tailwind v4 + foliate-js + PDF.js
├── assets/                      # Static assets & i18n translation catalogs
├── metadata_plugins/            # Hot-reloadable declarative manifests & compiled scrapers
├── docs/                        # GitHub Pages static site (https://bkt92.github.io/ShelfRS/)
└── .github/workflows/           # GitHub Pages & Release automation
```

---

## Deployment Guide

### Option 1: Prebuilt Release Binary (Recommended)

Download the latest archive from **[GitHub Releases](https://github.com/bkt92/ShelfRS/releases)** (for example `shelfrs-v1.0.1-x86_64-unknown-linux-gnu.tar.gz`).

**Install required runtime libraries:**

The release binary dynamically loads SQLite3 (`libsqlite3.so.0`) and links against OpenSSL 3, zlib, and zstd.

```bash
# Debian / Ubuntu
sudo apt-get update && sudo apt-get install -y \
  ca-certificates libsqlite3-0 libssl3 zlib1g libzstd1

# Fedora / RHEL / Rocky
sudo dnf install -y ca-certificates sqlite-libs openssl-libs zlib zstd

# Arch Linux
sudo pacman -S --needed ca-certificates sqlite openssl zlib zstd
```

> **Optional tools:** Install `calibre` (for `ebook-convert` / `calibredb` conversion and metadata embedding), `kepubify`, or `unrar` if you need those external integrations. ShelfRS auto-detects them in `/opt/calibre`, `/usr/local/bin`, and `/usr/bin`.
>
> **Compatibility note:** Release archives are built with the default `x86_64` baseline (no AVX/AVX2 required, so low-power CPUs such as Intel Pentium Silver J5005 are supported). If your OS ships an older `glibc` than the `ubuntu-latest` GitHub runner (e.g., Debian 11 / Ubuntu 20.04), use the Docker image below instead.

```bash
# 1. Extract release archive
mkdir -p /opt/shelfrs && cd /opt/shelfrs
tar -xzf shelfrs-v1.0.1-x86_64-unknown-linux-gnu.tar.gz
chmod +x shelfrs metadata_plugins/*/plugin

# 2. Run ShelfRS pointing at your Calibre library folder
./shelfrs \
  -p ./data/app.db \
  --library /path/to/calibre-library \
  -i 0.0.0.0 \
  --port 8083
```

Open `http://<server-ip>:8083` in your browser.

- **Default admin credentials** (on a fresh `app.db`): `admin` / `admin123` — **change immediately** after first login (or reset via `./shelfrs -p ./data/app.db -s admin:NewStrongPassword`).
- Keep `metadata_plugins/` beside the `shelfrs` binary (or set `CW_METADATA_PLUGINS_DIR=/path/to/metadata_plugins`).

### Option 2: Docker & Docker Compose (Prebuilt GHCR Image)

Prebuilt images are published automatically to `ghcr.io/bkt92/shelfrs`:

| Tag | Variant | Contents |
|---|---|---|
| `:latest`, `:1.0.1` | Standard (lightweight) | `debian:bookworm-slim` + ShelfRS + metadata plugins |
| `:calibre`, `:1.0.1-calibre` | Calibre-bundled | Same as standard + Debian `calibre` (`ebook-convert`, `calibredb`) |

> To build locally: `docker build -t shelfrs:local .` (lightweight) or `docker build --target runtime-calibre -t shelfrs:calibre .` (with Calibre).

**Quick start with Docker Compose** (create `docker-compose.yml` or edit the bundled [docker-compose.yml](docker-compose.yml)):

```yaml
services:
  shelfrs:
    image: ghcr.io/bkt92/shelfrs:latest
    container_name: shelfrs
    restart: unless-stopped
    ports:
      # Bind to localhost behind Caddy/Nginx/Traefik in production:
      - "127.0.0.1:8083:8083"
    environment:
      # Optional: strong persistent secret (openssl rand -hex 32)
      # SECRET_KEY: "change-me-to-a-64-char-hex-string"
      RUST_LOG: "info"
    volumes:
      - ./data:/data
      - /path/to/calibre-library:/library
    healthcheck:
      test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8083/health"]
      interval: 30s
      timeout: 5s
      retries: 3
```

Pull the prebuilt image and start (or update later):

```bash
docker compose pull && docker compose up -d
```

**Or run directly with `docker run`:**

```bash
docker pull ghcr.io/bkt92/shelfrs:latest
docker run -d \
  --name shelfrs \
  --restart unless-stopped \
  -p 127.0.0.1:8083:8083 \
  -v $(pwd)/data:/data \
  -v /path/to/calibre-library:/library \
  ghcr.io/bkt92/shelfrs:latest
```

### Option 3: Build from Source

**Requirements:**
- Rust stable toolchain (`1.80+`)
- Node.js `20+` and `npm`
- SQLite3 runtime library (`libsqlite3-0` on Debian/Ubuntu) and OpenSSL dev headers (`libssl-dev`, `pkg-config`)

```bash
git clone https://github.com/bkt92/ShelfRS.git
cd ShelfRS

# 1. Build frontend SPA (embedded into the Rust binary)
cd frontend && npm ci && npm run build && cd ..

# 2. (Optional) Run unit tests
cargo test

# 3. Build release binary
cargo build --release --bin shelfrs

# 4. Build standalone metadata scraper plugins (amazon, scholar)
./metadata_plugins/build-plugins.sh

# 5. Start server
./target/release/shelfrs -p ./app.db --library /path/to/calibre-library -i 0.0.0.0 --port 8083
```

### Option 4: systemd Service (Linux Production)

Create `/etc/systemd/system/shelfrs.service`:

```ini
[Unit]
Description=ShelfRS Ebook Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=shelfrs
Group=shelfrs
WorkingDirectory=/opt/shelfrs
Environment="RUST_LOG=info"
Environment="CW_METADATA_PLUGINS_DIR=/opt/shelfrs/metadata_plugins"
ExecStart=/opt/shelfrs/shelfrs -p /opt/shelfrs/data/app.db --library /srv/books -i 127.0.0.1 --port 8083
Restart=on-failure
RestartSec=5

[Install]
WantedBy=multi-user.target
```

```bash
sudo useradd --system --home /opt/shelfrs --shell /usr/sbin/nologin shelfrs
sudo mkdir -p /opt/shelfrs/data
sudo chown -R shelfrs:shelfrs /opt/shelfrs
sudo systemctl daemon-reload
sudo systemctl enable --now shelfrs
sudo systemctl status shelfrs
```

### Option 5: Reverse Proxy (Caddy / Nginx)

#### Caddy
```caddy
books.example.com {
    reverse_proxy 127.0.0.1:8083
}
```

#### Nginx
```nginx
server {
    listen 443 ssl http2;
    server_name books.example.com;

    client_max_body_size 300M;

    location / {
        proxy_pass http://127.0.0.1:8083;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-Host $host;
        proxy_read_timeout 120s;
    }
}
```

> **Tip:** `X-Forwarded-Proto` and `X-Forwarded-Host` are used automatically to build correct OAuth2/OIDC callback URLs (`/auth/oidc/callback`). Increase `client_max_body_size` when uploading large ebooks, fonts, or dictionaries.

### Option 6: Native HTTPS (Without a Reverse Proxy)

```bash
./shelfrs \
  -p ./data/app.db \
  --library /srv/books \
  -i 0.0.0.0 --port 8443 \
  -c /etc/letsencrypt/live/books.example.com/fullchain.pem \
  -k /etc/letsencrypt/live/books.example.com/privkey.pem
```

---

## CLI Reference

| Flag | Description |
|---|---|
| `-p, --settings <PATH>` | Path to `app.db` (default: `./app.db`) |
| `--library <PATH>` | Path to Calibre library directory containing `metadata.db` |
| `-i, --ip <ADDR>` | Bind IP address (default: `127.0.0.1`; use `0.0.0.0` for LAN/proxy) |
| `--port <PORT>` | Listen port override (default: `8083`) |
| `-c, --certfile <PATH>` | TLS certificate PEM (must be paired with `-k`) |
| `-k, --keyfile <PATH>` | TLS private key PEM (must be paired with `-c`) |
| `-o, --logfile <PATH>` | Application log file path |
| `-s, --set-password <USER:PASS>` | Reset a user's password and exit |
| `-g, --gdrive <PATH>` | Path to Google Drive sync database |
| `-l, --allow-localhost` | Allow fetching covers from localhost URLs |
| `-r, --reconnect` | Enable public `/reconnect` endpoint |

**Environment variables:**
- `CW_METADATA_PLUGINS_DIR` — Custom path to `metadata_plugins/`
- `RUST_LOG` — Log level filter (`info`, `debug`, `warn`, `tower_http=debug`, etc.)

---

## Post-Deploy Configuration

1. **Change Admin Password**: Open **Profile (`/me`) → Security & SSO** or run `./shelfrs -p ./data/app.db -s admin:<password>`.
2. **Verify Library Path**: Check **Admin → Database** if you want to switch or reconnect `metadata.db`.
3. **Configure Personal Libraries (Optional)**: Open **Admin → Libraries** to enable personal libraries, create shared libraries, and configure child accounts & approvers.
4. **Configure Metadata Providers**: Open **Admin → Metadata & Plugins** to pick your default provider, adjust the fallback chain, and optionally enter API keys for `google_books` or `comicvine`.
5. **SSO / Auth (Optional)**: Open **Admin → Security & Auth** for:
   - **OAuth2 / OIDC** (Authelia, Authentik, Keycloak — includes a ready-to-copy Authelia YAML snippet)
   - **LDAP / Active Directory** (Plain or LDAPS with live *Save & Test Bind*)
   - **Reverse Proxy Header Auth** (`Remote-User`, `X-Forwarded-User`, `X-authentik-username`)
6. **Upload Reader Assets (Optional)**: Open **Admin → Reader Assets** to drag-and-drop custom fonts (auto-grouped by family), backgrounds, and dictionaries.
7. **Index Full-Text Search (Optional)**: Open **Admin → Performance & FTS** to enable local cover caching and build the FTS5 index.

---

## Production Hardening Checklist

- **Docker Compose**: Run with the bundled [Dockerfile](Dockerfile) and [docker-compose.yml](docker-compose.yml) (non-root user, `/health` healthcheck, bound to `127.0.0.1:8083`).
- **Firewall the backend port**: When running behind Caddy, Nginx, Traefik, or Cloudflare Tunnel, block direct external access to port `8083` so clients cannot bypass the proxy or spoof `X-Forwarded-For` / `CF-Connecting-IP`.
- **Set `Public URL`**: Configure **Admin → Server & Binaries → Public URL** (`https://books.example.com`) so OPDS, Kobo, KOReader/Readest Sync, and OAuth/Gmail callbacks always emit the public HTTPS origin.
- **Enable IP Ban & Cloudflare Trust**: Verify **Admin → Security & Auth → IP Ban** displays your real client IP. Add your proxy IPs/CIDRs (and click **+ Add Cloudflare IP Ranges** if behind Cloudflare).
- **Persist `SECRET_KEY` and `.key`**: Keep `data/.key` backed up alongside `app.db`, or set a stable `SECRET_KEY` environment variable.
- **Change default password immediately**: Replace the default `admin` / `admin123` account password on first launch (ShelfRS logs a warning and displays an Admin Overview banner until changed).

---

## Backups & Upgrades

Back up these files/directories:
- `data/app.db` — for safe **online backup** while running in WAL mode:
  ```bash
  sqlite3 data/app.db "VACUUM INTO '/backups/app-$(date +%F).db';"
  ```
- `data/.key` (**critical**: decrypts saved SMTP, OIDC, LDAP, and metadata API keys)
- `reader_assets/` (uploaded custom fonts, backgrounds, dictionaries, cover cache, FTS index)
- Your Calibre library directory (`metadata.db` + book folders)

To upgrade: stop `shelfrs`, replace the `shelfrs` binary and `metadata_plugins/` directory (keeping `data/` and `reader_assets/` intact), then start `shelfrs` again. Database schema migrations run automatically on startup.

---

## License & Credits

ShelfRS is licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See [LICENSE](LICENSE).

Inspired by and grateful to:
- [Calibre-Web](https://github.com/janeczku/calibre-web) (GPL-3.0)
- [Calibre-Web-Automated](https://github.com/crocodilestick/Calibre-Web-Automated) (GPL-3.0)
- [Calibre](https://github.com/kovidgoyal/calibre) (GPL-3.0)
- [readest/foliate-js](https://github.com/readest/foliate-js) (MIT)
- `boko` (EPUB/MOBI/AZW3/KFX reader & converter crate)
