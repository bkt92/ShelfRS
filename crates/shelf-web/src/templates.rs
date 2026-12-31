use chrono::Utc;

use shelf_core::escape::escape_xml;
use shelf_core::{constants, mime::mime_for_extension, string_helper::shorten_title, AppConfig, Pagination};
use shelf_db::{Book, LetterItem, NamedItem, Shelf, User};

/// Item representing a navigation entry inside an OPDS Atom feed.
pub struct OpdsNavEntry {
    pub title: String,
    pub href: String,
    pub summary: Option<String>,
}

pub fn atom_now() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// Render `cps/templates/osd.xml` (OpenSearch Description).
pub fn render_osd_xml(instance: &str, lang: &str) -> String {
    let inst = escape_xml(instance);
    let l = escape_xml(lang);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
   <LongName>{inst}</LongName>
   <ShortName>{inst}</ShortName>
   <Description>Calibre-Web eBook Catalog</Description>
   <Developer>Janeczku</Developer>
   <Contact>https://github.com/janeczku/calibre-web</Contact>
   <Url type="text/html" template="/opds/search/{{searchTerms}}"/>
   <Url type="application/atom+xml" template="/opds/search?query={{searchTerms}}"/>
   <SyndicationRight>open</SyndicationRight>
   <Language>{l}</Language>
   <OutputEncoding>UTF-8</OutputEncoding>
   <InputEncoding>UTF-8</InputEncoding>
</OpenSearchDescription>"#
    )
}

/// Render `cps/templates/index.xml` (OPDS root navigation feed).
pub fn render_opds_index(instance: &str, user: &User) -> String {
    let now = atom_now();
    let inst = escape_xml(instance);
    let vis = |flag: i64| flag == constants::SIDEBAR_RECENT || constants::has_flag(user.sidebar_view, flag);

    let mut entries = Vec::new();
    entries.push(nav_entry("Alphabetical Books", "/opds/books", "Books sorted alphabetically", &now));
    if vis(constants::SIDEBAR_HOT) {
        entries.push(nav_entry("Hot Books", "/opds/hot", "Popular publications from this catalog based on Downloads.", &now));
    }
    if vis(constants::SIDEBAR_BEST_RATED) {
        entries.push(nav_entry("Top Rated Books", "/opds/rated", "Popular publications from this catalog based on Rating.", &now));
    }
    if vis(constants::SIDEBAR_RECENT) {
        entries.push(nav_entry("Recently added Books", "/opds/new", "The latest Books", &now));
    }
    if vis(constants::SIDEBAR_RANDOM) {
        entries.push(nav_entry("Random Books", "/opds/discover", "Show Random Books", &now));
    }
    if vis(constants::SIDEBAR_READ_AND_UNREAD) && !user.is_anonymous() {
        entries.push(nav_entry("Read Books", "/opds/readbooks", "Read Books", &now));
        entries.push(nav_entry("Unread Books", "/opds/unreadbooks", "Unread Books", &now));
    }
    if vis(constants::SIDEBAR_AUTHOR) {
        entries.push(nav_entry("Authors", "/opds/author", "Books ordered by Author", &now));
    }
    if vis(constants::SIDEBAR_PUBLISHER) {
        entries.push(nav_entry("Publishers", "/opds/publisher", "Books ordered by publisher", &now));
    }
    if vis(constants::SIDEBAR_CATEGORY) {
        entries.push(nav_entry("Categories", "/opds/category", "Books ordered by category", &now));
    }
    if vis(constants::SIDEBAR_SERIES) {
        entries.push(nav_entry("Series", "/opds/series", "Books ordered by series", &now));
    }
    if vis(constants::SIDEBAR_LANGUAGE) {
        entries.push(nav_entry("Languages", "/opds/language", "Books ordered by Languages", &now));
    }
    if vis(constants::SIDEBAR_RATING) {
        entries.push(nav_entry("Ratings", "/opds/ratings", "Books ordered by rating", &now));
    }
    if vis(constants::SIDEBAR_FORMAT) {
        entries.push(nav_entry("Formats", "/opds/formats", "Books ordered by format", &now));
    }
    entries.push(nav_entry("Shelves", "/opds/shelfindex", "Books organized in shelves", &now));

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <icon>/static/favicon.ico</icon>
  <id>urn:uuid:2853dacf-ed79-42f5-8e8a-a7bb3d1ae6a2</id>
  <updated>{now}</updated>
  <link rel="self" href="/opds/" type="application/atom+xml;profile=opds-catalog;kind=navigation"/>
  <link rel="start" title="Start" href="/opds/" type="application/atom+xml;profile=opds-catalog;kind=navigation"/>
  <link rel="search" href="/opds/osd" type="application/opensearchdescription+xml"/>
  <link type="application/atom+xml" rel="search" title="Search" href="/opds/search/{{searchTerms}}"/>
  <title>{inst}</title>
  <author>
    <name>{inst}</name>
    <uri>https://github.com/janeczku/calibre-web</uri>
  </author>
{body}
</feed>"#,
        body = entries.join("\n")
    )
}

fn nav_entry(title: &str, href: &str, content: &str, updated: &str) -> String {
    format!(
        r#"  <entry>
    <title>{}</title>
    <link href="{}" type="application/atom+xml;profile=opds-catalog"/>
    <id>{}</id>
    <updated>{updated}</updated>
    <content type="text">{}</content>
  </entry>"#,
        escape_xml(title),
        escape_xml(href),
        escape_xml(href),
        escape_xml(content),
    )
}

