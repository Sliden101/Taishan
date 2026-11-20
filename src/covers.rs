//! Cover-image loading. Native builds fetch bytes themselves and hand them to Rune's image
//! cache; browser builds let Rune fetch and decode the URL. The generated gradient cover stays
//! visible while an image is pending or after it fails.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use std::sync::LazyLock;

use rune::{Image, ImageCache, Waker};
use taishan_plugin_api::cover;

/// A cache key: the same URL can need different request headers per source, and a failure for
/// one source must not hide another source's working cover.
type Key = (String, String);

/// Decoded cover bytes kept for the shelf and story header. The wasm heap also holds Rune's
/// glyph and image atlases, so this budget leaves room under the 32 MB tab-footprint gate.
const COVER_BUDGET_BYTES: u64 = 20 * 1024 * 1024;
/// Phones keep less decoded cover memory; the 20-cover gate still fits.
const PHONE_COVER_BUDGET_BYTES: u64 = 14 * 1024 * 1024;
/// A hard cap on the decoded cover's longest side. It stays above the device-pixel size of the
/// cards and header while keeping a 20-cover shelf inside the tab-footprint gate.
const COVER_MAX_SIDE_PX: f32 = 352.0;
const MAX_FAILED: usize = 192;

#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
fn cover_target(size_pt: f32, scale: f32) -> f32 {
    (size_pt * 2.0)
        .min(COVER_MAX_SIDE_PX / scale.max(0.1))
        .max(1.0)
}

fn key(source: &str, url: &str) -> Key {
    (source.to_string(), url.to_string())
}

/// The RGBA bytes and mip chain an image retains. Rune keeps the full mip chain, about 4/3 of
/// the base level; this is a byte-budget estimate, not a new allocation.
fn decoded_bytes(image: &Image) -> u64 {
    image.size().map_or(0, |[width, height]| {
        u64::from(width) * u64::from(height) * 4 * 4 / 3
    })
}

#[derive(Default)]
pub(crate) struct CoverCache {
    cache: Option<Arc<ImageCache>>,
    images: BTreeMap<Key, Image>,
    bytes: BTreeMap<Key, u64>,
    total_bytes: u64,
    pending: BTreeSet<Key>,
    failed: BTreeSet<Key>,
    /// Last use order for the decoded and failed maps, so a long session can evict covers it no
    /// longer shows instead of growing without bound.
    used: BTreeMap<Key, u64>,
    tick: u64,
    /// `None` uses the desktop budget; a phone view sets the smaller budget.
    budget_bytes: Option<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    jobs: Option<std::sync::mpsc::Sender<CoverJob>>,
    #[cfg(not(target_arch = "wasm32"))]
    done: Option<std::sync::mpsc::Receiver<CoverDone>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct CoverJob {
    source: String,
    url: String,
}

#[cfg(not(target_arch = "wasm32"))]
struct CoverDone {
    source: String,
    url: String,
    image: Option<Image>,
}

/// Normalize a cover URL before it reaches the fetcher: absolute HTTPS only, and never placeholder
/// artwork. Plugin answers are already normalized by the plugin API, but stored references and
/// older plugin versions can still carry a relative path, an `http://` URL, or a `data:` badge.
pub(crate) fn sanitize_cover(url: Option<&str>) -> Option<String> {
    cover::resolve("", url)
}

pub(crate) struct CoverRequest<'a> {
    pub source: &'a str,
    pub url: Option<&'a str>,
    pub size_pt: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverScope {
    Drawing { phone: bool },
    Reader,
}

impl CoverCache {
    pub(crate) fn install(&mut self, waker: Waker) {
        self.init(waker);
    }

    pub(crate) fn cover(&mut self, request: CoverRequest<'_>) -> Option<Image> {
        let url = request.url?;
        self.image(request.source, url, request.size_pt, request.scale)
    }

    pub(crate) fn tick(&mut self, scope: CoverScope) -> bool {
        match scope {
            CoverScope::Reader => {
                self.clear_for_reader();
                false
            }
            CoverScope::Drawing { phone } => {
                self.set_device(phone);
                self.poll()
            }
        }
    }

