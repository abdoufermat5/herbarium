//! Herbarium core: the vault kernel (plain `.html` + `.json` files indexed in
//! SQLite), the extension API, and the built-in features. Front ends (the
//! desktop app, the MCP server) run everything through [`Host::call`].

pub mod assets;
pub(crate) mod builtin;
pub mod content;
pub mod deps;
pub mod extension;
mod host;
pub mod importer;
pub mod libs;
pub mod lock;
pub mod markdown;
pub mod models;
pub mod query;
pub mod react;
pub mod readability;
pub mod reserved;
pub mod rewrite;
pub mod store;
pub mod time;
pub mod vault;

pub use builtin::{
    Highlight, SCRIPT_HOSTS, STYLE_HOSTS, VaultHighlight, import_key, kroki_url, page_storage_value,
};
pub use extension::{Caller, Ctx, Event, Extension, OpResult, Operation, Registry, events};
pub use host::Host;
