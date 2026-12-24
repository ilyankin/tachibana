//! zstd frames of article bodies with a snapshot's shared dictionary.
//!
//! Decoding always uses pure Rust (`structured-zstd`) so every build reads snapshots from any other build byte for byte.
//! Encoding uses C `zstd` when `zstd-c` is enabled (the default, ~10x faster on small bodies) and falls back to
//! `structured-zstd` on WebAssembly. Both emit standard zstd frames with content sizes in the frame header, keeping
//! snapshots portable across native and browser builds without changing the schema.

use crate::Error;
use structured_zstd::decoding::{
    ContentChecksum, DictionaryHandle, FrameContentSize, FrameDecoder, read_frame_content_size,
};

/// Trains the shared dictionary of `bytes` on serialized bodies.
#[cfg(feature = "import")]
pub(crate) fn train(samples: &[Vec<u8>], bytes: usize, level: i32) -> Option<Vec<u8>> {
    cfg_select! {
        feature = "zstd-c" => {
            let _ = level;
            zstd::dict::from_samples(samples, bytes).ok()
        }
        _ => {
            use structured_zstd::dictionary::{
                FastCoverOptions, FinalizeOptions, optimize_fastcover_dict,
            };
            let flat = samples.concat();
            let sizes: Vec<usize> = samples.iter().map(Vec::len).collect();
            let finalize = FinalizeOptions {
                level,
                ..FinalizeOptions::default()
            };
            optimize_fastcover_dict(&flat, &sizes, bytes, &FastCoverOptions::default(), finalize)
                .ok()
                .map(|(dictionary, _)| dictionary)
        }
    }
}

/// Compresses bodies one frame each, with the dictionary when it is not empty. A frame ends with the checksum of its body.
#[cfg(feature = "import")]
pub(crate) struct Compressor {
    #[cfg(feature = "zstd-c")]
    inner: zstd::bulk::Compressor<'static>,
    #[cfg(not(feature = "zstd-c"))]
    inner: structured_zstd::encoding::FrameCompressor<&'static [u8], Vec<u8>>,
    /// The last frame; import compresses one body at a time.
    frame: Vec<u8>,
}

#[cfg(feature = "import")]
impl Compressor {
    pub(crate) fn new(level: i32, dictionary: &[u8]) -> Result<Self, Error> {
        let inner = cfg_select! {
            feature = "zstd-c" => {{
                let mut inner = if dictionary.is_empty() {
                    zstd::bulk::Compressor::new(level)
                } else {
                    zstd::bulk::Compressor::with_dictionary(level, dictionary)
                }
                .map_err(Error::Io)?;
                inner.include_checksum(true).map_err(Error::Io)?;
                inner
            }}
            _ => {{
                use structured_zstd::encoding::{CompressionLevel, FrameCompressor};
                let mut inner = FrameCompressor::new(CompressionLevel::Level(level));
                inner.set_content_checksum(true);
                inner
                    .set_dictionary_from_bytes(dictionary)
                    .map_err(|error| Error::InvalidStore(format!("zstd dictionary: {error}")))?;
                inner
            }}
        };
        Ok(Self {
            inner,
            frame: Vec::new(),
        })
    }

    /// The frame of `body`, valid until the next call.
    pub(crate) fn compress(&mut self, body: &[u8]) -> Result<&[u8], Error> {
        cfg_select! {
            feature = "zstd-c" => {
                self.frame.clear();
                self.frame.reserve(zstd::zstd_safe::compress_bound(body.len()));
                self.inner
                    .compress_to_buffer(body, &mut self.frame)
                    .map_err(Error::Io)?;
            }
            _ => self.frame = self.inner.compress_independent_frame(body),
        }
        Ok(&self.frame)
    }
}

/// Decompresses the frames of one snapshot. Not `Sync`: a reader keeps it behind a mutex.
pub(crate) struct Decompressor {
    decoder: FrameDecoder,
    dictionary: Option<DictionaryHandle>,
}

impl Decompressor {
    pub(crate) fn new(dictionary: &[u8]) -> Result<Self, Error> {
        let dictionary = if dictionary.is_empty() {
            None
        } else {
            Some(
                DictionaryHandle::decode_dict(dictionary)
                    .map_err(|error| Error::InvalidStore(format!("zstd dictionary: {error}")))?,
            )
        };
        // Frames of older snapshots have no checksum and pass.
        let mut decoder = FrameDecoder::new();
        decoder.set_content_checksum(ContentChecksum::Verify);
        Ok(Self {
            decoder,
            dictionary,
        })
    }