    fn init(&mut self, waker: Waker) {
        if self.cache.is_some() {
            return;
        }
        let cache = Arc::new(ImageCache::new(waker.clone()));
        self.cache = Some(cache.clone());
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (job_tx, job_rx) = std::sync::mpsc::channel::<CoverJob>();
            let (done_tx, done_rx) = std::sync::mpsc::channel::<CoverDone>();
            let worker_cache = cache;
            let worker_wake = waker;
            let spawned = std::thread::Builder::new()
                .name("taishan-covers".into())
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        let image = fetch_cover(&job.source, &job.url)
                            .ok()
                            .map(|bytes| worker_cache.load(bytes));
                        let _ = done_tx.send(CoverDone {
                            source: job.source,
                            url: job.url,
                            image,
                        });
                        worker_wake();
                    }
                });
            if spawned.is_ok() {
                self.jobs = Some(job_tx);
                self.done = Some(done_rx);
            }
        }
    }

    /// The decoded handle for `url`, or `None` while it is pending, failed, or unavailable.
    /// The caller draws the gradient fallback for `None`.
    fn image(&mut self, source: &str, url: &str, size: f32, scale: f32) -> Option<Image> {
        let url = sanitize_cover(Some(url))?;
        let key = key(source, &url);
        if self.images.contains_key(&key) {
            self.refresh(&key);
            self.touch(&key);
            let image = self.images.get(&key).expect("cover image");
            if image.error().is_some() {
                // The bytes downloaded but did not decode. Treat it as failed so the gradient
                // stays and the broken handle is never treated as a cached cover.
                self.remove(&key);
                self.failed.insert(key);
                return None;
            }
            return Some(image.clone());
        }
        if self.pending.contains(&key) || self.failed.contains(&key) {
            return None;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let cache = self.cache.as_ref()?.clone();
            let url = crate::web_config::cover_proxy_url(source, &url)?;
            // Covers draw at `size` points; decode at twice that before readback so cards and
            // the story header stay sharp without retaining a poster-sized source image. The
            // 512-pixel cap keeps a full shelf under the tab-footprint budget.
            let image = cache.url(&url, cover_target(size, scale), scale);
            // Key by the raw cover URL: the proxy URL is an implementation detail, and keying by
            // it would make every view build request the same image again.
            self.insert(key.clone(), image.clone());
            Some(image)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (size, scale);
            let jobs = self.jobs.as_ref()?.clone();
            self.pending.insert(key.clone());
            if jobs
                .send(CoverJob {
                    source: source.to_string(),
                    url,
                })
                .is_err()
            {
                self.pending.remove(&key);
                self.failed.insert(key);
            }
            None
        }
    }

    /// The reader draws no covers: drop the shelf's decoded covers before its chapter mounts.
    fn clear_for_reader(&mut self) {
        self.images.clear();
        self.bytes.clear();
        self.used.clear();
        self.total_bytes = 0;
    }

    /// Pick the budget for the viewport's device class and evict down to it immediately.
    fn set_device(&mut self, mobile: bool) {
        let budget = if mobile {
            PHONE_COVER_BUDGET_BYTES
        } else {
            COVER_BUDGET_BYTES
        };
        if self.budget_bytes != Some(budget) {
            self.budget_bytes = Some(budget);
            if self.total_bytes > budget {
                self.prune_to(budget);
            }
        }
    }

    /// Drains completed native fetches. The image cache's own waker handles decode completion;
    /// this only makes the new handle visible to the next view build.
    fn poll(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut changed = false;
            let mut done = Vec::new();
            if let Some(receiver) = self.done.as_ref() {
                while let Ok(event) = receiver.try_recv() {
                    done.push(event);
                }
            }
            for event in done {
                let key = key(&event.source, &event.url);
                self.pending.remove(&key);
                match event.image {
                    Some(image) if image.error().is_none() => {
                        self.insert(key.clone(), image);
                        changed = true;
                    }
                    _ => {
                        self.failed.insert(key.clone());
                        self.touch(&key);
                    }
                }
            }
            self.refresh_all();
            changed |= self.prune();
            changed
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.refresh_all();
            self.prune()
        }
    }
}

impl CoverCache {
    fn touch(&mut self, key: &Key) {
        self.tick = self.tick.wrapping_add(1);
        self.used.insert(key.clone(), self.tick);
    }