/// Render `cps/templates/feed.xml` (OPDS acquisition/navigation Atom feed).
pub fn render_opds_feed(
    instance: &str,
    self_path: &str,
    books: &[Book],
    list_elements: &[OpdsNavEntry],
    pagination: Option<&Pagination>,
) -> String {
    let now = atom_now();
    let inst = escape_xml(instance);
    let self_href = escape_xml(self_path);

    let mut pag_links = String::new();
    if let Some(p) = pagination {
        let base_path = self_path.split('?').next().unwrap_or(self_path);
        let base_esc = escape_xml(base_path);
        if p.has_prev() {
            pag_links.push_str(&format!(
                "  <link rel=\"first\" href=\"{base_esc}\" type=\"application/atom+xml;profile=opds-catalog;type=feed;kind=navigation\"/>\n"
            ));
            pag_links.push_str(&format!(
                "  <link rel=\"previous\" href=\"{base_esc}?offset={}\" type=\"application/atom+xml;profile=opds-catalog;type=feed;kind=navigation\"/>\n",
                p.previous_offset()
            ));
        }
        if p.has_next() {
            pag_links.push_str(&format!(
                "  <link rel=\"next\" title=\"Next\" href=\"{base_esc}?offset={}\" type=\"application/atom+xml;profile=opds-catalog;type=feed;kind=navigation\"/>\n",
                p.next_offset()
            ));
        }
    }

    let mut entries = String::new();
    for b in books {
        entries.push_str("  <entry>\n");
        entries.push_str(&format!("    <title>{}</title>\n", escape_xml(&b.title)));
        entries.push_str(&format!("    <id>urn:uuid:{}</id>\n", escape_xml(&b.uuid)));
        let atom_ts = b.atom_timestamp();
        entries.push_str(&format!("    <updated>{}</updated>\n", escape_xml(&atom_ts)));
        for a in &b.authors {
            entries.push_str(&format!(
                "    <author><name>{}</name></author>\n",
                escape_xml(&a.name)
            ));
        }
        if let Some(p) = b.publishers.first() {
            entries.push_str(&format!(
                "    <publisher><name>{}</name></publisher>\n",
                escape_xml(&p.name)
            ));
        }
        entries.push_str(&format!(
            "    <published>{}</published>\n",
            escape_xml(&b.atom_pubdate())
        ));
        for l in &b.languages {
            entries.push_str(&format!(
                "    <dcterms:language>{}</dcterms:language>\n",
                escape_xml(l)
            ));
        }
        for t in &b.tags {
            let tn = escape_xml(&t.name);
            entries.push_str(&format!(
                "    <category scheme=\"http://www.bisg.org/standards/bisac_subject/index.html\" term=\"{tn}\" label=\"{tn}\"/>\n"
            ));
        }
        entries.push_str("    <content type=\"xhtml\"><div xmlns=\"http://www.w3.org/1999/xhtml\">\n");
        if let Some(r) = b.rating {
            let stars = "★".repeat((r / 2).max(0) as usize);
            entries.push_str(&format!("      RATING: {stars}<br/>\n"));
        }
        if !b.tags.is_empty() {
            let tag_list: Vec<String> = b.tags.iter().map(|t| escape_xml(&t.name)).collect();
            entries.push_str(&format!("      TAGS: {}<br/>\n", tag_list.join(", ")));
        }
        if let Some(ref s) = b.series {
            entries.push_str(&format!(
                "      SERIES: {} [{:.2}]<br/>\n",
                escape_xml(&s.name),
                b.series_index
            ));
        }
        if let Some(ref c) = b.comments {
            entries.push_str(&format!("      <p>{}</p>\n", escape_xml(c)));
        }
        entries.push_str("    </div></content>\n");
        if b.has_cover {
            entries.push_str(&format!(
                "    <link type=\"image/jpeg\" href=\"/opds/cover/{}\" rel=\"http://opds-spec.org/image\"/>\n",
                b.id
            ));
            entries.push_str(&format!(
                "    <link type=\"image/jpeg\" href=\"/opds/cover/{}\" rel=\"http://opds-spec.org/image/thumbnail\"/>\n",
                b.id
            ));
        }
        for fmt in &b.formats {
            let lower = fmt.format.to_ascii_lowercase();
            let mime = mime_for_extension(&lower);
            entries.push_str(&format!(
                "    <link rel=\"http://opds-spec.org/acquisition\" href=\"/opds/download/{}/{lower}/\" length=\"{}\" title=\"{}\" mtime=\"{}\" type=\"{mime}\"/>\n",
                b.id,
                fmt.uncompressed_size,
                escape_xml(&fmt.format),
                escape_xml(&atom_ts)
            ));
        }
        entries.push_str("  </entry>\n");
    }

    for item in list_elements {
        let href = escape_xml(&item.href);
        entries.push_str("  <entry>\n");
        entries.push_str(&format!("    <title>{}</title>\n", escape_xml(&item.title)));
        entries.push_str(&format!("    <id>{href}</id>\n"));
        entries.push_str(&format!(
            "    <link rel=\"subsection\" type=\"application/atom+xml;profile=opds-catalog\" href=\"{href}\"/>\n"
        ));
        if let Some(ref sum) = item.summary {
            entries.push_str(&format!("    <content type=\"text\">{}</content>\n", escape_xml(sum)));
        }
        entries.push_str("  </entry>\n");
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:dc="http://purl.org/dc/terms/" xmlns:dcterms="http://purl.org/dc/terms/">
  <icon>/static/favicon.ico</icon>
  <id>urn:uuid:2853dacf-ed79-42f5-8e8a-a7bb3d1ae6a2</id>
  <updated>{now}</updated>
  <link rel="self" href="{self_href}" type="application/atom+xml;profile=opds-catalog;type=feed;kind=navigation"/>
  <link rel="start" href="/opds/" type="application/atom+xml;profile=opds-catalog;type=feed;kind=navigation"/>
  <link rel="up" href="/opds/" type="application/atom+xml;profile=opds-catalog;type=feed;kind=navigation"/>
{pag_links}  <link rel="search" href="/opds/osd" type="application/opensearchdescription+xml"/>
  <link type="application/atom+xml" rel="search" title="Search" href="/opds/search/{{searchTerms}}"/>
  <title>{inst}</title>
  <author>
    <name>{inst}</name>
    <uri>https://github.com/janeczku/calibre-web</uri>
  </author>
{entries}</feed>"#
    )
}