    /// The body of `frame`; a frame without a declared size, a size above `max_bytes` or broken data is an error.
    pub(crate) fn decompress(&mut self, frame: &[u8], max_bytes: u64) -> Result<Vec<u8>, String> {
        let size = match read_frame_content_size(frame) {
            Ok(FrameContentSize::Known(size)) if size <= max_bytes => size as usize,
            _ => return Err("article body frame has no valid size".into()),
        };
        let mut body = vec![0; size];
        let written = match &self.dictionary {
            Some(dictionary) => self
                .decoder
                .decode_all_with_dict_handle(frame, &mut body, dictionary),
            None => self.decoder.decode_all(frame, &mut body),
        }
        .map_err(|error| format!("article body does not decompress: {error}"))?;
        if written != size {
            return Err(format!(
                "article body has {written} bytes, the frame declares {size}"
            ));
        }
        Ok(body)
    }
}

#[cfg(all(test, feature = "import"))]
mod tests {
    use super::*;
    use structured_zstd::encoding::{CompressionLevel, FrameCompressor};

    fn bodies() -> Vec<Vec<u8>> {
        (0..400)
            .map(|i| {
                format!(
                    r#"{{"term":"語{i}","reading":"ご","glossary":["значение {i}", "пример {}"]}}"#,
                    i * 7
                )
                .into_bytes()
            })
            .collect()
    }

    /// A frame of C libzstd, when the build has it.
    fn c_frame(dictionary: &[u8], body: &[u8]) -> Option<Vec<u8>> {
        cfg_select! {
            feature = "zstd-c" => Some(
                zstd::bulk::Compressor::with_dictionary(3, dictionary)
                    .unwrap()
                    .compress(body)
                    .unwrap(),
            ),
            _ => {
                let _ = (dictionary, body);
                None
            }
        }
    }

    /// Frames of the build's encoder and of the other one decode the same with one decompressor.
    #[test]
    fn frames_of_both_encoders_decode_with_and_without_a_dictionary() {
        let bodies = bodies();
        let trained = train(&bodies, 4096, 3).expect("a dictionary");
        for dictionary in [Vec::new(), trained] {
            let mut ours = Compressor::new(3, &dictionary).unwrap();
            let mut rust: FrameCompressor<&[u8], Vec<u8>> =
                FrameCompressor::new(CompressionLevel::Level(3));
            rust.set_dictionary_from_bytes(&dictionary).unwrap();
            let mut decompressor = Decompressor::new(&dictionary).unwrap();
            for body in &bodies {
                let frames = [
                    ours.compress(body).unwrap().to_vec(),
                    rust.compress_independent_frame(body),
                ];
                for frame in frames.into_iter().chain(c_frame(&dictionary, body)) {
                    assert_eq!(&decompressor.decompress(&frame, 1 << 20).unwrap(), body);
                }
            }
        }
    }

    /// A changed literal still decompresses: only the checksum tells it from the original.
    #[test]
    fn a_changed_byte_fails_the_checksum() {
        let bodies = bodies();
        let trained = train(&bodies, 4096, 3).expect("a dictionary");
        for dictionary in [Vec::new(), trained] {
            let frame = Compressor::new(3, &dictionary)
                .unwrap()
                .compress(b"0123456789 abcdefghijklmnopqrstuvwxyz")
                .unwrap()
                .to_vec();
            let mut decompressor = Decompressor::new(&dictionary).unwrap();
            assert!(decompressor.decompress(&frame, 1 << 20).is_ok());
            let literal = frame.windows(3).position(|bytes| bytes == b"abc").unwrap();
            for at in [literal, frame.len() - 1] {
                let mut broken = frame.clone();
                broken[at] ^= 1;
                let error = decompressor.decompress(&broken, 1 << 20).unwrap_err();
                assert!(error.contains("hecksum"), "{error}");
            }
        }
    }

    #[test]
    fn a_frame_without_a_size_above_the_limit_or_broken_is_refused() {
        let body = b"article body".repeat(20);
        let mut compressor = Compressor::new(3, &[]).unwrap();
        let frame = compressor.compress(&body).unwrap().to_vec();
        let mut decompressor = Decompressor::new(&[]).unwrap();
        assert!(
            decompressor
                .decompress(&frame, body.len() as u64 - 1)
                .is_err()
        );
        assert!(decompressor.decompress(b"not a frame", 1 << 20).is_err());
        let mut broken = frame.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xff;
        broken.truncate(last);
        assert!(decompressor.decompress(&broken, 1 << 20).is_err());
        assert_eq!(decompressor.decompress(&frame, 1 << 20).unwrap(), body);
    }
}
