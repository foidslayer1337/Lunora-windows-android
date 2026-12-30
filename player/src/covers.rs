//! Pictures. Two threads fetch and decode them, only what is on screen stays in memory.
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use image::{ImageDecoder, ImageReader, Limits, RgbImage};

use crate::glass::Field;
use crate::local::hex;
use crate::soundcloud::cover_url;
use crate::{net, work};

const REMOTE_LIMIT: u64 = 768 * 1024;
const FOLDER_LIMIT: u64 = 24 * 1024 * 1024;
const KEPT: usize = 72;

/// Where the picture is, or will be, on this computer.
pub fn file_for(folder: &Path, source: &str) -> Option<PathBuf> {
    if !source.starts_with("https://") {
        let path = PathBuf::from(source);
        return fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 12_000_000).then_some(path);
    }
    let folder = folder.join("covers");
    let path = folder.join(hex(source.as_bytes()) + ".img");
    if path.exists() {
        return Some(path);
    }
    fs::create_dir_all(&folder).ok()?;
    let data = net::bytes(source, REMOTE_LIMIT).ok()?;
    static ADDED: AtomicU32 = AtomicU32::new(0);
    let added = ADDED.fetch_add(1, Ordering::Relaxed);
    let pending = path.with_extension(format!("{added}.tmp"));
    fs::write(&pending, data).and_then(|_| fs::rename(&pending, &path)).ok()?;
    // Listing the folder is slow, so tidy up after the first download and then every fiftieth.
    if added % 50 == 0 {
        trim(&folder);
    }
    Some(path)
}

fn trim(folder: &Path) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.filter_map(|f| f.metadata().ok().map(|m| (m.modified().ok(), m.len(), f.path()))).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut size = 0;
    for (_, length, path) in files {
        size += length;
        if size > FOLDER_LIMIT || path.extension().is_some_and(|e| e == "tmp") && length == 0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Decode, turn upright, cut to a square and shrink.
pub fn decode(path: &Path, edge: u32) -> Option<RgbImage> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(6000);
    limits.max_image_height = Some(6000);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok();
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turn) = turn {
        image.apply_orientation(turn);
    }
    let side = image.width().min(image.height());
    let (x, y) = ((image.width() - side) / 2, (image.height() - side) / 2);
    let square = image.crop_imm(x, y, side, side);
    drop(image);
    let small = if side > edge * 3 { square.thumbnail_exact(edge * 2, edge * 2) } else { square };
    Some(if small.width() > edge { small.resize_exact(edge, edge, FilterType::Triangle).into_rgb8() } else { small.into_rgb8() })
}

fn picture(image: RgbImage) -> ColorImage {
    ColorImage::from_rgb([image.width() as usize, image.height() as usize], image.as_raw())
}

type Key = (String, u32);

struct Order {
    key: Key,
    /// Also return the lights of the cover for the backdrop.
    lights: bool,
}

#[derive(Default)]
struct Desk {
    orders: Mutex<(VecDeque<Order>, usize)>,
    work: Condvar,
}

/// A finished picture on its way to the window.
pub struct Done {
    key: Key,
    image: Option<ColorImage>,
    pub lights: Option<Field>,
    pub path: Option<PathBuf>,
}

enum Slot {
    Waiting,
    Ready(TextureHandle),
    Missing,
}

pub struct Covers {
    folder: PathBuf,
    desk: Arc<Desk>,
    post: Arc<dyn Fn(Done) + Send + Sync>,
    slots: HashMap<Key, (Slot, u64)>,
    clock: u64,
}

fn address(url: &str, edge: u32) -> String {
    cover_url(url, if edge <= 100 { "large" } else if edge <= 300 { "t300x300" } else { "t500x500" })
}

impl Covers {
    pub fn new(folder: &Path, post: impl Fn(Done) + Send + Sync + 'static) -> Self {
        Covers { folder: folder.to_owned(), desk: Default::default(), post: Arc::new(post), slots: HashMap::new(), clock: 0 }
    }

    /// The picture, if it is ready. Otherwise it is ordered and the window hears about it later.
    pub fn get(&mut self, url: &str, edge: u32) -> Option<&TextureHandle> {
        self.request(url, edge, false)
    }

    pub fn request(&mut self, url: &str, edge: u32, lights: bool) -> Option<&TextureHandle> {
        if url.is_empty() {
            return None;
        }
        self.clock += 1;
        let key = (address(url, edge), edge);
        if lights || !self.slots.contains_key(&key) {
            self.order(Order { key: key.clone(), lights });
        }
        let slot = self.slots.entry(key).or_insert((Slot::Waiting, 0));
        slot.1 = self.clock;
        match &slot.0 {
            Slot::Ready(texture) => Some(texture),
            _ => None,
        }
    }

    fn order(&self, order: Order) {
        let mut orders = self.desk.orders.lock().unwrap();
        // The newest row is the one being looked at. Old ones from a fast scroll are forgotten.
        if order.lights { orders.0.push_front(order) } else { orders.0.push_back(order) }
        if orders.1 >= 2 {
            self.desk.work.notify_one();
            return;
        }
        orders.1 += 1;
        drop(orders);
        let (desk, folder, post) = (self.desk.clone(), self.folder.clone(), self.post.clone());
        work::thread("covers", move || {
            loop {
                let mut orders = desk.orders.lock().unwrap();
                while orders.0.is_empty() {
                    let (guard, wait) = desk.work.wait_timeout(orders, std::time::Duration::from_secs(5)).unwrap();
                    orders = guard;
                    if wait.timed_out() && orders.0.is_empty() {
                        orders.1 -= 1;
                        return;
                    }
                }
                let Some(order) = orders.0.pop_front() else { continue };
                drop(orders);
                let path = file_for(&folder, &order.key.0);
                let image = path.as_deref().and_then(|p| decode(p, order.key.1));
                let lights = image.as_ref().filter(|_| order.lights).map(Field::from_cover);
                post(Done { key: order.key, image: image.map(picture), lights, path });
            }
        });
    }

    pub fn accept(&mut self, ctx: &Context, done: Done) {
        let Some(slot) = self.slots.get_mut(&done.key) else { return };
        slot.0 = match done.image {
            Some(image) => Slot::Ready(ctx.load_texture("cover", image, TextureOptions::LINEAR)),
            None => Slot::Missing,
        };
        if self.slots.len() > KEPT {
            let mut ages: Vec<u64> = self.slots.values().map(|s| s.1).collect();
            ages.sort_unstable();
            let limit = ages[ages.len() - KEPT * 3 / 4];
            self.slots.retain(|_, s| s.1 >= limit);
        }
    }

    /// Orders that nobody waits for any more, after a page change.
    pub fn forget_orders(&mut self) {
        let dropped: Vec<Order> = {
            let mut orders = self.desk.orders.lock().unwrap();
            let (keep, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut orders.0).into_iter().partition(|o| o.lights);
            orders.0 = keep.into();
            dropped
        };
        for order in dropped {
            self.slots.remove(&order.key);
        }
    }

    /// Failed pictures get another chance, and a hidden window gives its pictures back.
    pub fn clear(&mut self) {
        self.slots.retain(|_, s| matches!(s.0, Slot::Waiting));
    }
}
