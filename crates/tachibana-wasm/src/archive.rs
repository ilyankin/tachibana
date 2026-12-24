//! Reads an archive that stays on the JavaScript side, so that the import does not hold a copy of it in WASM memory.

use std::io::{self, Read, Seek, SeekFrom};

use js_sys::{JsString, Object, Uint8Array};
use wasm_bindgen::{JsCast, prelude::*};

/// Bytes fetched at once. Reading a `Blob` goes through the browser process, so small reads cost more than the copy.
const CHUNK: u64 = 1024 * 1024;

#[wasm_bindgen(typescript_custom_section)]
const ARCHIVE_SOURCE: &str = r#"
/** Random access to an archive for `WasmEngine.install_from_source`. */
export interface ArchiveSource {
  /** Size of the archive in bytes; it must not change during the import. */
  readonly size: number;
  /** Returns exactly the bytes from `start` to `end`, or throws. */
  read(start: number, end: number): Uint8Array;
}
"#;

#[wasm_bindgen]
extern "C" {
    /// The JavaScript object that holds the archive.
    #[wasm_bindgen(typescript_type = "ArchiveSource")]
    pub type ArchiveSource;

    #[wasm_bindgen(method, getter)]
    fn size(this: &ArchiveSource) -> f64;

    #[wasm_bindgen(method, catch)]
    fn read(this: &ArchiveSource, start: f64, end: f64) -> Result<Uint8Array, JsValue>;
}

/// Serves reads from the last chunk, which a seek within it keeps.
pub(crate) struct ArchiveReader {
    source: ArchiveSource,
    size: u64,
    position: u64,
    chunk: Vec<u8>,
    chunk_start: u64,
}

impl ArchiveReader {
    pub(crate) fn new(source: ArchiveSource) -> Self {
        // A JavaScript size is a whole number below 2^53; the cast turns anything else into a value that fails to read.
        let size = source.size() as u64;
        Self {
            source,
            size,
            position: 0,
            chunk: Vec::new(),
            chunk_start: 0,
        }
    }

    /// The part of the current chunk from `position` on.
    fn buffered(&self) -> &[u8] {
        self.position
            .checked_sub(self.chunk_start)
            .and_then(|offset| self.chunk.get(usize::try_from(offset).ok()?..))
            .unwrap_or_default()
    }

    fn fetch(&mut self) -> io::Result<()> {
        let end = self.size.min(self.position + CHUNK);
        let bytes = self
            .source
            .read(self.position as f64, end as f64)
            .map_err(|error| {
                io::Error::other(format!("cannot read the archive: {}", message(&error)))
            })?;
        if u64::from(bytes.length()) != end - self.position {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.chunk.resize(bytes.length() as usize, 0);
        bytes.copy_to(&mut self.chunk);
        self.chunk_start = self.position;
        Ok(())
    }
}

/// The text of a thrown value: `toString` of an `Error` or a `DOMException` holds its name and message.
fn message(error: &JsValue) -> String {
    match error.dyn_ref::<Object>() {
        Some(object) => object.to_string().into(),
        None => error
            .dyn_ref::<JsString>()
            .map_or_else(|| "unknown error".into(), Into::into),
    }
}

impl Read for ArchiveReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.size || buffer.is_empty() {
            return Ok(0);
        }
        if self.buffered().is_empty() {
            self.fetch()?;
        }
        let read = self.buffered().read(buffer)?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for ArchiveReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.size.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}