    fn insert(&mut self, key: Key, image: Image) {
        let bytes = decoded_bytes(&image);
        if let Some(previous) = self.bytes.insert(key.clone(), bytes) {
            self.total_bytes = self.total_bytes.saturating_sub(previous);
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.images.insert(key.clone(), image);
        self.touch(&key);
    }

    fn remove(&mut self, key: &Key) {
        self.images.remove(key);
        if let Some(bytes) = self.bytes.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
        }
        self.used.remove(key);
    }

    fn refresh(&mut self, key: &Key) {
        let Some(bytes) = self.images.get(key).map(decoded_bytes) else {
            return;
        };
        if bytes == 0 {
            return;
        }
        if let Some(previous) = self.bytes.insert(key.clone(), bytes) {
            self.total_bytes = self.total_bytes.saturating_sub(previous);
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
    }

    fn refresh_all(&mut self) {
        let keys = self.images.keys().cloned().collect::<Vec<_>>();
        for key in keys {
            self.refresh(&key);
        }
    }

    /// Bound decoded covers by bytes and failed entries by count; least recently requested go
    /// first. Pending downloads stay until they land, so a burst of newly visible cards is not
    /// cancelled.
    fn prune(&mut self) -> bool {
        self.prune_to(self.budget_bytes.unwrap_or(COVER_BUDGET_BYTES))
    }

    fn prune_to(&mut self, budget: u64) -> bool {
        let mut changed = false;
        while self.total_bytes > budget {
            let Some(key) = self
                .images
                .keys()
                .min_by_key(|key| self.used.get(*key).copied().unwrap_or(0))
                .cloned()
            else {
                break;
            };
            self.remove(&key);
            changed = true;
        }
        while self.failed.len() > MAX_FAILED {
            let Some(key) = self
                .failed
                .iter()
                .min_by_key(|key| self.used.get(*key).copied().unwrap_or(0))
                .cloned()
            else {
                break;
            };
            self.failed.remove(&key);
            self.used.remove(&key);
            changed = true;
        }
        changed
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_cover(source: &str, url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::time::Duration;

    const MAX_BYTES: u64 = 8 * 1024 * 1024;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .build();
    let mut request = agent.get(url).set(
        "Accept",
        "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
    );
    for (name, value) in cover_headers(source) {
        request = request.set(name, value);
    }
    let response = request
        .call()
        .map_err(|e| format!("Cover request failed: {e}"))?;
    let content_type = response
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.starts_with("text/")
        || content_type.starts_with("application/json")
        || content_type.starts_with("application/xml")
        || content_type.starts_with("application/xhtml")
    {
        return Err(format!("Cover returned {content_type} instead of an image"));
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read cover: {e}"))?;
    if bytes.is_empty() {
        return Err("Cover returned no bytes".into());
    }
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Cover is larger than 8 MiB".into());
    }
    if !looks_like_image(&bytes) {
        return Err("Cover response was not an image".into());
    }
    Ok(bytes)
}

/// Host allowlists and request headers for every source the cover proxy and web fetch paths may
/// contact. The worker reads this same file, so the native and web paths cannot drift.
#[cfg(not(target_arch = "wasm32"))]
const SOURCE_POLICY_JSON: &str = include_str!("../source-policy.json");

#[cfg(not(target_arch = "wasm32"))]
#[derive(serde::Deserialize)]
struct SourcePolicy {
    #[serde(default)]
    headers: BTreeMap<String, BTreeMap<String, String>>,
}

#[cfg(not(target_arch = "wasm32"))]
static SOURCE_POLICY: LazyLock<SourcePolicy> = LazyLock::new(|| {
    serde_json::from_str(SOURCE_POLICY_JSON).expect("source-policy.json must parse")
});

/// Request headers a source's cover host expects, read from the shared `source-policy.json` table.
/// Every native request already carries a desktop browser user agent; these mirror the headers the
/// source plugin itself sends. `img.novelhi.com` answers 403 without the site referer.
#[cfg(not(target_arch = "wasm32"))]
fn cover_headers(source: &str) -> impl Iterator<Item = (&'static str, &'static str)> + 'static {
    SOURCE_POLICY
        .headers
        .get(source)
        .into_iter()
        .flat_map(|headers| {
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
        })
}

/// Whether the downloaded bytes start with a known image signature. Servers answer a missing cover
/// with an HTML or XML error page often enough that the content type alone is not trustworthy.
#[cfg(not(target_arch = "wasm32"))]
fn looks_like_image(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"BM")
        || bytes.starts_with(&[0x00, 0x00, 0x01, 0x00])
    {
        return true;
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        if matches!(
            &bytes[8..12],
            b"avif" | b"avis" | b"heic" | b"heix" | b"hevc" | b"mif1"
        ) {
            return true;
        }
    }
    let head = &bytes[..bytes.len().min(512)];
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let text = String::from_utf8_lossy(head).to_ascii_lowercase();
    let text = text.trim_start();
    text.starts_with("<svg") || (text.starts_with("<?xml") && text.contains("<svg"))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn cover_urls_are_normalized_before_fetching() {
        assert_eq!(
            sanitize_cover(Some("http://cdn.example.com/cover.jpg")).as_deref(),
            Some("https://cdn.example.com/cover.jpg")
        );
        assert_eq!(
            sanitize_cover(Some("https://cdn.example.com/cover.webp")).as_deref(),
            Some("https://cdn.example.com/cover.webp")
        );
        assert_eq!(sanitize_cover(Some("/relative/cover.jpg")), None);
        assert_eq!(sanitize_cover(Some("data:image/svg+xml;base64,AAAA")), None);
        assert_eq!(
            sanitize_cover(Some("https://cdn.example.com/cover-not-available.png")),
            None
        );
    }

    #[test]
    fn the_public_cover_interface_handles_url_rejection_and_empty_ticks() {
        let mut cache = CoverCache::default();
        cache.install(Arc::new(|| {}));
        for url in ["", "/relative/cover.jpg", "data:image/png;base64,AAAA"] {
            assert!(
                cache
                    .cover(CoverRequest {
                        source: "novelhall",
                        url: Some(url),
                        size_pt: 48.0,
                        scale: 1.0,
                    })
                    .is_none(),
                "{url} must not produce pixels"
            );
        }
        assert!(!cache.tick(CoverScope::Drawing { phone: false }));
        assert!(!cache.tick(CoverScope::Reader));
    }

    #[test]
    fn unusable_cover_urls_never_enter_the_image_cache() {
        let mut cache = CoverCache::default();
        for url in [
            "",
            "   ",
            "/relative/cover.jpg",
            "data:image/png;base64,AAAA",
            "https://cdn.example.com/placeholder.png",
        ] {
            assert!(
                cache.image("novelhall", url, 48.0, 1.0).is_none(),
                "{url} must not be fetched"
            );
        }
        assert!(cache.images.is_empty());
        assert!(cache.pending.is_empty());
        assert!(cache.failed.is_empty());
    }

    #[test]
    fn sources_that_gate_hotlinks_get_their_shared_policy_headers() {
        // Kept in step with worker/tests/source-policy.test.ts: both paths assert the same
        // entries from source-policy.json.
        for (source, name, value) in [
            ("novelhi", "Referer", "https://novelhi.com/"),
            ("asurascans", "Referer", "https://asurascans.com/"),
            ("asurascans", "Origin", "https://asurascans.com"),
            ("novelbin", "Referer", "https://novelbin.xyz/"),
            ("novelbin", "Origin", "https://novelbin.xyz"),
            ("novelbuddy", "Referer", "https://novelbuddy.me/"),
            ("royalroad", "Referer", "https://www.royalroad.com/"),
            ("scribblehub", "Referer", "https://www.scribblehub.com/"),
            ("asianhobbyist", "Referer", "https://www.asianhobbyist.com/"),
        ] {
            assert!(
                cover_headers(source).any(|header| header == (name, value)),
                "{source} is missing {name}: {value}"
            );
        }
        assert_eq!(cover_headers("novelhall").count(), 0);
        assert_eq!(cover_headers("skythewoodtranslations").count(), 0);
    }

    #[test]
    #[ignore = "requires network access to cover hosts"]
    fn gated_cover_hosts_accept_the_source_request() {
        // img.novelhi.com rejects clients without a browser user agent and gates some requests
        // on the site referer, which `cover_headers` supplies for this source.
        const NOVELHI_COVER: &str = "https://img.novelhi.com/cover/1262260612777097636.webp";
        let bytes = fetch_cover("novelhi", NOVELHI_COVER).expect("NovelHi cover");
        assert!(looks_like_image(&bytes));

        // cdn.asurascans.com rejects clients without a desktop user agent.
        const ASURA_COVER: &str =
            "https://cdn.asurascans.com/asura-images/covers/cyberpunk-chivalry.aa4e9a.webp";
        let bytes = fetch_cover("asurascans", ASURA_COVER).expect("Asura Scans cover");
        assert!(looks_like_image(&bytes));
    }

    #[test]
    #[ignore = "requires network access to cover hosts"]
    fn a_native_cover_download_decodes_into_a_usable_image() {
        let mut cache = CoverCache::default();
        cache.init(std::sync::Arc::new(|| {}));
        const URL: &str = "https://img.novelhi.com/cover/1262260612777097636.webp";

        assert!(
            cache.image("novelhi", URL, 96.0, 2.0).is_none(),
            "the first call schedules the download"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut image = None;
        while std::time::Instant::now() < deadline {
            cache.poll();
            if let Some(found) = cache.image("novelhi", URL, 96.0, 2.0) {
                image = Some(found);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let image = image.expect("the downloaded cover becomes available");
        let [width, height] = image.wait().expect("the cover decodes");
        assert!(width > 0 && height > 0);
        assert!(!cache.failed.contains(&key("novelhi", URL)));
    }

    #[test]
    fn cover_target_keeps_two_display_pixels_with_a_hard_cap() {
        assert_eq!(cover_target(44.0, 2.0), 88.0);
        assert_eq!(cover_target(96.0, 2.0), COVER_MAX_SIDE_PX / 2.0);
        assert_eq!(cover_target(300.0, 1.0), COVER_MAX_SIDE_PX);
        for (size, scale) in [(44.0, 2.0), (96.0, 2.0), (300.0, 1.0), (20.0, 3.0)] {
            let px = (cover_target(size, scale) * scale).ceil();
            assert!(px <= COVER_MAX_SIDE_PX);
            assert!(px >= size * scale);
        }
    }

    #[test]
    fn byte_budget_evicts_the_least_recently_used_cover() {
        let mut cache = CoverCache::default();
        cache.init(Arc::new(|| {}));
        let image_cache = cache.cache.as_ref().expect("image cache").clone();
        let image = |fill: u8| {
            let image = image_cache.rgba(4, 4, vec![fill; 4 * 4 * 4]);
            image.wait().expect("test image");
            image
        };
        let a = key("source", "https://cdn.example.com/a.jpg");
        let b = key("source", "https://cdn.example.com/b.jpg");
        let c = key("source", "https://cdn.example.com/c.jpg");
        cache.insert(a.clone(), image(1));
        cache.insert(b.clone(), image(2));
        cache.insert(c.clone(), image(3));
        let each = cache.bytes[&a];
        assert!(each > 0);
        assert_eq!(cache.total_bytes, each * 3);

        cache.touch(&a);
        assert!(cache.prune_to(each * 2));
        assert!(cache.images.contains_key(&a), "recently used cover stays");
        assert!(cache.images.contains_key(&c), "newest cover stays");
        assert!(
            !cache.images.contains_key(&b),
            "least recently used cover goes"
        );
        assert_eq!(cache.total_bytes, each * 2);
    }

    #[test]
    fn phone_views_use_a_smaller_cover_budget() {
        let mut cache = CoverCache::default();
        cache.set_device(false);
        assert_eq!(cache.budget_bytes, Some(COVER_BUDGET_BYTES));
        cache.set_device(true);
        assert_eq!(cache.budget_bytes, Some(PHONE_COVER_BUDGET_BYTES));
        assert!(PHONE_COVER_BUDGET_BYTES < COVER_BUDGET_BYTES);
    }

    #[test]
    fn error_pages_are_not_accepted_as_images() {
        assert!(!looks_like_image(
            b"<!doctype html><html><body>Just a moment...</body></html>"
        ));
        assert!(!looks_like_image(
            br#"<?xml version="1.0"?><Error><Code>AccessDenied</Code></Error>"#
        ));
        assert!(!looks_like_image(br#"{"ok":false}"#));
        assert!(looks_like_image(b"\xFF\xD8\xFF\xE0\x00\x10JFIF"));
        assert!(looks_like_image(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"));
        assert!(looks_like_image(b"GIF89a"));
        assert!(looks_like_image(b"RIFF\x10\x00\x00\x00WEBPVP8 "));
        assert!(looks_like_image(
            b"\x00\x00\x00\x20ftypavif\x00\x00\x00\x00"
        ));
        assert!(looks_like_image(
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"
        ));
    }
}