/// Render Calibre Companion JSON matching `cps/templates/json.txt`.
pub fn render_calibre_companion_json(b: &Book) -> serde_json::Value {
    let mut format_metadata = serde_json::Map::new();
    let mut formats = Vec::new();
    let mut main_format = serde_json::Map::new();
    let mut other_formats = serde_json::Map::new();

    for (idx, fmt) in b.formats.iter().enumerate() {
        let lower = fmt.format.to_ascii_lowercase();
        formats.push(serde_json::Value::String(fmt.format.clone()));
        format_metadata.insert(
            fmt.format.clone(),
            serde_json::json!({
                "mtime": b.last_modified,
                "size": fmt.uncompressed_size,
                "path": ""
            }),
        );
        let dl = format!("/opds/download/{}/{lower}/", b.id);
        if idx == 0 {
            main_format.insert(lower, serde_json::Value::String(dl));
        } else {
            other_formats.insert(lower, serde_json::Value::String(dl));
        }
    }

    serde_json::json!({
        "pubdate": b.pubdate,
        "title": b.title,
        "format_metadata": format_metadata,
        "formats": formats,
        "series": b.series.as_ref().map(|s| s.name.clone()),
        "cover": format!("/opds/cover/{}", b.id),
        "languages": b.languages,
        "comments": b.comments.clone().unwrap_or_default(),
        "tags": b.tags.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
        "application_id": b.id,
        "series_index": b.series.as_ref().map(|_| b.series_index.to_string()),
        "last_modified": b.last_modified,
        "author_sort": b.author_sort,
        "uuid": b.uuid,
        "timestamp": b.timestamp,
        "thumbnail": format!("/opds/cover/{}", b.id),
        "main_format": main_format,
        "rating": b.rating.map(|r| format!("{r}.0")).unwrap_or_else(|| "0.0".into()),
        "authors": b.authors.iter().map(|a| a.name.replace('|', ",")).collect::<Vec<_>>(),
        "other_formats": other_formats,
        "title_sort": b.sort,
    })
}

pub fn letter_entries(items: &[LetterItem], prefix: &str) -> Vec<OpdsNavEntry> {
    items
        .iter()
        .map(|l| OpdsNavEntry {
            title: l.name.clone(),
            href: format!("{prefix}/{}", l.id),
            summary: None,
        })
        .collect()
}

pub fn named_entries(items: &[NamedItem], prefix: &str) -> Vec<OpdsNavEntry> {
    items
        .iter()
        .map(|n| OpdsNavEntry {
            title: n.name.clone(),
            href: format!("{prefix}/{}", n.id),
            summary: Some(format!("{} book(s)", n.count)),
        })
        .collect()
}

/// Render Basic theme HTML reusing `cps/static/css/basic.css` (`basic_layout.html`).
pub fn render_basic_layout(instance: &str, title: &str, user: &User, searchterm: &str, body_html: &str) -> String {
    let inst = escape_xml(instance);
    let t = escape_xml(title);
    let lang = escape_xml(&user.locale);
    let q = escape_xml(searchterm);
    let logout_link = if !user.is_anonymous() {
        r#"<a href="/logout"><span>Logout</span></a>"#
    } else {
        ""
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<title>{inst} | {t}</title>
<meta charset="utf-8">
<meta name="viewport" content="initial-scale=1,maximum-scale=5,user-scalable=no"/>
<link href="/static/css/basic.css" rel="stylesheet" media="screen">
</head>
<body>
  <div>
    <div>
      <nav>
        <a href="/basic"><span><h1>Home</h1></span></a>
        <div class="search">
          <form role="search" action="/basic" method="GET">
            <input type="text" id="query" name="query" placeholder="Search Library" value="{q}">
            <span><button type="submit" id="query_submit">Search</button></span>
          </form>
        </div>
        {logout_link}
      </nav>
      <div class="theme">
        <a href="/"><span>Normal Theme</span></a>
      </div>
    </div>
  </div>
  <div class="body">
    {body_html}
  </div>
</body>
</html>"#
    )
}

