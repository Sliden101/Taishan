//! Cover-image loading. Native builds fetch bytes themselves and hand them to Rune's image
//! cache; browser builds let Rune fetch and decode the URL. The generated gradient cover stays
//! visible while an image is pending or after it fails.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rune::{Image, ImageCache, Waker};

#[derive(Default)]
pub(crate) struct CoverCache {
    cache: Option<Arc<ImageCache>>,
    images: BTreeMap<String, Image>,
    pending: BTreeSet<String>,
    failed: BTreeSet<String>,
    #[cfg(not(target_arch = "wasm32"))]
    jobs: Option<std::sync::mpsc::Sender<CoverJob>>,
    #[cfg(not(target_arch = "wasm32"))]
    done: Option<std::sync::mpsc::Receiver<CoverDone>>,
}

#[cfg(not(target_arch = "wasm32"))]
struct CoverJob {
    url: String,
}

#[cfg(not(target_arch = "wasm32"))]
struct CoverDone {
    url: String,
    image: Option<Image>,
}

impl CoverCache {
    pub(crate) fn init(&mut self, waker: Waker) {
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
                        let image = fetch_cover(&job.url)
                            .ok()
                            .map(|bytes| worker_cache.load(bytes));
                        let _ = done_tx.send(CoverDone {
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
    pub(crate) fn image(
        &mut self,
        source: &str,
        url: &str,
        size: f32,
        scale: f32,
    ) -> Option<Image> {
        let url = url.trim();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return None;
        }
        if let Some(image) = self.images.get(url) {
            return Some(image.clone());
        }
        if self.pending.contains(url) || self.failed.contains(url) {
            return None;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let cache = self.cache.as_ref()?;
            let url = crate::web_config::cover_proxy_url(source, url)?;
            let image = cache.url(&url, size, scale);
            self.images.insert(url, image.clone());
            Some(image)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (source, size, scale);
            let jobs = self.jobs.as_ref()?;
            self.pending.insert(url.to_string());
            if jobs
                .send(CoverJob {
                    url: url.to_string(),
                })
                .is_err()
            {
                self.pending.remove(url);
                self.failed.insert(url.to_string());
            }
            None
        }
    }

    /// Drains completed native fetches. The image cache's own waker handles decode completion;
    /// this only makes the new handle visible to the next view build.
    pub(crate) fn poll(&mut self) -> bool {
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
                self.pending.remove(&event.url);
                match event.image {
                    Some(image) => {
                        self.images.insert(event.url, image);
                        changed = true;
                    }
                    None => {
                        self.failed.insert(event.url);
                    }
                }
            }
            changed
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_cover(url: &str) -> Result<Vec<u8>, String> {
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
    let response = agent
        .get(url)
        .set(
            "Accept",
            "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
        )
        .call()
        .map_err(|e| format!("Cover request failed: {e}"))?;
    let content_type = response
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if content_type.starts_with("text/") {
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
    Ok(bytes)
}
