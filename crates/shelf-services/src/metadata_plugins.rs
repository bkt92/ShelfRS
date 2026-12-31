use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};
use tracing::warn;
use url::form_urlencoded;

use shelf_core::{CwError, CwResult};

use crate::http_client::https_get_url;
use crate::metadata::MetaRecord;

/// Plugin execution engine:
/// - `http_json`: declarative HTTPS JSON API + JSON mapping in `manifest.json` (hot-editable, zero compile)
/// - `http_atom`: declarative Google Books / Atom XML feed ported from Calibre's `google.py` (hot-editable, zero compile)
/// - `command`: external executable binary plugin (e.g. standalone Rust scraper binary) speaking JSON stdin/stdout
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PluginEngine {
    HttpJson,
    HttpAtom,
    #[default]
    Command,
}

impl PluginEngine {
    fn as_kind_str(&self) -> &'static str {
        match self {
            PluginEngine::HttpJson => "json",
            PluginEngine::HttpAtom => "atom",
            PluginEngine::Command => "plugin",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HttpRequestSpec {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// Optional template expanded only when `api_key` is non-empty, e.g. `"&key={api_key}"`.
    #[serde(default)]
    pub api_key_param_template: String,
    /// Optional template for ISBN queries in `http_atom`, e.g. `"isbn:{isbn}"`.
    #[serde(default)]
    pub isbn_query_template: String,
    /// Whether `http_atom` fetches each entry's `rel="self"` detail XML (as Calibre's `google.py` does).
    #[serde(default = "default_true")]
    pub fetch_details: bool,
    /// Concurrency limit for `http_atom` detail fetches.
    #[serde(default = "default_max_workers")]
    pub max_workers: usize,
    /// Custom HTTP error hint for a status code (e.g. `"429"`).
    #[serde(default)]
    pub status_hints: HashMap<String, String>,
}

fn default_max_workers() -> usize {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FieldSpec {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub fallback_path: String,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub fallback_template: String,
    #[serde(default)]
    pub as_array: bool,
    /// When `as_array` is true and elements are objects, extract this child key (e.g. `"name"`).
    #[serde(default)]
    pub pluck: String,
    #[serde(default)]
    pub first_if_array: bool,
    #[serde(default)]
    pub limit: Option<usize>,
    /// Multiply numeric rating (e.g. `2.0` to map 0–5 stars into 0–10).
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub replace_http_with_https: bool,
    /// Optional literal substring replacement applied after templating (e.g. upgrade cover size).
    #[serde(default)]
    pub replace_from: String,
    #[serde(default)]
    pub replace_to: String,
    /// Truncate string at the first occurrence of this delimiter (e.g. `"T"` for ISO dates, `"?"` for URLs).
    #[serde(default)]
    pub split_before: String,
    /// Strip HTML tags and decode entities into clean readable text.
    #[serde(default)]
    pub strip_html: bool,
    /// Drop exact (case-insensitive) values when `as_array` is true (e.g. `["Books"]`).
    #[serde(default)]
    pub exclude_values: Vec<String>,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JsonMappingSpec {
    #[serde(default)]
    pub items_path: String,
    #[serde(default)]
    pub id: Option<FieldSpec>,
    #[serde(default)]
    pub title: Option<FieldSpec>,
    #[serde(default)]
    pub authors: Option<FieldSpec>,
    #[serde(default)]
    pub url: Option<FieldSpec>,
    #[serde(default)]
    pub source: Option<FieldSpec>,
    #[serde(default)]
    pub cover: Option<FieldSpec>,
    #[serde(default)]
    pub description: Option<FieldSpec>,
    #[serde(default)]
    pub publisher: Option<FieldSpec>,
    #[serde(default)]
    pub published_date: Option<FieldSpec>,
    #[serde(default)]
    pub rating: Option<FieldSpec>,
    #[serde(default)]
    pub tags: Option<FieldSpec>,
    #[serde(default)]
    pub languages: Option<FieldSpec>,
}

/// Manifest matching Calibre's `Source` plugin metadata (`src/calibre/ebooks/metadata/sources/base.py`).
/// Each plugin lives in `<plugins_dir>/<plugin_id>/manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub engine: PluginEngine,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub include_in_all: bool,
    #[serde(default = "default_capabilities")]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub touched_fields: Vec<String>,
    #[serde(default)]
    pub requires_api_key: bool,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub request: Option<HttpRequestSpec>,
    #[serde(default)]
    pub mapping: Option<JsonMappingSpec>,
    #[serde(default = "default_config")]
    pub config: serde_json::Value,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

fn default_true() -> bool {
    true
}

fn default_priority() -> i32 {
    100
}

fn default_capabilities() -> Vec<String> {
    vec!["identify".to_string()]
}

fn default_timeout_secs() -> u64 {
    15
}

fn default_config() -> serde_json::Value {
    serde_json::json!({})
}

#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub dir: PathBuf,
    pub manifest: PluginManifest,
}

/// Public provider info exposed via `/api/v1/metadata/providers` and `/metadata/provider`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataProviderInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub include_in_all: bool,
    pub requires_api_key: bool,
    pub capabilities: Vec<String>,
    pub touched_fields: Vec<String>,
    pub kind: String,
}

#[derive(Debug, Serialize)]
struct PluginRequest<'a> {
    action: &'a str,
    query: &'a str,
    api_key: &'a str,
    limit: usize,
    config: &'a serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct TolerantMetaRecord {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    url: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    cover: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    published_date: String,
    #[serde(default)]
    rating: i64,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    languages: Vec<String>,
}

impl TolerantMetaRecord {
    fn into_meta_record(self, default_source: &str) -> Option<MetaRecord> {
        let title = self.title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        let source = if self.source.trim().is_empty() {
            default_source.to_string()
        } else {
            self.source.trim().to_string()
        };
        let id = if self.id.trim().is_empty() {
            title.clone()
        } else {
            self.id.trim().to_string()
        };
        Some(MetaRecord {
            id,
            title,
            authors: self.authors,
            url: self.url,
            source,
            cover: self.cover,
            description: self.description,
            publisher: self.publisher,
            published_date: self.published_date,
            rating: self.rating.clamp(0, 10),
            tags: self.tags,
            languages: self.languages,
        })
    }
}

#[derive(Debug, Deserialize)]
struct PluginResponseObj {
    #[serde(default)]
    items: Vec<TolerantMetaRecord>,
    #[serde(default)]
    error: Option<String>,
}

/// Resolve the metadata plugins directory dynamically at runtime (no rebuild needed).
/// Resolution order:
/// 1. `CW_METADATA_PLUGINS_DIR` environment variable
/// 2. `./metadata_plugins`
/// 3. `./rust/metadata_plugins`
/// 4. `<exe_dir>/metadata_plugins`
pub fn resolve_plugins_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("CW_METADATA_PLUGINS_DIR") {
        let p = PathBuf::from(env_dir.trim());
        if !env_dir.trim().is_empty() && p.is_dir() {
            return Some(p);
        }
    }
    let candidate = PathBuf::from("metadata_plugins");
    if candidate.is_dir() {
        return Some(candidate);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("metadata_plugins");
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Discover metadata source plugins fresh from disk so edits take effect immediately.
pub fn discover_plugins() -> Vec<LoadedPlugin> {
    let Some(dir) = resolve_plugins_dir() else {
        return Vec::new();
    };
    discover_plugins_in(&dir)
}

pub fn discover_plugins_in(dir: &Path) -> Vec<LoadedPlugin> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut plugins = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join("manifest.json");
        if !manifest_path.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
            warn!(path = %manifest_path.display(), "Failed reading metadata plugin manifest");
            continue;
        };
        let Ok(mut manifest) = serde_json::from_str::<PluginManifest>(&raw) else {
            warn!(path = %manifest_path.display(), "Invalid JSON in metadata plugin manifest");
            continue;
        };
        manifest.id = manifest.id.trim().to_ascii_lowercase();
        if manifest.id.is_empty() {
            continue;
        }
        match manifest.engine {
            PluginEngine::Command if manifest.command.is_empty() => {
                warn!(path = %manifest_path.display(), "Skipping command plugin with empty command");
                continue;
            }
            PluginEngine::HttpJson | PluginEngine::HttpAtom
                if manifest.request.as_ref().map(|r| r.url.trim().is_empty()).unwrap_or(true) =>
            {
                warn!(path = %manifest_path.display(), "Skipping declarative plugin with empty request.url");
                continue;
            }
            _ => {}
        }
        plugins.push(LoadedPlugin {
            dir: path,
            manifest,
        });
    }
    plugins.sort_by(|a, b| {
        a.manifest
            .priority
            .cmp(&b.manifest.priority)
            .then_with(|| a.manifest.id.cmp(&b.manifest.id))
    });
    plugins
}

