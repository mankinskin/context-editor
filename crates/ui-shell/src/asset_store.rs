//! Cross-platform `StorageBackend` & `AssetStore` for persistent `.svob`
//! blueprints and `.ctxscene` scenes (Task 1B.8b).
//!
//! - **Native:** resolves relative URIs (e.g. `"blueprints/gothic_watchtower.svob"`)
//!   directly against the workspace `assets/` directory via `std::fs`, with an
//!   in-memory overlay for session edits and optional shipped fallback bytes.
//! - **Web (`wasm32`):** serves shipped `assets/` files (copied into `dist/assets/`
//!   by Trunk and registered for synchronous Frame-1 lookup) plus a writable
//!   in-memory overlay for session-authored/imported `.svob` and `.ctxscene`
//!   files (paired with `file_io` Blob download / `<input type="file">` upload).

use std::collections::{
    BTreeSet,
    HashMap,
};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{
    Path,
    PathBuf,
};

use bevy::prelude::Resource;

/// Minimal cross-platform byte storage interface for relative asset URIs.
pub trait StorageBackend: Send + Sync {
    fn read_bytes(&self, uri: &str) -> Result<Vec<u8>, String>;
    fn write_bytes(&mut self, uri: &str, bytes: &[u8]) -> Result<String, String>;
    fn exists(&self, uri: &str) -> bool;
    fn list(&self, prefix: &str) -> Vec<String>;
}

/// Validate a relative forward-slash asset URI (rejects empty paths, leading
/// `/`, Windows drive/scheme colons, backslashes, and `.` / `..` segments).
pub fn is_valid_relative_uri(uri: &str) -> bool {
    if uri.is_empty()
        || uri.starts_with('/')
        || uri.contains('\\')
        || uri.contains(':')
    {
        return false;
    }
    uri.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Build a sanitized relative asset URI such as
/// `"blueprints/gothic_watchtower.svob"`.
pub fn slugify_asset_uri(dir: &str, name: &str, ext: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut prev_sep = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('_');
            prev_sep = true;
        }
    }
    while slug.ends_with('_') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("asset");
    }
    let dir = dir.trim_matches('/');
    let ext = ext.trim_start_matches('.');
    if dir.is_empty() {
        format!("{slug}.{ext}")
    } else {
        format!("{dir}/{slug}.{ext}")
    }
}

/// Auto-discover the workspace `assets/` directory on Native whether launched
/// from the repo root or from inside `apps/<app>/`.
#[cfg(not(target_arch = "wasm32"))]
pub fn discover_workspace_assets_dir() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    for candidate in [
        cwd.join("assets"),
        cwd.join("../assets"),
        cwd.join("../../assets"),
    ] {
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

/// Shared Bevy resource providing read/write/list access to `.svob` blueprints
/// and `.ctxscene` scenes across Native and `wasm32`.
#[derive(Resource, Default, Clone)]
pub struct AssetStore {
    #[cfg(not(target_arch = "wasm32"))]
    root: Option<PathBuf>,
    overlay: HashMap<String, Vec<u8>>,
    shipped: HashMap<String, &'static [u8]>,
}

impl AssetStore {
    /// Create an `AssetStore` backed by the auto-discovered workspace `assets/`
    /// directory on Native, or an in-memory/shipped store on `wasm32`.
    pub fn new_workspace() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            root: discover_workspace_assets_dir(),
            overlay: HashMap::new(),
            shipped: HashMap::new(),
        }
    }

    /// Create an `AssetStore` rooted at a specific directory (Native only).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(root.into()),
            overlay: HashMap::new(),
            shipped: HashMap::new(),
        }
    }

    /// Create a pure in-memory `AssetStore` (ideal for isolated unit tests).
    pub fn new_memory() -> Self {
        Self::default()
    }

    /// Return the resolved Native filesystem root, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn root_dir(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Register a shipped static asset byte slice from `assets/` (used on
    /// `wasm32` for instant Frame-1 access and as a fallback on Native when
    /// launched outside the workspace).
    pub fn register_shipped(
        &mut self,
        uri: impl Into<String>,
        bytes: &'static [u8],
    ) {
        let uri = uri.into();
        if is_valid_relative_uri(&uri) {
            self.shipped.insert(uri, bytes);
        }
    }

    /// List all known URIs under `prefix` ending with `.ext` (e.g. `"svob"`).
    pub fn list_with_extension(&self, prefix: &str, ext: &str) -> Vec<String> {
        let dot_ext = format!(".{}", ext.trim_start_matches('.'));
        self.list(prefix)
            .into_iter()
            .filter(|u| u.ends_with(&dot_ext))
            .collect()
    }
}

