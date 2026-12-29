use bytes::Bytes;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::UNIX_EPOCH;

/// Pre-compressed payload held in RAM as zero-copy Bytes.
#[derive(Clone)]
pub struct PrecompressedBlob {
    pub etag: String,
    pub raw: Bytes,
    pub gzip: Option<Bytes>,
    pub br: Option<Bytes>,
}

impl PrecompressedBlob {
    pub fn build(etag: String, raw: Vec<u8>, compress: bool) -> Self {
        Self::build_with_quality(etag, raw, compress, 4)
    }

    /// Static assets change rarely, so they can afford the slow, small brotli setting.
    pub fn build_static(etag: String, raw: Vec<u8>, compress: bool) -> Self {
        Self::build_with_quality(etag, raw, compress, 11)
    }

    pub fn build_with_quality(etag: String, raw: Vec<u8>, compress: bool, quality: u32) -> Self {
        let (gzip, br) = if compress && raw.len() >= 128 {
            (compress_gzip(&raw), compress_brotli(&raw, quality))
        } else {
            (None, None)
        };
        Self {
            etag,
            raw: Bytes::from(raw),
            gzip,
            br,
        }
    }

    /// Select best encoding matching Accept-Encoding header.
    /// Returns (encoding_header_value, body_bytes).
    pub fn select(&self, accept_encoding: Option<&str>) -> (Option<&'static str>, Bytes) {
        if let Some(ae) = accept_encoding {
            let ae_l = ae.to_ascii_lowercase();
            if ae_l.contains("br") {
                if let Some(ref b) = self.br {
                    return (Some("br"), b.clone());
                }
            }
            if ae_l.contains("gzip") {
                if let Some(ref g) = self.gzip {
                    return (Some("gzip"), g.clone());
                }
            }
        }
        (None, self.raw.clone())
    }
}

fn compress_gzip(input: &[u8]) -> Option<Bytes> {
    let mut enc = GzEncoder::new(Vec::with_capacity(input.len() / 3), Compression::fast());
    enc.write_all(input).ok()?;
    let out = enc.finish().ok()?;
    if out.len() < input.len() {
        Some(Bytes::from(out))
    } else {
        None
    }
}

fn compress_brotli(input: &[u8], quality: u32) -> Option<Bytes> {
    let mut out = Vec::with_capacity(input.len() / 3);
    // Quality 4 + lgwin 22: very fast on Pi 4B while beating gzip by ~15-25%
    {
        let mut writer = brotli::CompressorWriter::new(&mut out, 4096, quality, 22);
        writer.write_all(input).ok()?;
    }
    if out.len() < input.len() {
        Some(Bytes::from(out))
    } else {
        None
    }
}

struct CachedStaticEntry {
    mtime_secs: u64,
    size: u64,
    blob: Arc<PrecompressedBlob>,
}

/// In-memory static asset cache with mtime+size revalidation and pre-compressed br/gzip.
#[derive(Clone, Default)]
pub struct StaticCache {
    inner: Arc<RwLock<HashMap<String, CachedStaticEntry>>>,
}

impl StaticCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_load(
        &self,
        web_dir: &Path,
        filename: &str,
        compress: bool,
    ) -> Option<Arc<PrecompressedBlob>> {
        let path = web_dir.join(filename);
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let mtime_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let size = meta.len();

        {
            let guard = self.inner.read().expect("static cache rwlock poisoned");
            if let Some(entry) = guard.get(filename) {
                if entry.mtime_secs == mtime_secs && entry.size == size {
                    return Some(entry.blob.clone());
                }
            }
        }

        let raw = fs::read(&path).ok()?;
        let etag = format!(r#"W/"st-{mtime_secs}-{size}""#);
        let blob = Arc::new(PrecompressedBlob::build_static(etag, raw, compress));
        {
            let mut guard = self.inner.write().expect("static cache rwlock poisoned");
            guard.insert(
                filename.to_string(),
                CachedStaticEntry {
                    mtime_secs,
                    size,
                    blob: blob.clone(),
                },
            );
        }
        Some(blob)
    }
}

#[derive(Clone)]
pub struct ArtEntry {
    pub etag: String,
    pub bytes: Bytes,
}

struct ArtCacheInner {
    map: HashMap<String, ArtEntry>,
    order: VecDeque<String>,
    total_bytes: usize,
    max_bytes: usize,
}

/// Bounded in-memory RAM cache for extracted cover art thumbnails.
#[derive(Clone)]
pub struct ArtCache {
    inner: Arc<RwLock<ArtCacheInner>>,
}

impl ArtCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            inner: Arc::new(RwLock::new(ArtCacheInner {
                map: HashMap::new(),
                order: VecDeque::new(),
                total_bytes: 0,
                max_bytes,
            })),
        }
    }

    pub fn get(&self, id: &str) -> Option<ArtEntry> {
        let guard = self.inner.read().expect("art cache rwlock poisoned");
        guard.map.get(id).cloned()
    }

    pub fn insert(&self, id: String, bytes: Bytes) -> ArtEntry {
        let len = bytes.len();
        let etag = format!(r#""art-{id}-{len}""#);
        let entry = ArtEntry {
            etag,
            bytes: bytes.clone(),
        };

        let mut guard = self.inner.write().expect("art cache rwlock poisoned");
        if guard.max_bytes == 0 || len > guard.max_bytes {
            return entry;
        }
        if let Some(prev) = guard.map.remove(&id) {
            guard.total_bytes = guard.total_bytes.saturating_sub(prev.bytes.len());
            guard.order.retain(|k| k != &id);
        }
        while guard.total_bytes + len > guard.max_bytes {
            let Some(evict_id) = guard.order.pop_front() else {
                break;
            };
            if let Some(old) = guard.map.remove(&evict_id) {
                guard.total_bytes = guard.total_bytes.saturating_sub(old.bytes.len());
            }
        }
        guard.total_bytes += len;
        guard.order.push_back(id.clone());
        guard.map.insert(id, entry.clone());
        entry
    }

    pub fn stats(&self) -> (usize, usize) {
        let guard = self.inner.read().expect("art cache rwlock poisoned");
        (guard.map.len(), guard.total_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_precompressed_blob_select() {
        let data = "hello ghostbox ".repeat(200).into_bytes();
        let blob = PrecompressedBlob::build(r#"W/"t1""#.to_string(), data.clone(), true);
        assert!(blob.gzip.is_some());
        assert!(blob.br.is_some());

        let (enc_br, body_br) = blob.select(Some("gzip, deflate, br"));
        assert_eq!(enc_br, Some("br"));
        assert!(body_br.len() < data.len());

        let (enc_gz, body_gz) = blob.select(Some("gzip"));
        assert_eq!(enc_gz, Some("gzip"));
        assert!(body_gz.len() < data.len());

        let (enc_none, body_raw) = blob.select(None);
        assert_eq!(enc_none, None);
        assert_eq!(body_raw.as_ref(), data.as_slice());
    }

    #[test]
    fn test_art_cache_eviction() {
        let cache = ArtCache::new(1000);
        cache.insert("a".into(), Bytes::from(vec![1u8; 600]));
        cache.insert("b".into(), Bytes::from(vec![2u8; 600]));
        assert!(cache.get("a").is_none());
        assert!(cache.get("b").is_some());
        assert_eq!(cache.stats(), (1, 600));
    }
}
