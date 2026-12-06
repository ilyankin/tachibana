//! Browser SQLite VFS backends: OPFS `sahpool` with automatic capacity scaling and MemVFS fallback.

use std::{fmt, io, sync::Arc};

use sqlite_wasm_rs::{
    WasmOsCallback,
    vfs::{VfsFilesManager, memvfs::MemVfsUtil},
};
use sqlite_wasm_vfs::sahpool::{self, OpfsSAHPoolCfgBuilder, OpfsSAHPoolUtil};
use tachibana::{FileStore, HostStore};
use wasm_bindgen::JsValue;

use crate::error::storage_error;

/// Default initial number of OPFS sync access handle slots allocated on first open.
pub(crate) const DEFAULT_INITIAL_CAPACITY: usize = 16;

/// Minimum free OPFS pool slots ensured before starting an import (staging snapshot + journals).
const MIN_FREE_IMPORT_SLOTS: usize = 4;

/// Active storage backend paired with a [`HostStore`].
pub(crate) enum StorageBackend {
    Opfs {
        directory: String,
        pool: OpfsSAHPoolUtil,
    },
    Memory,
}

impl StorageBackend {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Opfs { .. } => "opfs",
            Self::Memory => "memory",
        }
    }

    pub(crate) fn directory(&self) -> Option<&str> {
        match self {
            Self::Opfs { directory, .. } => Some(directory.as_str()),
            Self::Memory => None,
        }
    }

    pub(crate) fn pool_stats(&self) -> (Option<u32>, Option<u32>) {
        match self {
            Self::Opfs { pool, .. } => {
                let capacity = u32::try_from(pool.capacity()).ok();
                let count = pool.len().ok().and_then(|n| u32::try_from(n).ok());
                (capacity, count)
            }
            Self::Memory => (None, None),
        }
    }

    /// Expands the OPFS pool when fewer than `MIN_FREE_IMPORT_SLOTS` remain unused.
    pub(crate) async fn ensure_import_capacity(&self) -> Result<(), JsValue> {
        let Self::Opfs { pool, .. } = self else {
            return Ok(());
        };
        let used = pool.len().map_err(|e| storage_error(e.to_string()))?;
        let required = used.saturating_add(MIN_FREE_IMPORT_SLOTS);
        if pool.capacity() < required {
            pool.ensure_capacity(required)
                .await
                .map_err(|e| storage_error(e.to_string()))?;
        }
        Ok(())
    }

    /// Releases all open OPFS sync access handles so another tab can acquire the directory immediately.
    pub(crate) fn pause(&self) -> Result<(), JsValue> {
        let Self::Opfs { pool, .. } = self else {
            return Ok(());
        };
        if !pool.is_paused() && !pool.is_uninstalled() {
            pool.pause().map_err(|e| storage_error(e.to_string()))?;
        }
        Ok(())
    }
}

struct OpfsFiles(OpfsSAHPoolUtil);

impl fmt::Debug for OpfsFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpfsFiles")
    }
}

impl FileStore for OpfsFiles {
    fn path(&self, name: &str) -> String {
        name.to_owned()
    }

    fn exists(&self, name: &str) -> io::Result<bool> {
        self.0.contains(name).map_err(io::Error::other)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        self.0.remove(name).map(drop).map_err(io::Error::other)
    }

    fn list(&self) -> io::Result<Vec<String>> {
        self.0.names().map_err(io::Error::other)
    }
}

#[derive(Debug)]
struct MemoryFiles;

#[allow(unsafe_code)]
fn mem_vfs() -> Option<MemVfsUtil> {
    // SAFETY: `wasm32-unknown-unknown` without `atomics` (enforced in lib.rs) executes on a single thread.
    unsafe { MemVfsUtil::get() }.ok()
}

impl FileStore for MemoryFiles {
    fn path(&self, name: &str) -> String {
        name.to_owned()
    }

    fn exists(&self, name: &str) -> io::Result<bool> {
        Ok(mem_vfs().is_some_and(|vfs| {
            let Ok(found) = vfs.contains(name);
            found
        }))
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        if let Some(vfs) = mem_vfs() {
            let Ok(_) = vfs.remove(name);
        }
        Ok(())
    }

    fn list(&self) -> io::Result<Vec<String>> {
        Ok(mem_vfs().map_or_else(Vec::new, |vfs| {
            let Ok(names) = vfs.names();
            names
        }))
    }
}

/// Opens an OPFS `sahpool` VFS rooted at `directory` and installs it as SQLite's default VFS.
pub(crate) async fn open_opfs(
    directory: &str,
    initial_capacity: usize,
) -> Result<(HostStore, StorageBackend), JsValue> {
    let config = OpfsSAHPoolCfgBuilder::new()
        .directory(directory)
        .initial_capacity(initial_capacity.max(DEFAULT_INITIAL_CAPACITY))
        .build();
    let pool = sahpool::install::<WasmOsCallback>(&config, true)
        .await
        .map_err(|e| storage_error(e.to_string()))?;
    #[expect(
        clippy::arc_with_non_send_sync,
        reason = "single-threaded wasm32-unknown-unknown without atomics"
    )]
    let store = HostStore::new(Arc::new(OpfsFiles(pool.clone())));
    let backend = StorageBackend::Opfs {
        directory: directory.to_owned(),
        pool,
    };
    Ok((store, backend))
}

/// Opens an in-memory SQLite store using `sqlite-wasm-rs`'s default MemVFS.
pub(crate) fn open_memory() -> (HostStore, StorageBackend) {
    let store = HostStore::new(Arc::new(MemoryFiles));
    (store, StorageBackend::Memory)
}

#[cfg(test)]
pub(crate) fn clear_memory_vfs() {
    if let Some(vfs) = mem_vfs() {
        let Ok(()) = vfs.clear();
    }
}
