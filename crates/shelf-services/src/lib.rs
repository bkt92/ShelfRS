pub mod gdrive;
pub mod gmail;
pub mod http_client;
pub mod kobo_sync_token;
pub mod ldap;
pub mod metadata;
pub mod metadata_plugins;
pub mod oauth;
pub mod opf;
pub mod smtp;
pub mod updater;
pub mod worker;

pub use gdrive::md5_hex;
pub use gmail::{
    build_gmail_auth_url, exchange_gmail_code, send_gmail_oauth, GmailOAuthExchange, GmailToken,
    GMAIL_SCOPES,
};
pub use http_client::{https_request, HttpsResponse};
pub use kobo_sync_token::SyncToken;
pub use ldap::{ldap_bind_dn, ldap_simple_bind, LdapConfig};
pub use metadata::{
    search_google_books, search_metadata_provider, search_metadata_provider_with_keys, MetaRecord,
};
pub use metadata_plugins::{
    list_metadata_providers, resolve_plugins_dir, search_via_plugins_with_keys,
    MetadataProviderInfo,
};
pub use opf::{generate_opf_xml, OpfMetadata};
pub use smtp::{send_smtp_email, EmailAttachment, SmtpConfig};
pub use updater::{check_github_update, UpdateStatus};
pub use worker::{TaskInfo, TaskStatus, TaskWorker};