pub fn render_basic_index(
    instance: &str,
    user: &User,
    searchterm: &str,
    books: &[Book],
    pagination: &Pagination,
) -> String {
    let mut body = String::from("<div class=\"pagination\"><div>");
    if pagination.has_prev() {
        body.push_str(&format!(
            "<a href=\"/basic?query={}&page={}\">&laquo; Previous</a>",
            escape_xml(searchterm),
            pagination.page - 1
        ));
    }
    body.push_str("</div><div>");
    if pagination.has_next() {
        body.push_str(&format!(
            "<a href=\"/basic?query={}&page={}\">Next &raquo;</a>",
            escape_xml(searchterm),
            pagination.page + 1
        ));
    }
    body.push_str("</div></div>");

    if books.is_empty() {
        body.push_str("<p>No Results Found</p>");
    } else {
        for b in books {
            let author = b
                .authors
                .first()
                .map(|a| shorten_title(&a.name.replace('|', ","), 30))
                .unwrap_or_default();
            let short_title = shorten_title(&b.title, 20);
            body.push_str(&format!(
                "<a href=\"/basic_book/{}\"><p class=\"listing\" title=\"{}\">{} - {}</p></a>\n",
                b.id,
                escape_xml(&b.title),
                escape_xml(&author),
                escape_xml(&short_title)
            ));
        }
    }
    render_basic_layout(instance, "Search", user, searchterm, &body)
}

pub fn render_basic_detail(instance: &str, user: &User, book: &Book) -> String {
    let authors: Vec<String> = book
        .authors
        .iter()
        .map(|a| escape_xml(&a.name.replace('|', ",")))
        .collect();
    let tags: Vec<String> = book.tags.iter().map(|t| escape_xml(&t.name)).collect();
    let mut downloads = String::new();
    for fmt in &book.formats {
        let lower = fmt.format.to_ascii_lowercase();
        downloads.push_str(&format!(
            "<a class=\"btn\" href=\"/download/{}/{lower}\">Download {} ({:.1} KB)</a> ",
            book.id,
            escape_xml(&fmt.format),
            fmt.uncompressed_size as f64 / 1024.0
        ));
    }
    let cover = format!("/cover/{}", book.id);
    let body = format!(
        r#"<div>
  <h2>{}</h2>
  <p><strong>Authors:</strong> {}</p>
  <p><img src="{cover}" alt="cover" style="max-width:200px;"/></p>
  <p><strong>Tags:</strong> {}</p>
  <p><strong>Formats:</strong> {}</p>
  <div>{}</div>
</div>"#,
        escape_xml(&book.title),
        authors.join(", "),
        tags.join(", "),
        downloads,
        book.comments.as_deref().map(escape_xml).unwrap_or_default()
    );
    render_basic_layout(instance, &book.title, user, "", &body)
}