impl StorageBackend for AssetStore {
    fn read_bytes(&self, uri: &str) -> Result<Vec<u8>, String> {
        if !is_valid_relative_uri(uri) {
            return Err(format!("invalid asset URI: '{uri}'"));
        }
        if let Some(bytes) = self.overlay.get(uri) {
            return Ok(bytes.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(root) = &self.root {
            let full = root.join(uri);
            if full.is_file() {
                return std::fs::read(&full)
                    .map_err(|e| format!("failed to read {}: {e}", full.display()));
            }
        }
        if let Some(bytes) = self.shipped.get(uri) {
            return Ok((*bytes).to_vec());
        }
        Err(format!("asset not found: '{uri}'"))
    }

    fn write_bytes(&mut self, uri: &str, bytes: &[u8]) -> Result<String, String> {
        if !is_valid_relative_uri(uri) {
            return Err(format!("invalid asset URI: '{uri}'"));
        }
        self.overlay.insert(uri.to_string(), bytes.to_vec());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(root) = &self.root {
            let full = root.join(uri);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create {}: {e}", parent.display())
                })?;
            }
            std::fs::write(&full, bytes).map_err(|e| {
                format!("failed to write {}: {e}", full.display())
            })?;
            return Ok(format!("wrote {}", full.display()));
        }
        Ok(format!("stored {uri} in session asset store"))
    }

    fn exists(&self, uri: &str) -> bool {
        if !is_valid_relative_uri(uri) {
            return false;
        }
        if self.overlay.contains_key(uri) {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(root) = &self.root {
            if root.join(uri).is_file() {
                return true;
            }
        }
        self.shipped.contains_key(uri)
    }

    fn list(&self, prefix: &str) -> Vec<String> {
        let clean_prefix = prefix.trim_matches('/');
        let mut results: BTreeSet<String> = BTreeSet::new();
        let matches_prefix = |u: &str| {
            clean_prefix.is_empty()
                || u == clean_prefix
                || u.starts_with(&format!("{clean_prefix}/"))
        };

        for k in self.overlay.keys() {
            if matches_prefix(k) {
                results.insert(k.clone());
            }
        }
        for k in self.shipped.keys() {
            if matches_prefix(k) {
                results.insert(k.clone());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(root) = &self.root {
            let start = if clean_prefix.is_empty() {
                root.clone()
            } else {
                root.join(clean_prefix)
            };
            collect_disk_uris(root, &start, &mut results);
        }

        results.into_iter().collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_disk_uris(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_disk_uris(root, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let uri = rel.to_string_lossy().replace('\\', "/");
                if is_valid_relative_uri(&uri) {
                    out.insert(uri);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_store_rejects_traversal_and_resolves_overlay_over_shipped() {
        let mut store = AssetStore::new_memory();
        store.register_shipped("blueprints/crate.svob", b"old-bytes");
        assert_eq!(
            store.read_bytes("blueprints/crate.svob").unwrap(),
            b"old-bytes"
        );
        assert!(store.read_bytes("../secret.svob").is_err());
        assert!(store.write_bytes("/abs/path.svob", b"x").is_err());

        store
            .write_bytes("blueprints/crate.svob", b"new-bytes")
            .unwrap();
        assert_eq!(
            store.read_bytes("blueprints/crate.svob").unwrap(),
            b"new-bytes"
        );
        assert_eq!(
            store.list_with_extension("blueprints", "svob"),
            vec!["blueprints/crate.svob".to_string()]
        );
    }

    #[test]
    fn slugify_asset_uri_normalizes_names() {
        assert_eq!(
            slugify_asset_uri("blueprints", "Gothic Watchtower #1!", "svob"),
            "blueprints/gothic_watchtower_1.svob"
        );
    }
}
