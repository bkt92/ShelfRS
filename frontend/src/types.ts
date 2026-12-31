export const ROLE = {
  ADMIN: 1,
  DOWNLOAD: 2,
  UPLOAD: 4,
  EDIT: 8,
  PASSWD: 16,
  ANONYMOUS: 32,
  EDIT_SHELFS: 64,
  DELETE_BOOKS: 128,
  VIEWER: 256,
} as const;

export const hasRole = (user: User | null, flag: number): boolean =>
  !!user && (user.role & flag) === flag;

export interface User {
  id: number;
  name: string;
  email: string;
  role: number;
  kindle_mail: string;
  locale: string;
  sidebar_view: number;
  default_language: string;
  denied_tags: string;
  allowed_tags: string;
  is_child?: boolean;
  check_uploads?: boolean;
}

export interface LibraryInfo {
  id: number;
  name: string;
  icon: string;
  kind: 'own' | 'shared' | 'person';
  is_private: boolean;
  can_change: boolean;
  asks?: boolean;
}

export interface NamedItem {
  id: number;
  name: string;
  count: number;
}

export interface BookFormat {
  id: number;
  format: string;
  uncompressed_size: number;
  name: string;
}

export interface BookIdentifier {
  id_type: string;
  val: string;
}

export interface Book {
  id: number;
  title: string;
  sort: string;
  author_sort: string;
  timestamp: string;
  pubdate: string;
  series_index: number;
  isbn: string;
  lccn?: string;
  uuid: string;
  has_cover: boolean;
  last_modified: string;
  authors: NamedItem[];
  tags: NamedItem[];
  series: NamedItem | null;
  publishers: NamedItem[];
  languages: string[];
  rating: number | null;
  comments: string | null;
  formats: BookFormat[];
  identifiers?: BookIdentifier[];
}

export interface Shelf {
  id: number;
  uuid: string;
  name: string;
  is_public: boolean;
  user_id: number;
  kobo_sync: boolean;
}

export interface OidcPublicInfo {
  enabled: boolean;
  provider_name: string;
  hide_password_login: boolean;
}

export interface OidcConfig {
  enabled: boolean;
  provider_name: string;
  issuer_url: string;
  authorization_url: string;
  token_url: string;
  userinfo_url: string;
  client_id: string;
  has_client_secret: boolean;
  redirect_uri_override: string;
  callback_url: string;
  scopes: string;
  username_claim: string;
  email_claim: string;
  groups_claim: string;
  admin_group: string;
  allowed_group: string;
  auto_create_user: boolean;
  use_pkce: boolean;
  token_auth_method: 'client_secret_basic' | 'client_secret_post';
  hide_password_login: boolean;
}

export interface AppInfo {
  title: string;
  public_url?: string;
  version: string;
  theme: number;
  books_per_page: number;
  anon_browse: boolean;
  uploading: boolean;
  public_reg: boolean;
  remote_login: boolean;
  kobo_sync: boolean;
  mail_configured: boolean;
  db_configured: boolean;
  default_locale: string;
  upload_formats: string;
  default_convert_engine?: 'auto' | 'calibre' | 'boko';
  oidc?: OidcPublicInfo;
}

export interface DbStats {
  books: number;
  authors: number;
  tags: number;
  series: number;
  publishers?: number;
  languages?: number;
}

export interface BootstrapData {
  info: AppInfo;
  user: User | null;
  shelves: Shelf[];
  stats: DbStats | null;
  read_ids: number[];
  archived_ids: number[];
  libraries?: LibraryInfo[];
  library_targets?: LibraryInfo[];
  default_library?: number | null;
  default_library_view?: 'own' | 'all';
  library_offers?: number;
  child_uploads_pending?: number;
  uploads_checked?: boolean;
  personal_libraries_enabled?: boolean;
  csrf_token: string;
}

export interface CatalogResponse {
  items: Book[];
  page: number;
  per_page: number;
  total: number;
  pages: number;
  reading_progress?: Record<string, number>;
}

export interface FacetItem {
  id: number | string;
  name: string;
  code?: string;
  count: number;
}

export interface TaskInfo {
  id: string;
  user: string;
  name: string;
  message: string;
  status: string;
  progress: number;
  start_time: string;
  end_time: string | null;
}

export interface SafeConfig {
  [key: string]: string | number | boolean;
  mail_server: string;
  mail_port: number;
  mail_use_ssl: number;
  mail_login: string;
  mail_from: string;
  mail_server_type: number;
  mail_gmail_token: string;
  mail_configured: boolean;
  config_calibre_dir: string;
  config_calibre_split: boolean;
  config_calibre_split_dir: string;
  config_port: number;
  config_external_port: number;
  config_certfile: string;
  config_keyfile: string;
  config_trustedhosts: string;
  config_calibre_web_title: string;
  public_url: string;
  config_books_per_page: number;
  config_random_books: number;
  config_authors_max: number;
  config_read_column: number;
  config_restricted_column: number;
  config_title_regex: string;
  config_theme: number;
  config_uploading: boolean;
  config_anonbrowse: boolean;
  config_public_reg: boolean;
  config_remote_login: boolean;
  config_kobo_sync: boolean;
  config_kobo_proxy: boolean;
  config_kobo_sync_limit: number;
  config_default_role: number;
  config_default_language: string;
  config_default_locale: string;
  config_googlebooks_api_key: string;
  config_login_type: number;
  config_binariesdir: string;
  config_converterpath: string;
  config_kepubifypath: string;
  config_rarfile_location: string;
  default_convert_engine: 'auto' | 'calibre' | 'boko';
  kosync_enabled: boolean;
  config_upload_formats: string;
  config_unicode_filename: boolean;
  config_embed_metadata: boolean;
  config_check_extensions: boolean;
  config_ratelimiter: boolean;
  config_password_policy: boolean;
  config_password_min_length: number;
  config_password_number: boolean;
  config_password_lower: boolean;
  config_password_upper: boolean;
  config_password_special: boolean;
  config_allow_reverse_proxy_header_login: boolean;
  config_reverse_proxy_login_header_name: string;
  config_reverse_proxy_trusted_ips: string;
  config_ldap_provider_url: string;
  config_ldap_port: number;
  config_ldap_encryption: number;
  config_ldap_dn: string;
  config_ldap_user_object: string;
  config_ldap_serv_username: string;
  config_ldap_group_name: string;
  config_ldap_group_members_field: string;
  config_ldap_openldap: boolean;
  schedule_start_time: number;
  schedule_duration: number;
  schedule_generate_book_covers: boolean;
  schedule_generate_series_covers: boolean;
  schedule_reconnect: boolean;
  schedule_metadata_backup: boolean;
  db_configured: boolean;
}

export interface AdminOverview {
  version: string;
  engine: string;
  memory_mb: number;
  stats: DbStats | null;
  users_count: number;
  users: User[];
  config: SafeConfig;
  tasks_count: number;
  default_admin_password?: boolean;
}

export interface Toast {
  id: number;
  kind: 'success' | 'error' | 'info';
  message: string;
}