/// Render Standard / CaliBlur theme HTML reusing Calibre-Web's Bootstrap 5 & CSS assets in `cps/static/css/`.
pub fn render_theme_layout(
    config: &AppConfig,
    title: &str,
    user: Option<&User>,
    shelves: &[Shelf],
    query: &str,
    body_html: &str,
) -> String {
    let inst = escape_xml(&config.config_calibre_web_title);
    let t = escape_xml(title);
    let q = escape_xml(query);
    let is_dark = config.config_theme == 1;
    let theme_css = if is_dark {
        r#"<link href="/static/css/caliBlur.css" rel="stylesheet" media="screen">
<link href="/static/css/caliBlur_override.css" rel="stylesheet" media="screen">"#
    } else {
        r#"<link href="/static/css/standard.css" rel="stylesheet" media="screen">"#
    };
    let bs_theme = if is_dark { "dark" } else { "light" };

    let lang = user
        .map(|u| u.locale.as_str())
        .unwrap_or(&config.config_default_locale);
    let lang_esc = escape_xml(lang);
    let cat = crate::i18n_cache::catalog_for_locale(lang);
    let t_str = |s: &str| escape_xml(cat.tr(s));

    let show_upload = config.config_uploading == 1
        && user.map(|u| u.can_upload() || u.is_admin()).unwrap_or(false);
    let upload_nav = if show_upload {
        format!(
            r#"<li class="nav-item"><a class="nav-link" href="/upload"><i class="bi bi-cloud-upload"></i> {}</a></li>"#,
            t_str("Upload")
        )
    } else {
        String::new()
    };

    let nav_user = match user {
        Some(u) if !u.is_anonymous() => {
            let admin_nav = if u.is_admin() {
                format!(
                    r#"<li class="nav-item"><a class="nav-link" id="top_admin" href="/admin/view"><i class="bi bi-shield-lock"></i> {}</a></li>"#,
                    t_str("Admin")
                )
            } else {
                String::new()
            };
            let profile_label = if u.name.eq_ignore_ascii_case("admin") {
                format!("{} ({})", t_str("Profile"), escape_xml(&u.name))
            } else {
                escape_xml(&u.name)
            };
            format!(
                r#"{upload_nav}
<li class="nav-item"><a class="nav-link" id="top_tasks" href="/tasks"><i class="bi bi-list-task"></i> {}</a></li>
{admin_nav}
<li class="nav-item"><a class="nav-link" id="top_user" href="/me"><i class="bi bi-person-circle"></i> {profile_label}</a></li>
<li class="nav-item"><a class="nav-link" id="logout" href="/logout"><i class="bi bi-box-arrow-right"></i> {}</a></li>"#,
                t_str("Tasks"),
                t_str("Logout")
            )
        }
        _ => format!(
            r#"<li class="nav-item"><a class="btn btn-primary btn-sm ms-lg-2" href="/login"><i class="bi bi-box-arrow-in-right"></i> {}</a></li>"#,
            t_str("Login")
        ),
    };

    let active_cls = |label: &str| {
        if title.eq_ignore_ascii_case(label)
            || title.to_ascii_lowercase().starts_with(&label.to_ascii_lowercase())
        {
            "nav-link active"
        } else {
            "nav-link"
        }
    };

    let mut shelf_links = String::new();
    for s in shelves {
        let pub_badge = if s.is_public {
            r#" <span class="badge bg-secondary-subtle text-secondary-emphasis ms-1">Public</span>"#
        } else {
            ""
        };
        shelf_links.push_str(&format!(
            r#"<li class="nav-item"><a class="nav-link text-truncate" href="/shelf/{}"><i class="bi bi-bookmark-star me-1"></i>{}{pub_badge}</a></li>"#,
            s.id,
            escape_xml(&s.name)
        ));
    }

    let create_shelf_item = if user.map(|u| !u.is_anonymous()).unwrap_or(false) {
        r##"<li class="nav-item mt-1"><button class="nav-link text-primary w-100 text-start" type="button" data-bs-toggle="modal" data-bs-target="#createShelfModal"><i class="bi bi-plus-circle me-1"></i>Create a Shelf</button></li>"##
    } else {
        ""
    };

    let library_links = if user.map(|u| !u.is_anonymous()).unwrap_or(false) {
        format!(
            r#"<li class="nav-item mt-3 px-2 text-uppercase text-muted small fw-semibold">Library</li>
<li class="nav-item"><a class="{}" href="/readbooks"><i class="bi bi-check2-circle me-1"></i>{}</a></li>
<li class="nav-item"><a class="{}" href="/unreadbooks"><i class="bi bi-circle me-1"></i>{}</a></li>
<li class="nav-item"><a class="{}" href="/archived"><i class="bi bi-archive me-1"></i>{}</a></li>
<li class="nav-item"><a class="{}" href="/downloadlist"><i class="bi bi-download me-1"></i>{}</a></li>"#,
            active_cls("Read Books"),
            t_str("Read Books"),
            active_cls("Unread Books"),
            t_str("Unread Books"),
            active_cls("Archived"),
            t_str("Archived Books"),
            active_cls("Downloaded"),
            t_str("Downloaded Books"),
        )
    } else {
        String::new()
    };

    let shelf_modal = if user.map(|u| !u.is_anonymous()).unwrap_or(false) {
        r#"<div class="modal fade" id="createShelfModal" tabindex="-1" aria-hidden="true">
  <div class="modal-dialog modal-dialog-centered">
    <form class="modal-content" method="POST" action="/shelf/create">
      <div class="modal-header">
        <h5 class="modal-title">Create a Shelf</h5>
        <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
      </div>
      <div class="modal-body">
        <div class="mb-3">
          <label class="form-label">Shelf Name</label>
          <input type="text" class="form-control" name="title" placeholder="e.g. Reading List" required>
        </div>
        <div class="form-check">
          <input class="form-check-input" type="checkbox" name="is_public" id="shelfPublicCheck">
          <label class="form-check-label" for="shelfPublicCheck">Share publicly</label>
        </div>
      </div>
      <div class="modal-footer">
        <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Cancel</button>
        <button type="submit" class="btn btn-primary">Create</button>
      </div>
    </form>
  </div>
</div>"#
    } else {
        ""
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="{lang_esc}" data-bs-theme="{bs_theme}">
<head>
  <title>{inst} | {t}</title>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <link rel="shortcut icon" href="/static/favicon.ico">
  <link href="/static/css/libs/bootstrap5.min.css" rel="stylesheet" media="screen">
  <link href="/static/css/bootstrap-icons.min.css" rel="stylesheet" media="screen">
  <link href="/static/css/style.css" rel="stylesheet" media="screen">
  {theme_css}
  <style>
    .cw-sidebar .nav-link {{ padding: .38rem .65rem; border-radius: .375rem; font-size: .92rem; color: var(--bs-body-color); }}
    .cw-sidebar .nav-link:hover {{ background-color: var(--bs-secondary-bg); }}
    .cw-sidebar .nav-link.active {{ background-color: var(--bs-primary); color: #fff; }}
    .cw-book-cover {{ aspect-ratio: 2 / 3; object-fit: cover; width: 100%; background: var(--bs-secondary-bg); }}
    .cw-card {{ transition: transform .12s ease, box-shadow .12s ease; }}
    .cw-card:hover {{ transform: translateY(-2px); box-shadow: 0 .35rem .9rem rgba(0,0,0,.12)!important; }}
    .cw-brand {{ max-width: 240px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
  </style>
</head>
<body class="bg-body-tertiary">
  <nav class="navbar navbar-expand-lg border-bottom bg-body sticky-top shadow-sm">
    <div class="container-fluid px-3">
      <a class="navbar-brand fw-semibold cw-brand" href="/"><i class="bi bi-book me-1 text-primary"></i>{inst}</a>
      <button class="navbar-toggler" type="button" data-bs-toggle="collapse" data-bs-target="#cwMainNav" aria-controls="cwMainNav" aria-expanded="false" aria-label="Toggle navigation">
        <span class="navbar-toggler-icon"></span>
      </button>
      <div class="collapse navbar-collapse" id="cwMainNav">
        <form class="d-flex my-2 my-lg-0 mx-lg-3 flex-grow-1" role="search" action="/search" method="GET" style="max-width:440px;">
          <div class="input-group input-group-sm">
            <input class="form-control" type="search" name="query" placeholder="Search library..." value="{q}">
            <button class="btn btn-outline-primary" type="submit"><i class="bi bi-search"></i></button>
          </div>
        </form>
        <ul class="navbar-nav me-auto mb-2 mb-lg-0">
          <li class="nav-item"><a class="nav-link" href="/advsearch"><i class="bi bi-sliders"></i> Advanced Search</a></li>
          <li class="nav-item"><a class="nav-link" href="/basic"><i class="bi bi-phone"></i> Simple Theme</a></li>
        </ul>
        <ul class="navbar-nav ms-auto align-items-lg-center gap-lg-1">
          {nav_user}
        </ul>
      </div>
    </div>
  </nav>
  <div class="container-fluid py-3 px-3">
    <div class="row g-3">
      <aside class="col-12 col-md-3 col-lg-2">
        <nav class="cw-sidebar bg-body rounded shadow-sm p-2">
          <ul class="nav flex-column nav-pills">
            <li class="nav-item px-2 pt-1 pb-1 text-uppercase text-muted small fw-semibold">Browse</li>
            <li class="nav-item"><a class="{}" href="/"><i class="bi bi-book me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/hot"><i class="bi bi-fire me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/rated"><i class="bi bi-star me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/discover"><i class="bi bi-shuffle me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/author"><i class="bi bi-person me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/category"><i class="bi bi-tags me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/series"><i class="bi bi-collection me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/publisher"><i class="bi bi-building me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/ratings"><i class="bi bi-star-half me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/formats"><i class="bi bi-file-earmark me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/language"><i class="bi bi-translate me-1"></i>{}</a></li>
            <li class="nav-item"><a class="{}" href="/table"><i class="bi bi-table me-1"></i>{}</a></li>
            {library_links}
            <li class="nav-item mt-3 px-2 text-uppercase text-muted small fw-semibold">Shelves</li>
            {shelf_links}
            {create_shelf_item}
            <li class="nav-item mt-3 px-2 text-uppercase text-muted small fw-semibold">Catalog</li>
            <li class="nav-item"><a class="{}" href="/stats"><i class="bi bi-info-circle me-1"></i>{}</a></li>
            <li class="nav-item"><a class="nav-link" href="/opds/"><i class="bi bi-rss me-1"></i>OPDS Feed</a></li>
          </ul>
        </nav>
      </aside>
      <main class="col-12 col-md-9 col-lg-10">
        {body_html}
      </main>
    </div>
  </div>
  {shelf_modal}
  <script src="/static/js/libs/bootstrap5.bundle.min.js"></script>
</body>
</html>"##,
        active_cls("Books"),
        t_str("Books"),
        active_cls("Hot Books"),
        t_str("Hot Books"),
        active_cls("Best Rated"),
        t_str("Best rated Books"),
        active_cls("Discover"),
        t_str("Discover"),
        active_cls("Authors"),
        t_str("Authors"),
        active_cls("Categories"),
        t_str("Categories"),
        active_cls("Series"),
        t_str("Series"),
        active_cls("Publishers"),
        t_str("Publishers"),
        active_cls("Ratings"),
        t_str("Ratings"),
        active_cls("Formats"),
        t_str("File Formats"),
        active_cls("Languages"),
        t_str("Languages"),
        active_cls("Books Table"),
        t_str("Books List"),
        active_cls("Stats"),
        t_str("About"),
    )
}

pub fn render_login_page(config: &AppConfig, next_url: &str, error: Option<&str>) -> String {
    let err_html = error
        .map(|e| {
            format!(
                r#"<div class="row justify-content-center mt-3"><div class="col-12 col-lg-8 col-xl-6"><div class="alert alert-danger">{}</div></div></div>"#,
                escape_xml(e)
            )
        })
        .unwrap_or_default();
    let remote_link = if config.config_remote_login {
        r#"<div class="mt-3"><a href="/remote/login" id="remote_login">Log in with Magic Link</a></div>"#
    } else {
        ""
    };
    let forgot_btn = if config.mail_server_configured() {
        r#" <button type="submit" name="forgot" value="forgot" class="btn btn-outline-secondary">Forgot Password?</button>"#
    } else {
        ""
    };
    let body = format!(
        r#"<div class="row justify-content-center">
  <div class="col-12 col-lg-8 col-xl-6">
    <div class="card shadow-sm border-0 login-card well">
      <div class="card-body p-4 p-lg-5">
        <h2 class="mt-0 mb-4">Login</h2>
        <form method="POST" action="/login" role="form">
          <input type="hidden" name="next" value="{}">
          <div class="mb-3">
            <label for="username" class="form-label">Username</label>
            <input type="text" class="form-control" id="username" name="username" autocapitalize="off" placeholder="Username" required>
          </div>
          <div class="mb-3">
            <label for="password" class="form-label">Password</label>
            <input type="password" class="form-control" id="password" name="password" placeholder="Password">
          </div>
          <button type="submit" class="btn btn-primary">Login</button>{forgot_btn}
          {remote_link}
        </form>
      </div>
    </div>
  </div>
</div>
{err_html}"#,
        escape_xml(next_url)
    );
    render_theme_layout(config, "Login", None, &[], "", &body)
}

pub fn render_books_grid_page(
    config: &AppConfig,
    title: &str,
    user: &User,
    shelves: &[Shelf],
    query: &str,
    books: &[Book],
    pagination: &Pagination,
    page_base: &str,
) -> String {
    let sort_sep = if page_base.contains('?') { "&" } else { "?" };
    let mut body = format!(
        r#"<div class="d-flex flex-wrap justify-content-between align-items-center gap-2 mb-3">
  <h2 class="h4 mb-0">{} <span class="badge bg-secondary-subtle text-secondary-emphasis fs-6 fw-normal">{}</span></h2>
  <div class="btn-group btn-group-sm" role="group" aria-label="Sort">
    <a class="btn btn-outline-secondary" href="{page_base}{sort_sep}sort=new" title="Newest"><i class="bi bi-clock"></i> New</a>
    <a class="btn btn-outline-secondary" href="{page_base}{sort_sep}sort=abc" title="Title A-Z"><i class="bi bi-sort-alpha-down"></i> A-Z</a>
    <a class="btn btn-outline-secondary" href="{page_base}{sort_sep}sort=zyx" title="Title Z-A"><i class="bi bi-sort-alpha-up"></i> Z-A</a>
    <a class="btn btn-outline-secondary" href="{page_base}{sort_sep}sort=authaz" title="Author A-Z"><i class="bi bi-person"></i> Author</a>
    <a class="btn btn-outline-secondary" href="{page_base}{sort_sep}sort=pubnew" title="Publish Date"><i class="bi bi-calendar"></i> Date</a>
  </div>
</div>"#,
        escape_xml(title),
        pagination.total_count
    );
    if books.is_empty() {
        body.push_str(
            r#"<div class="card border-0 shadow-sm"><div class="card-body text-center py-5 text-muted"><i class="bi bi-inbox fs-1 d-block mb-2"></i><div class="fw-semibold">No books found</div><div class="small">Upload a book or adjust your search/filter.</div></div></div>"#,
        );
    } else {
        body.push_str(r#"<div class="row row-cols-2 row-cols-sm-3 row-cols-md-4 row-cols-xl-6 g-3">"#);
        for b in books {
            let author = b
                .authors
                .first()
                .map(|a| escape_xml(&a.name.replace('|', ",")))
                .unwrap_or_default();
            body.push_str(&format!(
                r#"<div class="col">
  <div class="card h-100 shadow-sm border-0 cw-card overflow-hidden">
    <a href="/book/{}" class="text-decoration-none text-body">
      <img src="/cover/{}" class="card-img-top cw-book-cover" alt="{}" loading="lazy" decoding="async">
      <div class="card-body p-2">
        <div class="fw-semibold small text-truncate" title="{}">{}</div>
        <div class="text-muted small text-truncate">{author}</div>
      </div>
    </a>
  </div>
</div>"#,
                b.id,
                b.id,
                escape_xml(&b.title),
                escape_xml(&b.title),
                escape_xml(&b.title),
            ));
        }
        body.push_str("</div>");
    }

    if pagination.pages() > 1 {
        let sep = if page_base.contains('?') { "&" } else { "?" };
        body.push_str(r#"<nav class="mt-4 d-flex justify-content-center"><ul class="pagination pagination-sm">"#);
        if pagination.has_prev() {
            body.push_str(&format!(
                r#"<li class="page-item"><a class="page-link" href="{page_base}{sep}page={}">&laquo;</a></li>"#,
                pagination.page - 1
            ));
        }
        for p in pagination.iter_pages(2, 2, 3, 2) {
            match p {
                Some(num) if num == pagination.page => body.push_str(&format!(
                    r#"<li class="page-item active"><span class="page-link">{num}</span></li>"#
                )),
                Some(num) => body.push_str(&format!(
                    r#"<li class="page-item"><a class="page-link" href="{page_base}{sep}page={num}">{num}</a></li>"#
                )),
                None => body.push_str(r#"<li class="page-item disabled"><span class="page-link">&hellip;</span></li>"#),
            }
        }
        if pagination.has_next() {
            body.push_str(&format!(
                r#"<li class="page-item"><a class="page-link" href="{page_base}{sep}page={}">&raquo;</a></li>"#,
                pagination.page + 1
            ));
        }
        body.push_str("</ul></nav>");
    }

    render_theme_layout(config, title, Some(user), shelves, query, &body)
}

pub fn render_book_detail_page(
    config: &AppConfig,
    user: &User,
    shelves: &[Shelf],
    book: &Book,
) -> String {
    let authors: Vec<String> = book
        .authors
        .iter()
        .map(|a| escape_xml(&a.name.replace('|', ",")))
        .collect();
    let tags: Vec<String> = book
        .tags
        .iter()
        .map(|t| format!(r#"<span class="badge bg-secondary me-1">{}</span>"#, escape_xml(&t.name)))
        .collect();
    let mut downloads = String::new();
    for fmt in &book.formats {
        let lower = fmt.format.to_ascii_lowercase();
        downloads.push_str(&format!(
            r#"<a class="btn btn-primary btn-sm me-2 mb-2" href="/download/{}/{lower}"><i class="bi bi-download"></i> {} ({:.1} KB)</a>"#,
            book.id,
            escape_xml(&fmt.format),
            fmt.uncompressed_size as f64 / 1024.0
        ));
        if user.can_view() || user.is_admin() {
            downloads.push_str(&format!(
                r#"<a class="btn btn-outline-success btn-sm me-2 mb-2" href="/read/{}/{lower}"><i class="bi bi-book-half"></i> Read {}</a>"#,
                book.id,
                escape_xml(&fmt.format),
            ));
        }
    }
    if user.can_edit() || user.is_admin() {
        downloads.push_str(&format!(
            r#"<a class="btn btn-outline-secondary btn-sm me-2 mb-2" href="/admin/book/{}"><i class="bi bi-pencil"></i> Edit Metadata</a>"#,
            book.id
        ));
    }
    let mut actions = String::new();
    if !user.is_anonymous() {
        actions.push_str(&format!(
            r#"<button type="button" class="btn btn-outline-primary btn-sm me-2 mb-2" onclick="fetch('/ajax/toggleread/{}',{{method:'POST'}}).then(()=>location.reload())"><i class="bi bi-check2-square"></i> Toggle Read</button>"#,
            book.id
        ));
        actions.push_str(&format!(
            r#"<button type="button" class="btn btn-outline-secondary btn-sm me-2 mb-2" onclick="fetch('/ajax/togglearchived/{}',{{method:'POST'}}).then(()=>location.reload())"><i class="bi bi-archive"></i> Archive</button>"#,
            book.id
        ));
        if !shelves.is_empty() {
            let mut items = String::new();
            for s in shelves {
                items.push_str(&format!(
                    r#"<li><form method="POST" action="/shelf/add/{}/{}" class="m-0"><button type="submit" class="dropdown-item"><i class="bi bi-plus me-1"></i>{}</button></form></li>"#,
                    s.id,
                    book.id,
                    escape_xml(&s.name)
                ));
            }
            actions.push_str(&format!(
                r#"<div class="btn-group me-2 mb-2"><button type="button" class="btn btn-outline-info btn-sm dropdown-toggle" data-bs-toggle="dropdown"><i class="bi bi-bookmark-plus"></i> Add to Shelf</button><ul class="dropdown-menu">{items}</ul></div>"#
            ));
        }
        if config.mail_server_configured() {
            if let Some(first_fmt) = book.formats.first() {
                actions.push_str(&format!(
                    r#"<form method="POST" action="/send/{}/{}/0" class="d-inline"><button type="submit" class="btn btn-outline-warning btn-sm me-2 mb-2"><i class="bi bi-envelope"></i> Send to eReader</button></form>"#,
                    book.id,
                    first_fmt.format.to_ascii_lowercase()
                ));
            }
        }
        if user.can_delete() || user.is_admin() {
            actions.push_str(&format!(
                r#"<form method="POST" action="/delete/{}" class="d-inline" onsubmit="return confirm('Delete this book permanently?')"><button type="submit" class="btn btn-outline-danger btn-sm me-2 mb-2"><i class="bi bi-trash"></i> Delete</button></form>"#,
                book.id
            ));
        }
    }
    let series_html = book
        .series
        .as_ref()
        .map(|s| {
            format!(
                "<p class=\"mb-1\"><strong>Series:</strong> {} (#{})</p>",
                escape_xml(&s.name),
                book.series_index
            )
        })
        .unwrap_or_default();
    let rating_html = book
        .rating
        .map(|r| {
            format!(
                "<p class=\"mb-1\"><strong>Rating:</strong> {}</p>",
                "★".repeat((r / 2).max(0) as usize)
            )
        })
        .unwrap_or_default();
    let body = format!(
        r#"<div class="card border-0 shadow-sm"><div class="card-body"><div class="row g-4">
  <div class="col-12 col-md-4 col-lg-3"><img src="/cover/{}" class="img-fluid rounded shadow-sm w-100" alt="cover"></div>
  <div class="col-12 col-md-8 col-lg-9">
    <h1 class="h3 mb-1">{}</h1>
    <p class="text-muted mb-2">{}</p>
    {series_html}
    {rating_html}
    <div class="mb-3">{}</div>
    <div class="mb-2">{downloads}</div>
    <div class="mb-3">{actions}</div>
    <hr/>
    <div>{}</div>
  </div>
</div></div></div>"#,
        book.id,
        escape_xml(&book.title),
        authors.join(", "),
        tags.join(""),
        book.comments.as_deref().map(escape_xml).unwrap_or_default()
    );
    render_theme_layout(config, &book.title, Some(user), shelves, "", &body)
}

pub fn render_adv_search_page(config: &AppConfig, user: &User, shelves: &[Shelf]) -> String {
    let body = r#"<div class="card border-0 shadow-sm"><div class="card-body">
  <h2 class="h4 mb-3">Advanced Search</h2>
  <form method="POST" action="/advsearch" class="row g-3">
    <div class="col-md-6"><label class="form-label">Title</label><input class="form-control" name="title"></div>
    <div class="col-md-6"><label class="form-label">Author</label><input class="form-control" name="author"></div>
    <div class="col-md-6"><label class="form-label">Publisher</label><input class="form-control" name="publisher"></div>
    <div class="col-md-6"><label class="form-label">Series</label><input class="form-control" name="series"></div>
    <div class="col-md-6"><label class="form-label">Tags</label><input class="form-control" name="include_tag"></div>
    <div class="col-md-6"><label class="form-label">Description</label><input class="form-control" name="comment"></div>
    <div class="col-12"><button class="btn btn-primary" type="submit">Search</button></div>
  </form>
</div></div>"#;
    render_theme_layout(config, "Advanced Search", Some(user), shelves, "", body)
}