fn builtin_provider_infos() -> Vec<MetadataProviderInfo> {
    let items = [
        ("openlibrary", "Open Library", true, false),
        ("google", "Google Books", true, false),
        ("amazon", "Amazon", false, false),
        ("douban", "Douban", false, false),
        ("comicvine", "ComicVine", false, true),
        ("scholar", "Scholar (CrossRef)", false, false),
    ];
    items
        .into_iter()
        .map(|(id, name, include_in_all, requires_api_key)| MetadataProviderInfo {
            id: id.to_string(),
            name: name.to_string(),
            version: "builtin".to_string(),
            description: format!("Built-in Rust {name} metadata provider"),
            enabled: true,
            include_in_all,
            requires_api_key,
            capabilities: vec!["identify".to_string()],
            touched_fields: vec![],
            kind: "builtin".to_string(),
        })
        .collect()
}

/// List all available metadata providers (hot-discovered plugins first, then uncovered built-ins).
pub fn list_metadata_providers() -> Vec<MetadataProviderInfo> {
    let plugins = discover_plugins();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in plugins {
        seen.insert(p.manifest.id.clone());
        out.push(MetadataProviderInfo {
            id: p.manifest.id,
            name: p.manifest.name,
            version: p.manifest.version,
            description: p.manifest.description,
            enabled: p.manifest.enabled,
            include_in_all: p.manifest.include_in_all,
            requires_api_key: p.manifest.requires_api_key,
            capabilities: p.manifest.capabilities,
            touched_fields: p.manifest.touched_fields,
            kind: p.manifest.engine.as_kind_str().to_string(),
        });
    }
    if out.is_empty() {
        out.extend(builtin_provider_infos());
    } else {
        for b in builtin_provider_infos() {
            if b.id == "google" && (seen.contains("google_books") || seen.contains("google_atom")) {
                continue;
            }
            if !seen.contains(&b.id) {
                out.push(b);
            }
        }
    }
    out
}

fn normalize_provider_key(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "open library" => "openlibrary".to_string(),
        "google books" => "google".to_string(),
        other => other.to_string(),
    }
}

