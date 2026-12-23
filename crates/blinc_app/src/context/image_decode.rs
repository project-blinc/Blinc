//! Images decoded, compressed and uploaded on a worker thread, so an image entering view does not
//! hold up the frame that first needs it. The frame draws without it and the next paint after it
//! arrives draws it. On OpenGL the worker decodes only, and [`ImageDecoder::take`] uploads: wgpu
//! serves OpenGL through one locked context, and gives up on a thread that waits long for it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use web_time::Instant;

use blinc_gpu::GpuImage;
use blinc_layout::ImageRetry;

/// An image that finished on the worker, with the fade-in and retry it was asked for. `None` for
/// one that failed to load.
pub(super) struct Decoded {
    pub source: String,
    pub image: Option<GpuImage>,
    pub fade_duration_ms: u32,
    pub retry: ImageRetry,
}

/// What a worker sends back: the image on the GPU, or its decoded pixels still to upload.
enum Loaded {
    Image(GpuImage),
    Pixels(blinc_image::ImageData),
}

pub(super) struct ImageDecoder {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Whether the caller's thread uploads, uncompressed so the upload stays short.
    upload_on_take: bool,
    /// Sources underway, with the fade-in and retry each was asked for.
    pending: HashMap<String, (u32, ImageRetry)>,
    tx: Sender<(String, Option<Loaded>)>,
    rx: Receiver<(String, Option<Loaded>)>,
    /// Workers that have not yet sent their result.
    unsent: Arc<AtomicUsize>,
}

/// Counts a worker as sent when it ends, however it ends.
struct Unsent(Arc<AtomicUsize>);

impl Drop for Unsent {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl ImageDecoder {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, upload_on_take: bool) -> Self {
        let (tx, rx) = channel();
        Self {
            device,
            queue,
            upload_on_take,
            pending: HashMap::new(),
            tx,
            rx,
            unsent: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Wait until every worker started so far has sent its result, so the next
    /// [`take`](Self::take) returns all of them. `false` if `limit` passed first.
    pub fn wait_until_sent(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        while self.unsent.load(Ordering::Acquire) > 0 {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    /// Whether an image is underway.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Start loading `source` unless it is underway. `bc` says whether the device can sample
    /// block-compressed textures. `false` when no worker could be started.
    pub fn request(
        &mut self,
        source: &str,
        fade_duration_ms: u32,
        retry: ImageRetry,
        bc: bool,
    ) -> bool {
        if self.pending.contains_key(source) {
            return true;
        }
        let (device, queue, tx) = (self.device.clone(), self.queue.clone(), self.tx.clone());
        let upload_here = !self.upload_on_take;
        let owned = source.to_owned();
        self.unsent.fetch_add(1, Ordering::AcqRel);
        let counted = Unsent(Arc::clone(&self.unsent));
        let spawned = std::thread::Builder::new()
            .name("blinc-image-decode".into())
            .spawn(move || {
                let _counted = counted;
                let image =
                    blinc_image::ImageData::load(blinc_image::ImageSource::from_uri(&owned))
                        .ok()
                        .map(|data| {
                            if upload_here {
                                let bc =
                                    bc && super::bc_eligible(&owned, data.width(), data.height());
                                Loaded::Image(upload(&device, &queue, &data, bc, &owned))
                            } else {
                                Loaded::Pixels(data)
                            }
                        });
                let _ = tx.send((owned, image));
            });
        if spawned.is_ok() {
            self.pending
                .insert(source.to_owned(), (fade_duration_ms, retry));
        }
        spawned.is_ok()
    }

    /// The images that have finished since the last call.
    pub fn take(&mut self) -> Vec<Decoded> {
        let mut out = Vec::new();
        while let Ok((source, image)) = self.rx.try_recv() {
            let (fade_duration_ms, retry) = self
                .pending
                .remove(&source)
                .unwrap_or((0, ImageRetry::default()));
            let image = image.map(|loaded| match loaded {
                Loaded::Image(image) => image,
                Loaded::Pixels(data) => upload(&self.device, &self.queue, &data, false, &source),
            });
            out.push(Decoded {
                source,
                image,
                fade_duration_ms,
                retry,
            });
        }
        out
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    data: &blinc_image::ImageData,
    bc: bool,
    source: &str,
) -> GpuImage {
    GpuImage::from_rgba_maybe_compressed(
        device,
        queue,
        data.pixels(),
        data.width(),
        data.height(),
        false,
        bc,
        Some(source),
    )
}