fn match_plugin<'a>(plugins: &'a [LoadedPlugin], provider: &str) -> Option<&'a LoadedPlugin> {
    let key = normalize_provider_key(provider);
    if let Some(p) = plugins.iter().find(|p| p.manifest.id == key) {
        return Some(p);
    }
    if key == "google" {
        if let Some(p) = plugins.iter().find(|p| p.manifest.id == "google_atom") {
            return Some(p);
        }
        if let Some(p) = plugins.iter().find(|p| p.manifest.id == "google_books") {
            return Some(p);
        }
    }
    plugins
        .iter()
        .find(|p| p.manifest.name.trim().to_ascii_lowercase() == key)
}

fn url_encode(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn render_url_template(
    req: &HttpRequestSpec,
    query: &str,
    api_key: &str,
    limit: usize,
    config: &serde_json::Value,
) -> String {
    let api_key_enc = url_encode(api_key.trim());
    let api_key_param = if api_key.trim().is_empty() || req.api_key_param_template.is_empty() {
        String::new()
    } else {
        req.api_key_param_template
            .replace("{api_key}", &api_key_enc)
    };
    let mut out = req
        .url
        .replace("{query}", &url_encode(query.trim()))
        .replace("{limit}", &limit.to_string())
        .replace("{api_key}", &api_key_enc)
        .replace("{api_key_param}", &api_key_param);
    if let Some(obj) = config.as_object() {
        for (k, v) in obj {
            let val_str = match v {
                serde_json::Value::String(s) => url_encode(s),
                other => url_encode(&other.to_string()),
            };
            out = out.replace(&format!("{{config.{k}}}"), &val_str);
        }
    }
    out
}

fn get_by_path<'a>(val: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if path.trim().is_empty() {
        return Some(val);
    }
    let mut cur = val;
    for part in path.split('.') {
        match cur {
            serde_json::Value::Object(map) => {
                cur = map.get(part)?;
            }
            serde_json::Value::Array(arr) => {
                let idx = part.parse::<usize>().ok()?;
                cur = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn value_to_string(v: &serde_json::Value, first_if_array: bool) -> String {
    match v {
        serde_json::Value::String(s) => s.trim().to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Array(arr) if first_if_array => arr
            .first()
            .map(|x| value_to_string(x, false))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn clean_html_to_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
        return String::new();
    }
    let decoded = if trimmed.contains("&lt;") {
        unescape_xml(trimmed)
    } else {
        trimmed.to_string()
    };
    let br_re = Regex::new(r"(?i)<br\s*/?>|</p>|</div>|</li>").unwrap();
    let with_breaks = br_re.replace_all(&decoded, "\n");
    let tag_re = Regex::new(r"<[^>]+>").unwrap();
    let stripped = tag_re.replace_all(&with_breaks, "");
    let text = unescape_xml(&stripped);
    let mut lines = Vec::new();
    let mut blank_run = 0usize;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(l.to_string());
        }
    }
    lines.join("\n").trim().to_string()
}

fn extract_string_field(item: &serde_json::Value, spec: Option<&FieldSpec>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let mut raw = if !spec.path.is_empty() {
        get_by_path(item, &spec.path)
            .map(|v| value_to_string(v, spec.first_if_array))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let mut used_fallback = false;
    if raw.is_empty() && !spec.fallback_path.is_empty() {
        raw = get_by_path(item, &spec.fallback_path)
            .map(|v| value_to_string(v, spec.first_if_array))
            .unwrap_or_default();
        used_fallback = !raw.is_empty();
    }
    if raw.is_empty() {
        if let Some(def) = &spec.default {
            raw = value_to_string(def, false);
        }
        return raw;
    }
    let mut formatted = if used_fallback && !spec.fallback_template.is_empty() {
        spec.fallback_template.replace("{value}", &raw)
    } else if !used_fallback && !spec.template.is_empty() {
        spec.template.replace("{value}", &raw)
    } else {
        raw
    };
    if !spec.split_before.is_empty() {
        if let Some((head, _)) = formatted.split_once(&spec.split_before) {
            formatted = head.trim().to_string();
        }
    }
    if !spec.replace_from.is_empty() {
        formatted = formatted.replace(&spec.replace_from, &spec.replace_to);
    }
    if spec.strip_html {
        formatted = clean_html_to_text(&formatted);
    }
    if spec.replace_http_with_https {
        formatted.replace("http://", "https://")
    } else {
        formatted
    }
}

fn extract_array_field(item: &serde_json::Value, spec: Option<&FieldSpec>) -> Vec<String> {
    let Some(spec) = spec else {
        return Vec::new();
    };
    let is_excluded = |s: &str| {
        spec.exclude_values
            .iter()
            .any(|ex| ex.eq_ignore_ascii_case(s))
    };
    let mut out = Vec::new();
    if let Some(val) = (!spec.path.is_empty()).then(|| get_by_path(item, &spec.path)).flatten() {
        match val {
            serde_json::Value::Array(arr) => {
                for el in arr {
                    let s = if !spec.pluck.is_empty() {
                        get_by_path(el, &spec.pluck)
                            .map(|v| value_to_string(v, false))
                            .unwrap_or_default()
                    } else {
                        value_to_string(el, false)
                    };
                    if !s.is_empty() && !is_excluded(&s) {
                        out.push(s);
                    }
                    if let Some(lim) = spec.limit {
                        if out.len() >= lim {
                            break;
                        }
                    }
                }
            }
            other => {
                let s = value_to_string(other, false);
                if !s.is_empty() && !is_excluded(&s) {
                    out.push(s);
                }
            }
        }
    }
    if out.is_empty() {
        if let Some(serde_json::Value::Array(arr)) = &spec.default {
            for el in arr {
                let s = value_to_string(el, false);
                if !s.is_empty() && !is_excluded(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

fn extract_rating_field(item: &serde_json::Value, spec: Option<&FieldSpec>) -> i64 {
    let Some(spec) = spec else {
        return 0;
    };
    let Some(val) = (!spec.path.is_empty()).then(|| get_by_path(item, &spec.path)).flatten() else {
        return 0;
    };
    let num = match val {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    let Some(n) = num else {
        return 0;
    };
    let scale = spec.scale.unwrap_or(1.0);
    (n * scale).round().clamp(0.0, 10.0) as i64
}

pub fn apply_json_mapping(
    raw_json: &str,
    mapping: &JsonMappingSpec,
    default_source: &str,
    limit: usize,
) -> CwResult<Vec<MetaRecord>> {
    let root: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| CwError::Internal(format!("Invalid JSON from '{default_source}': {e}")))?;
    let Some(items) = get_by_path(&root, &mapping.items_path).and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items.iter().take(limit) {
        let title = extract_string_field(item, mapping.title.as_ref());
        if title.is_empty() {
            continue;
        }
        let id = {
            let v = extract_string_field(item, mapping.id.as_ref());
            if v.is_empty() { title.clone() } else { v }
        };
        let source = {
            let v = extract_string_field(item, mapping.source.as_ref());
            if v.is_empty() { default_source.to_string() } else { v }
        };
        out.push(MetaRecord {
            id,
            title,
            authors: extract_array_field(item, mapping.authors.as_ref()),
            url: extract_string_field(item, mapping.url.as_ref()),
            source,
            cover: extract_string_field(item, mapping.cover.as_ref()),
            description: extract_string_field(item, mapping.description.as_ref()),
            publisher: extract_string_field(item, mapping.publisher.as_ref()),
            published_date: extract_string_field(item, mapping.published_date.as_ref()),
            rating: extract_rating_field(item, mapping.rating.as_ref()),
            tags: extract_array_field(item, mapping.tags.as_ref()),
            languages: extract_array_field(item, mapping.languages.as_ref()),
        });
    }
    Ok(out)
}

fn execute_http_json(
    plugin: &LoadedPlugin,
    query: &str,
    api_key: &str,
    limit: usize,
) -> CwResult<Vec<MetaRecord>> {
    let req = plugin
        .manifest
        .request
        .as_ref()
        .ok_or_else(|| CwError::Internal(format!("Plugin '{}' missing request config", plugin.manifest.id)))?;
    let mapping = plugin
        .manifest
        .mapping
        .as_ref()
        .ok_or_else(|| CwError::Internal(format!("Plugin '{}' missing mapping config", plugin.manifest.id)))?;
    let url = render_url_template(req, query, api_key, limit, &plugin.manifest.config);
    let timeout = Duration::from_secs(plugin.manifest.timeout_secs.clamp(2, 60));
    let mut header_pairs: Vec<(&str, &str)> = req
        .headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    if !header_pairs.iter().any(|(k, _)| k.eq_ignore_ascii_case("accept")) {
        header_pairs.push(("Accept", "application/json"));
    }
    let resp = https_get_url(&url, &header_pairs, timeout)?;
    if !(200..300).contains(&resp.status) {
        let hint = req
            .status_hints
            .get(&resp.status.to_string())
            .map(|h| format!(" ({h})"))
            .unwrap_or_default();
        return Err(CwError::Internal(format!(
            "{} returned HTTP {}{}",
            plugin.manifest.name, resp.status, hint
        )));
    }
    apply_json_mapping(&resp.body_string(), mapping, &plugin.manifest.name, limit)
}

// ---------- Declarative `http_atom` engine (ported from Calibre's google.py) ----------

fn unescape_xml(raw: &str) -> String {
    let mut s = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    // Decode basic numeric entities (&#123; / &#x1A;)
    if s.contains("&#") {
        let re = Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap();
        s = re
            .replace_all(&s, |caps: &regex::Captures| {
                let tok = &caps[1];
                let code = if let Some(hex) = tok.strip_prefix('x') {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    tok.parse::<u32>().ok()
                };
                code.and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| caps[0].to_string())
            })
            .into_owned();
    }
    s
}

fn xml_tag_values(xml: &str, tag: &str) -> Vec<String> {
    let pat = format!(r"(?s)<{}(?:\s[^>]*)?>(.*?)</{}>", regex::escape(tag), regex::escape(tag));
    let Ok(re) = Regex::new(&pat) else {
        return Vec::new();
    };
    re.captures_iter(xml)
        .map(|c| unescape_xml(c[1].trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

fn xml_link_href(xml: &str, rel_value: &str) -> Option<String> {
    let re = Regex::new(r#"<link\s+([^>]*)/?>"#).ok()?;
    let rel_re = Regex::new(&format!(r#"rel=["']{}["']"#, regex::escape(rel_value))).ok()?;
    let href_re = Regex::new(r#"href=["']([^"']+)["']"#).ok()?;
    for caps in re.captures_iter(xml) {
        let attrs = &caps[1];
        if rel_re.is_match(attrs) {
            if let Some(hc) = href_re.captures(attrs) {
                return Some(unescape_xml(&hc[1]));
            }
        }
    }
    None
}

fn clean_google_comment(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Mirror Calibre's `pretty_google_books_comments` heuristic for run-on sentences
    if let Ok(re) = Regex::new(r#"([a-z)"”])(\.)([A-Z("“])"#) {
        re.replace_all(trimmed, "$1.\n\n$3").into_owned()
    } else {
        trimmed.to_string()
    }
}

fn upgrade_google_cover(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let cleaned = url.replace("http://", "https://").replace("&edge=curl", "");
    if let Ok(re) = Regex::new(r"zoom=\d+") {
        re.replace_all(&cleaned, "zoom=1").into_owned()
    } else {
        cleaned
    }
}

fn parse_atom_entry(xml: &str, source_name: &str) -> Option<MetaRecord> {
    let id_url = xml_tag_values(xml, "id").into_iter().next()?;
    let google_id = id_url.trim_end_matches('/').rsplit('/').next()?.to_string();
    if google_id.is_empty() {
        return None;
    }
    let dc_titles = xml_tag_values(xml, "dc:title");
    let atom_titles = xml_tag_values(xml, "title");
    let title = if !dc_titles.is_empty() {
        dc_titles.join(": ")
    } else {
        atom_titles.join(": ")
    };
    if title.is_empty() {
        return None;
    }
    let authors = xml_tag_values(xml, "dc:creator");
    let publisher = xml_tag_values(xml, "dc:publisher").into_iter().next().unwrap_or_default();
    let published_date = xml_tag_values(xml, "dc:date").into_iter().next().unwrap_or_default();
    let description = xml_tag_values(xml, "dc:description")
        .into_iter()
        .next()
        .map(|d| clean_google_comment(&d))
        .unwrap_or_default();
    let languages = xml_tag_values(xml, "dc:language")
        .into_iter()
        .take(2)
        .collect();
    let mut tags = Vec::new();
    for subj in xml_tag_values(xml, "dc:subject") {
        for part in subj.split('/') {
            let clean = part.trim().replace(',', ";");
            if !clean.is_empty() && !tags.contains(&clean) {
                tags.push(clean);
            }
        }
        if tags.len() >= 10 {
            tags.truncate(10);
            break;
        }
    }
    let cover = xml_link_href(xml, "http://schemas.google.com/books/2008/thumbnail")
        .map(|u| upgrade_google_cover(&u))
        .unwrap_or_else(|| {
            format!("https://books.google.com/books/content?id={google_id}&printsec=frontcover&img=1&zoom=1")
        });

    Some(MetaRecord {
        id: google_id.clone(),
        title,
        authors,
        url: format!("https://books.google.com/books?id={google_id}"),
        source: source_name.to_string(),
        cover,
        description,
        publisher,
        published_date,
        rating: 0,
        tags,
        languages,
    })
}

pub fn parse_atom_feed(xml: &str, source_name: &str, limit: usize) -> Vec<(MetaRecord, Option<String>)> {
    let Ok(re) = Regex::new(r"(?s)<entry(?:\s[^>]*)?>(.*?)</entry>") else {
        return Vec::new();
    };
    re.captures_iter(xml)
        .take(limit)
        .filter_map(|c| {
            let body = &c[1];
            let rec = parse_atom_entry(body, source_name)?;
            let self_url = xml_link_href(body, "self");
            Some((rec, self_url))
        })
        .collect()
}

fn execute_http_atom(
    plugin: &LoadedPlugin,
    query: &str,
    api_key: &str,
    limit: usize,
) -> CwResult<Vec<MetaRecord>> {
    let req = plugin
        .manifest
        .request
        .as_ref()
        .ok_or_else(|| CwError::Internal(format!("Plugin '{}' missing request config", plugin.manifest.id)))?;
    let compact: String = query.chars().filter(|c| c.is_ascii_digit()).collect();
    let is_isbn = query.trim().chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
        && (compact.len() == 10 || compact.len() == 13);
    let effective_query = if is_isbn && !req.isbn_query_template.is_empty() {
        req.isbn_query_template.replace("{isbn}", &compact)
    } else {
        query.trim().to_string()
    };

    let url = render_url_template(req, &effective_query, api_key, limit, &plugin.manifest.config);
    let timeout = Duration::from_secs(plugin.manifest.timeout_secs.clamp(2, 60));
    let header_pairs: Vec<(&str, &str)> = req
        .headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let resp = https_get_url(&url, &header_pairs, timeout)?;
    if !(200..300).contains(&resp.status) {
        return Err(CwError::Internal(format!(
            "{} returned HTTP {}",
            plugin.manifest.name, resp.status
        )));
    }
    let entries = parse_atom_feed(&resp.body_string(), &plugin.manifest.name, limit);
    if !req.fetch_details || entries.is_empty() {
        return Ok(entries.into_iter().map(|(r, _)| r).collect());
    }

    let source_name = plugin.manifest.name.as_str();
    let max_workers = req.max_workers.clamp(1, 6);
    let mut out = Vec::with_capacity(entries.len());
    for chunk in entries.chunks(max_workers) {
        let fetched: Vec<MetaRecord> = thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(base_rec, self_url)| {
                    let base = base_rec.clone();
                    let detail_url = self_url.clone();
                    s.spawn(move || {
                        if let Some(durl) = detail_url {
                            if let Ok(dresp) = https_get_url(&durl, &[], Duration::from_secs(8)) {
                                if (200..300).contains(&dresp.status) {
                                    if let Some(full) = parse_atom_entry(&dresp.body_string(), source_name) {
                                        return full;
                                    }
                                }
                            }
                        }
                        base
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        out.extend(fetched);
    }
    Ok(out)
}

// ---------- External binary / script `command` engine ----------

fn execute_command_plugin(
    plugin: &LoadedPlugin,
    query: &str,
    api_key: &str,
    limit: usize,
) -> CwResult<Vec<MetaRecord>> {
    let program = &plugin.manifest.command[0];
    let args = &plugin.manifest.command[1..];
    let timeout = Duration::from_secs(plugin.manifest.timeout_secs.clamp(2, 120));

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&plugin.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        CwError::Internal(format!(
            "Failed to start metadata plugin '{}' ({program}): {e}",
            plugin.manifest.id
        ))
    })?;

    let req = PluginRequest {
        action: "search",
        query: query.trim(),
        api_key: api_key.trim(),
        limit,
        config: &plugin.manifest.config,
    };
    let payload = serde_json::to_vec(&req)
        .map_err(|e| CwError::Internal(format!("Serialize plugin request failed: {e}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&payload);
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut out) = stdout_pipe {
            let _ = out.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut err) = stderr_pipe {
            let _ = err.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CwError::Internal(format!(
                        "Metadata plugin '{}' timed out after {}s",
                        plugin.manifest.id,
                        timeout.as_secs()
                    )));
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(CwError::Internal(format!(
                    "Waiting on metadata plugin '{}' failed: {e}",
                    plugin.manifest.id
                )));
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    let stderr_text = String::from_utf8_lossy(&stderr).trim().to_string();

    if !status.success() {
        let msg = if stderr_text.is_empty() {
            format!(
                "Metadata plugin '{}' exited with status {status}",
                plugin.manifest.id
            )
        } else {
            format!(
                "Metadata plugin '{}' failed: {stderr_text}",
                plugin.manifest.id
            )
        };
        return Err(CwError::Internal(msg));
    }

    parse_plugin_output(&String::from_utf8_lossy(&stdout), &plugin.manifest.name)
}

/// Run a single plugin (declarative JSON, declarative Atom XML, or standalone executable binary).
pub fn execute_plugin(
    plugin: &LoadedPlugin,
    query: &str,
    api_key: &str,
    limit: usize,
) -> CwResult<Vec<MetaRecord>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    match plugin.manifest.engine {
        PluginEngine::HttpJson => execute_http_json(plugin, query, api_key, limit),
        PluginEngine::HttpAtom => execute_http_atom(plugin, query, api_key, limit),
        PluginEngine::Command => execute_command_plugin(plugin, query, api_key, limit),
    }
}

pub fn parse_plugin_output(raw: &str, default_source: &str) -> CwResult<Vec<MetaRecord>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        let arr: Vec<TolerantMetaRecord> = serde_json::from_str(trimmed).map_err(|e| {
            CwError::Internal(format!("Invalid JSON array from plugin '{default_source}': {e}"))
        })?;
        return Ok(arr
            .into_iter()
            .filter_map(|r| r.into_meta_record(default_source))
            .collect());
    }
    let obj: PluginResponseObj = serde_json::from_str(trimmed).map_err(|e| {
        CwError::Internal(format!("Invalid JSON object from plugin '{default_source}': {e}"))
    })?;
    if let Some(err) = obj.error.filter(|s| !s.trim().is_empty()) {
        if obj.items.is_empty() {
            return Err(CwError::Internal(format!("{default_source}: {err}")));
        }
    }
    Ok(obj
        .items
        .into_iter()
        .filter_map(|r| r.into_meta_record(default_source))
        .collect())
}

fn command_binary_missing(plugin: &LoadedPlugin) -> bool {
    if plugin.manifest.engine != PluginEngine::Command {
        return false;
    }
    let Some(program) = plugin.manifest.command.first() else {
        return true;
    };
    if program.starts_with("./") || program.starts_with("../") || Path::new(program).is_absolute() {
        let full = if Path::new(program).is_absolute() {
            PathBuf::from(program)
        } else {
            plugin.dir.join(program)
        };
        return !full.is_file();
    }
    false
}

/// Dispatch metadata search to hot-reloaded plugins (declarative JSON/Atom or standalone Rust binaries).
/// Returns `None` when no matching plugin exists (or a built-in scraper binary hasn't been compiled yet)
/// so the caller can fall back seamlessly to built-in Rust providers.
pub fn search_via_plugins(
    provider: &str,
    query: &str,
    api_key: &str,
) -> Option<CwResult<Vec<MetaRecord>>> {
    let mut keys = HashMap::new();
    let trimmed = api_key.trim();
    if !trimmed.is_empty() {
        keys.insert("*".to_string(), trimmed.to_string());
    }
    search_via_plugins_with_keys(provider, query, &keys, &HashSet::new())
}

/// Dispatch metadata search to hot-reloaded plugins with per-provider API keys and disabled overrides.
/// `api_keys` looks up by normalized plugin id (`p.manifest.id`), falling back to `"*"` if present.
pub fn search_via_plugins_with_keys(
    provider: &str,
    query: &str,
    api_keys: &HashMap<String, String>,
    disabled_override: &HashSet<String>,
) -> Option<CwResult<Vec<MetaRecord>>> {
    let plugins = discover_plugins();
    if plugins.is_empty() {
        return None;
    }
    let key_for = |id: &str| -> String {
        if let Some(v) = api_keys.get(id).filter(|s| !s.trim().is_empty()) {
            return v.trim().to_string();
        }
        if id == "google_atom" || id == "google_books" {
            if let Some(v) = api_keys.get("google").filter(|s| !s.trim().is_empty()) {
                return v.trim().to_string();
            }
            if let Some(v) = api_keys.get("google_books").filter(|s| !s.trim().is_empty()) {
                return v.trim().to_string();
            }
            if let Some(v) = api_keys.get("google_atom").filter(|s| !s.trim().is_empty()) {
                return v.trim().to_string();
            }
        }
        api_keys
            .get("*")
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };

    let key = normalize_provider_key(provider);
    if key == "all" {
        let targets: Vec<(&LoadedPlugin, String)> = plugins
            .iter()
            .filter(|p| {
                p.manifest.enabled
                    && p.manifest.include_in_all
                    && !disabled_override.contains(&p.manifest.id)
                    && !command_binary_missing(p)
            })
            .filter_map(|p| {
                let k = key_for(&p.manifest.id);
                if p.manifest.requires_api_key && k.is_empty() {
                    None
                } else {
                    Some((p, k))
                }
            })
            .collect();
        if targets.is_empty() {
            return None;
        }
        let mut items = Vec::new();
        let mut errs = Vec::new();
        let results: Vec<(&str, CwResult<Vec<MetaRecord>>)> = thread::scope(|s| {
            let handles: Vec<_> = targets
                .into_iter()
                .map(|(p, k)| {
                    let name = p.manifest.name.as_str();
                    let h = s.spawn(move || execute_plugin(p, query, &k, 10));
                    (name, h)
                })
                .collect();
            handles
                .into_iter()
                .map(|(name, h)| {
                    let res = h
                        .join()
                        .unwrap_or_else(|_| Err(CwError::Internal("Plugin thread panicked".into())));
                    (name, res)
                })
                .collect()
        });
        for (name, res) in results {
            match res {
                Ok(mut list) => items.append(&mut list),
                Err(e) => errs.push(format!("{name}: {e}")),
            }
        }
        if items.is_empty() && !errs.is_empty() {
            return Some(Err(CwError::Internal(errs.join(" | "))));
        }
        return Some(Ok(items));
    }

    let plugin = match_plugin(&plugins, &key)?;
    if !plugin.manifest.enabled || disabled_override.contains(&plugin.manifest.id) {
        return Some(Err(CwError::Internal(format!(
            "Metadata plugin '{}' is disabled",
            plugin.manifest.id
        ))));
    }
    if command_binary_missing(plugin) {
        if matches!(plugin.manifest.id.as_str(), "amazon" | "scholar") {
            // Seamlessly fall back to built-in Rust implementation until standalone binary is built.
            return None;
        }
        return Some(Err(CwError::Internal(format!(
            "Metadata plugin binary not found for '{}' — run metadata_plugins/build-plugins.sh",
            plugin.manifest.id
        ))));
    }
    let eff_key = key_for(&plugin.manifest.id);
    if plugin.manifest.requires_api_key && eff_key.is_empty() {
        return Some(Err(CwError::Internal(format!(
            "Metadata plugin '{}' requires an API key",
            plugin.manifest.name
        ))));
    }
    Some(execute_plugin(plugin, query, &eff_key, 12))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_plugin_output_object_and_array() {
        let obj = r#"{"items":[{"title":"Dune","authors":["Frank Herbert"],"rating":9}]}"#;
        let parsed = parse_plugin_output(obj, "TestSrc").unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Dune");
        assert_eq!(parsed[0].source, "TestSrc");
        assert_eq!(parsed[0].id, "Dune");
        assert_eq!(parsed[0].rating, 9);

        let arr = r#"[{"id":"1","title":"Hyperion"}]"#;
        let parsed_arr = parse_plugin_output(arr, "ArrSrc").unwrap();
        assert_eq!(parsed_arr.len(), 1);
        assert_eq!(parsed_arr[0].id, "1");
        assert_eq!(parsed_arr[0].source, "ArrSrc");
    }

    #[test]
    fn test_apply_json_mapping_openlibrary() {
        let sample = r#"{"docs":[{"key":"/works/OL1W","title":"Dune","author_name":["Frank Herbert"],"publisher":["Chilton"],"first_publish_year":1965,"cover_i":12345,"ratings_average":4.5,"subject":["Sci-Fi"],"language":["eng"],"first_sentence":["A beginning."]}]}"#;
        let mapping: JsonMappingSpec = serde_json::from_str(
            r#"{
                "items_path": "docs",
                "id": {"path": "key", "fallback_path": "title"},
                "title": {"path": "title"},
                "authors": {"path": "author_name", "as_array": true},
                "url": {"path": "key", "template": "https://openlibrary.org{value}"},
                "cover": {"path": "cover_i", "template": "https://covers.openlibrary.org/b/id/{value}-L.jpg"},
                "description": {"path": "first_sentence", "first_if_array": true},
                "publisher": {"path": "publisher", "first_if_array": true},
                "published_date": {"path": "first_publish_year"},
                "rating": {"path": "ratings_average", "scale": 2.0},
                "tags": {"path": "subject", "as_array": true, "limit": 8},
                "languages": {"path": "language", "as_array": true, "limit": 3}
            }"#,
        )
        .unwrap();
        let res = apply_json_mapping(sample, &mapping, "Open Library", 10).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].cover, "https://covers.openlibrary.org/b/id/12345-L.jpg");
        assert_eq!(res[0].rating, 9);
        assert_eq!(res[0].description, "A beginning.");
    }

    #[test]
    fn test_parse_atom_feed() {
        let xml = r#"<feed><entry>
            <id>http://www.google.com/books/feeds/volumes/abc123</id>
            <title type="text">Dune</title>
            <dc:creator>Frank Herbert</dc:creator>
            <dc:publisher>Penguin</dc:publisher>
            <dc:date>1965</dc:date>
            <dc:subject>Fiction / Sci-Fi</dc:subject>
            <dc:description>First sentence.Second sentence</dc:description>
            <dc:language>en</dc:language>
            <link rel="http://schemas.google.com/books/2008/thumbnail" href="http://books.google.com/books/content?id=abc123&amp;zoom=5&amp;edge=curl"/>
            <link rel="self" href="https://www.google.com/books/feeds/volumes/abc123"/>
        </entry></feed>"#;
        let items = parse_atom_feed(xml, "Google Books (Atom)", 10);
        assert_eq!(items.len(), 1);
        let (rec, self_url) = &items[0];
        assert_eq!(rec.id, "abc123");
        assert_eq!(rec.publisher, "Penguin");
        assert_eq!(rec.tags, vec!["Fiction", "Sci-Fi"]);
        assert_eq!(rec.description, "First sentence.\n\nSecond sentence");
        assert!(rec.cover.starts_with("https://") && rec.cover.contains("zoom=1") && !rec.cover.contains("edge=curl"));
        assert_eq!(self_url.as_deref(), Some("https://www.google.com/books/feeds/volumes/abc123"));
    }

    #[test]
    fn test_normalize_provider_key() {
        assert_eq!(normalize_provider_key("Open Library"), "openlibrary");
        assert_eq!(normalize_provider_key("Google Books"), "google");
        assert_eq!(normalize_provider_key("google_atom"), "google_atom");
    }

    #[test]
    fn test_apply_json_mapping_itunes_and_ibdb_transforms() {
        let itunes_sample = r#"{"results":[{"trackId":597944491,"trackName":"Dune","artistName":"Frank Herbert","trackViewUrl":"https://books.apple.com/us/book/dune/id597944491?uo=4","artworkUrl100":"https://is1-ssl.mzstatic.com/image/thumb/a/9781101658055.d.jpg/100x100bb.jpg","releaseDate":"1975-09-01T07:00:00Z","averageUserRating":4.5,"genres":["Science Fiction","Books","Classics"],"description":"<b>Classic</b> novel.<br /><br />Set on Arrakis."}]}"#;
        let manifest_itunes: PluginManifest = serde_json::from_str(
            include_str!("../../../metadata_plugins/itunes/manifest.json"),
        )
        .unwrap();
        let res = apply_json_mapping(
            itunes_sample,
            manifest_itunes.mapping.as_ref().unwrap(),
            "Apple Books",
            10,
        )
        .unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "597944491");
        assert_eq!(res[0].published_date, "1975-09-01");
        assert_eq!(res[0].url, "https://books.apple.com/us/book/dune/id597944491");
        assert!(res[0].cover.ends_with("/600x600bb.jpg"));
        assert_eq!(res[0].rating, 9);
        assert_eq!(res[0].tags, vec!["Science Fiction", "Classics"]);
        assert_eq!(res[0].description, "Classic novel.\n\nSet on Arrakis.");

        let ibdb_sample = r#"{"books":[{"id":"abc-123","title":"Dune","authors":[{"name":"Frank Herbert"}],"publisher":"Ace","publicationDate":"1990-09-01","image":{"url":"https://images.isbndb.com/covers/1.jpg"},"synopsis":"Line 1&lt;br/&gt;Line 2"}]}"#;
        let manifest_ibdb: PluginManifest = serde_json::from_str(
            include_str!("../../../metadata_plugins/ibdb/manifest.json"),
        )
        .unwrap();
        let res2 = apply_json_mapping(
            ibdb_sample,
            manifest_ibdb.mapping.as_ref().unwrap(),
            "IBDb",
            10,
        )
        .unwrap();
        assert_eq!(res2.len(), 1);
        assert_eq!(res2[0].authors, vec!["Frank Herbert"]);
        assert_eq!(res2[0].url, "https://ibdb.dev/book/abc-123");
        assert_eq!(res2[0].cover, "https://images.isbndb.com/covers/1.jpg");
        assert_eq!(res2[0].description, "Line 1\nLine 2");

        let gr_sample = r#"[{"imageUrl":"https://i.gr-assets.com/images/S/compressed.photo.goodreads.com/books/1555447414i/44767458._SY75_.jpg","bookId":"44767458","bookUrl":"/book/show/44767458-dune","title":"Dune (Dune, #1)","bookTitleBare":"Dune","avgRating":"4.29","author":{"id":58,"name":"Frank Herbert"},"description":{"html":"Set on the desert planet <b>Arrakis</b> &amp; Paul Atreides."}}]"#;
        let manifest_gr: PluginManifest = serde_json::from_str(
            include_str!("../../../metadata_plugins/goodreads/manifest.json"),
        )
        .unwrap();
        let res3 = apply_json_mapping(
            gr_sample,
            manifest_gr.mapping.as_ref().unwrap(),
            "Goodreads",
            10,
        )
        .unwrap();
        assert_eq!(res3.len(), 1);
        assert_eq!(res3[0].id, "44767458");
        assert_eq!(res3[0].title, "Dune");
        assert_eq!(res3[0].authors, vec!["Frank Herbert"]);
        assert_eq!(res3[0].url, "https://www.goodreads.com/book/show/44767458-dune");
        assert_eq!(
            res3[0].cover,
            "https://i.gr-assets.com/images/S/compressed.photo.goodreads.com/books/1555447414i/44767458.jpg"
        );
        assert_eq!(res3[0].rating, 9);
        assert_eq!(res3[0].description, "Set on the desert planet Arrakis & Paul Atreides.");
    }
}
