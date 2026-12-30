//! I serialize a raw MTP session on Linux/macOS and the library's WPD backend on Windows.
//! Session handles never enter the profile or journal.
use super::{Entry, Listed, Transport};
use crate::{conflict, invalid, Cancellation, RelativePath, Result, BUFFER_BYTES, MAX_ASSETS};
use chilpa_sync::{fold_case, MAX_METADATA_BYTES};
use futures::executor::block_on;
use mtp_rs::mtp::{ByteRange, ListingItem, MtpDevice, NewObjectInfo, ObjectHandle, ObjectInfo, Storage, StorageId};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;
use std::{cell::RefCell, collections::BTreeMap};

const FOLDER_CACHE_LIMIT: usize = 256;
// Only a read-only review owns these listings: at most 50k objects and 16 MiB including
// names, map keys and entry overhead. Execution always resolves fresh paths.
#[derive(Default)]
struct ReviewListings {
    folders: BTreeMap<u64, BTreeMap<String, Vec<ObjectInfo>>>,
    entries: usize, bytes: usize,
}

#[derive(Clone, Copy)]
struct FolderRef { handle:ObjectHandle, parent:ObjectHandle, reported_parent:ObjectHandle, storage:StorageId }

#[derive(Clone, Debug)]
pub struct Device { pub location: u64, pub name: String, pub label: Option<String>, pub serial: Option<String>, pub node: Option<PathBuf> }
#[derive(Clone, Debug)]
pub struct Volume { pub id: u64, pub name: String, pub capacity: u64, pub available: u64, pub writable: bool }
pub struct Description { pub name:String,pub volumes:Vec<Volume> }

fn protocol(error: mtp_rs::Error) -> crate::Error {
    use chilpa_sync::TransportProblem as Problem;
    let problem = match &error {
        mtp_rs::Error::Disconnected | mtp_rs::Error::NoDevice | mtp_rs::Error::DeviceReset => Problem::Disconnected,
        mtp_rs::Error::Busy | mtp_rs::Error::ExclusiveAccess => Problem::Busy,
        mtp_rs::Error::PermissionDenied | mtp_rs::Error::AccessDenied => Problem::Permission,
        mtp_rs::Error::Unsupported => Problem::Unsupported,
        mtp_rs::Error::StaleHandle => Problem::StaleReference,
        mtp_rs::Error::Timeout => Problem::Timeout,
        mtp_rs::Error::InvalidData { .. } => Problem::InvalidData,
        _ => Problem::Other,
    };
    crate::Error::Transport { problem, detail:format!("MTP: {error}") }
}
fn during(operation: &str, error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Transport { problem, detail } => crate::Error::Transport { problem, detail:format!("{operation}: {detail}") },
        other => other,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbNode { pub vendor: u16, pub product: u16, pub serial: Option<String>, pub bus: u8, pub address: u8 }

/// One unique match by vendor, product and serial; two serial-less twins stay unknown.
pub fn node_for(nodes: &[UsbNode], vendor: u16, product: u16, serial: Option<&str>) -> Option<(u8, u8)> {
    let mut matches = nodes.iter().filter(|n| n.vendor == vendor && n.product == product && n.serial.as_deref() == serial);
    let first = matches.next()?;
    matches.next().is_none().then_some((first.bus, first.address))
}

#[cfg(target_os = "linux")]
fn usb_nodes() -> Vec<UsbNode> {
    use nusb::MaybeFuture;
    nusb::list_devices().wait().map(|devices| devices.take(256).map(|d| UsbNode {
        vendor: d.vendor_id(), product: d.product_id(), serial: d.serial_number().map(str::to_owned),
        bus: d.busnum(), address: d.device_address(),
    }).collect()).unwrap_or_default()
}
#[cfg(not(target_os = "linux"))]
fn usb_nodes() -> Vec<UsbNode> { Vec::new() }

pub fn devices() -> Result<Vec<Device>> {
    let listed = MtpDevice::list_devices().map_err(protocol)?;
    let nodes = usb_nodes();
    Ok(listed.into_iter().map(|d| Device {
        location: d.location_id, name: d.display(),
        label: label_for(d.product.as_deref(), d.serial_number.as_deref()),
        node: node_path(node_for(&nodes, d.vendor_id, d.product_id, d.serial_number.as_deref())),
        serial: d.serial_number,
    }).collect())
}
/// The USB product string when it reads as a model name. Android-based players often report a
/// board id with a serial field as product and the chip vendor as manufacturer; neither is shown.
pub fn label_for(product: Option<&str>, serial: Option<&str>) -> Option<String> {
    let product = product?.trim();
    let identifier = product.is_empty() || product.contains(':') || product.contains("_SN")
        || serial.is_some_and(|serial| serial.len() >= 4 && product.contains(serial));
    (!identifier).then(|| product.to_owned())
}
#[cfg(target_os = "linux")]
fn node_path(found: Option<(u8, u8)>) -> Option<PathBuf> { found.map(|(bus, address)| chilpa_dirs::usb_device_node(bus, address)) }
#[cfg(not(target_os = "linux"))]
fn node_path(_found: Option<(u8, u8)>) -> Option<PathBuf> { None }
fn open(location: u64) -> Result<MtpDevice> { open_cancellable(location, &Cancellation::default()) }
fn open_cancellable(location: u64, cancel: &Cancellation) -> Result<MtpDevice> {
    let mut last = None;
    // An interrupted Android session can reject the first reopen while its server settles.
    // I retry only session establishment, with quiet gaps; I never replay a device mutation.
    for pause in [0, 2, 5] {
        for _ in 0..pause * 10 { cancel.check()?; std::thread::sleep(Duration::from_millis(100)); }
        cancel.check()?;
        match block_on(MtpDevice::builder().timeout(Duration::from_secs(30)).open_by_location(location)) {
            Ok(device) => return Ok(device),
            Err(error @ (mtp_rs::Error::PermissionDenied | mtp_rs::Error::ExclusiveAccess
                | mtp_rs::Error::Unsupported | mtp_rs::Error::NoDevice | mtp_rs::Error::AccessDenied)) => return Err(protocol(error)),
            Err(error) => last = Some(error),
        }
    }
    Err(during("opening device", protocol(last.unwrap())))
}
pub fn volumes(location: u64) -> Result<Vec<Volume>> {
    Ok(describe(location)?.volumes)
}
pub fn describe(location: u64) -> Result<Description> {
    let device = open(location)?;
    let name=device.device_info().model.clone();
    let result = block_on(device.storages()).map_err(protocol).map(|storages| storages.into_iter().map(|s| {
        let info = s.info();
        Volume { id:s.id().0, name:info.description.clone(), capacity:info.total_capacity, available:info.free_space, writable:info.is_writable }
    }).collect());
    block_on(device.close()).map_err(protocol)?;
    result.map(|volumes|Description{name,volumes})
}

/// I inspect configured roots in one read-only session across all reported volumes.
pub fn describe_identities(location: u64, roots: &[RelativePath], cancel: &Cancellation)
    -> Result<(Description, Vec<(u64, String, String)>)> {
    if roots.len() > 64 { return Err(invalid("more than 64 sync roots were requested")); }
    let device = open(location)?;
    let name = device.device_info().model.clone();
    let result = (|| {
        let storages = block_on(device.storages()).map_err(protocol)?;
        if storages.len() > 128 { return Err(invalid("more than 128 MTP volumes were reported")); }
        let mut volumes = Vec::new();
        let mut identities = Vec::new();
        for storage in storages {
            cancel.check()?;
            let info = storage.info();
            let volume = storage.id().0;
            volumes.push(Volume { id:volume, name:info.description.clone(), capacity:info.total_capacity,
                available:info.free_space, writable:info.is_writable });
            let mut transport = Mtp { device:None, storage, root:RelativePath::new("Chilpa")?, partial_reads:false, whole:false,
                folders:RefCell::default(), review:RefCell::default(), cancel:cancel.clone(),
                #[cfg(test)] listing_calls:std::cell::Cell::new(0) };
            transport.begin_review();
            for root in roots {
                cancel.check()?;
                transport.root = root.clone();
                if !transport.locate(root)?.is_some_and(|entry| entry.is_folder()) { continue; }
                if let Some(target) = chilpa_sync::inspect_target(&mut transport, cancel)? {
                    identities.push((volume, root.as_str().to_owned(), target.id));
                }
            }
        }
        Ok((Description { name, volumes }, identities))
    })();
    let closed = block_on(device.close()).map_err(protocol);
    match result { Ok(value) => { closed?; Ok(value) }, Err(error) => Err(error) }
}

pub struct Mtp {
    device: Option<MtpDevice>, storage: Storage, root: RelativePath, partial_reads: bool, whole: bool,
    folders: RefCell<BTreeMap<String, FolderRef>>,
    review: RefCell<Option<ReviewListings>>,
    cancel: Cancellation,
    #[cfg(test)] listing_calls: std::cell::Cell<usize>,
}
impl Mtp {
    pub fn open(location: u64, volume: u64, root: RelativePath) -> Result<Self> {
        Self::open_cancellable(location,volume,root,true,&Cancellation::default())
    }
    pub fn open_existing(location: u64, volume: u64, root: RelativePath) -> Result<Self> {
        Self::open_cancellable(location,volume,root,false,&Cancellation::default())
    }
    pub fn open_cancellable(location: u64, volume: u64, root: RelativePath, create: bool, cancel: &Cancellation) -> Result<Self> {
        let device = open_cancellable(location, cancel)?;
        cancel.check()?;
        let capabilities = device.capabilities();
        let partial_reads = capabilities.supports_partial_download;
        if !capabilities.can_upload || !capabilities.can_rename || !capabilities.can_delete || !capabilities.can_create_folder {
            return Err(conflict("MTP device cannot stage and publish a recoverable sync"));
        }
        let storage = block_on(device.storage(StorageId(volume))).map_err(|e| during("reading selected storage", protocol(e)))?;
        if !storage.info().is_writable { return Err(conflict("selected MTP storage is read-only")); }
        let transport = Self { device:Some(device), storage, root, partial_reads, whole:false, folders:RefCell::default(), review:RefCell::default(), cancel:cancel.clone(),
            #[cfg(test)] listing_calls:std::cell::Cell::new(0) };
        let root = transport.root.clone();
        if create { transport.ensure(&root).map_err(|e| during("preparing root folder", e))?; }
        else if !transport.locate(&root)?.is_some_and(|info| info.is_folder()) { return Err(conflict("paired MTP folder is missing")); }
        Ok(transport)
    }
    pub fn close(mut self) -> Result<()> {
        if let Some(device) = self.device.take() { block_on(device.close()).map_err(protocol)?; }
        Ok(())
    }
    fn path(&self, path: &RelativePath) -> Result<RelativePath> {
        if self.whole { return Ok(path.clone()); }
        RelativePath::new(format!("{}/{path}", self.root))
    }
    fn child(&self, parent: ObjectHandle, name: &str) -> Result<Option<ObjectInfo>> {
        self.cancel.check()?;
        if let Some(review) = self.review.borrow().as_ref() {
            if let Some(listing) = review.folders.get(&parent.0) {
                return Self::review_child(listing, name);
            }
        }
        let parent_handle = parent.0;
        let reviewing = self.review.borrow().is_some();
        let mut snapshot = BTreeMap::new();
        let mut snapshot_bytes = 0usize;
        // I consume every item, including errors, before deciding that a child is absent.
        #[cfg(test)] self.listing_calls.set(self.listing_calls.get() + 1);
        let parent = (parent != ObjectHandle::ROOT).then_some(parent);
        let operation = if parent.is_none() { "listing storage root" } else { "listing folder" };
        let mut listing = block_on(self.storage.list_objects_stream(parent)).map_err(|e| during(operation, protocol(e)))?;
        if listing.total() > MAX_ASSETS { return Err(invalid("MTP folder exceeds the sync listing budget")); }
        let mut matches = Vec::new();
        let mut kept = 0usize;
        let folded = fold_case(name);
        loop {
            self.cancel.check()?;
            let Some(item) = block_on(listing.next()) else { break };
            self.cancel.check()?;
            let info = match item.map_err(|e| during("reading directory entry", protocol(e)))? {
                ListingItem::Object(info) => info,
                ListingItem::Skipped(skipped) => return Err(protocol(skipped.error)),
            };
            let key = fold_case(&info.filename);
            if key == folded { matches.push(info.clone()); }
            if reviewing {
                snapshot_bytes = snapshot_bytes.saturating_add(info.filename.capacity() + key.capacity()
                    + std::mem::size_of::<ObjectInfo>() + 128);
                if kept >= MAX_ASSETS || snapshot_bytes + 128 > MAX_METADATA_BYTES {
                    return Err(invalid("MTP review listing exceeds its metadata budget"));
                }
                kept += 1;
                snapshot.entry(key).or_insert_with(Vec::new).push(info);
            }
        }
        if let Some(review) = self.review.borrow_mut().as_mut() {
            if review.entries + kept > MAX_ASSETS || review.bytes + snapshot_bytes + 128 > MAX_METADATA_BYTES {
                *review = ReviewListings::default();
            }
            review.entries += kept;
            review.bytes += snapshot_bytes + 128;
            review.folders.insert(parent_handle, snapshot);
        }
        Self::pick(matches.iter(), name)
    }
    /// The exact name wins whatever case twins the folder holds; with no exact entry, the single
    /// case-blind match, and two or more of them are ambiguous.
    fn pick<'a>(candidates: impl Iterator<Item = &'a ObjectInfo>, name: &str) -> Result<Option<ObjectInfo>> {
        let mut folded: Option<&ObjectInfo> = None;
        let mut shared = false;
        for info in candidates {
            if info.filename == name { return Ok(Some(info.clone())); }
            shared |= folded.is_some();
            folded = Some(info);
        }
        if shared { return Err(conflict("ambiguous or case-colliding MTP path")); }
        Ok(folded.cloned())
    }
    fn review_child(listing: &BTreeMap<String, Vec<ObjectInfo>>, name: &str) -> Result<Option<ObjectInfo>> {
        Self::pick(listing.get(&fold_case(name)).into_iter().flatten(), name)
    }
    /// Every object in one folder, bounded, from the review snapshot when one is open.
    fn children(&self, parent: ObjectHandle) -> Result<Vec<ObjectInfo>> {
        self.cancel.check()?;
        if let Some(listing) = self.review.borrow().as_ref().and_then(|review| review.folders.get(&parent.0)) {
            return Ok(listing.values().flatten().cloned().collect());
        }
        #[cfg(test)] self.listing_calls.set(self.listing_calls.get() + 1);
        let reported = (parent != ObjectHandle::ROOT).then_some(parent);
        let mut listing = block_on(self.storage.list_objects_stream(reported)).map_err(|e| during("listing folder", protocol(e)))?;
        if listing.total() > MAX_ASSETS { return Err(invalid("MTP folder exceeds the sync listing budget")); }
        let (mut items, mut bytes) = (Vec::new(), 0usize);
        loop {
            self.cancel.check()?;
            let Some(item) = block_on(listing.next()) else { break };
            match item.map_err(|e| during("reading directory entry", protocol(e)))? {
                ListingItem::Object(info) => {
                    bytes = bytes.saturating_add(info.filename.len() + std::mem::size_of::<ObjectInfo>() + 128);
                    if items.len() >= MAX_ASSETS || bytes > MAX_METADATA_BYTES { return Err(invalid("MTP folder exceeds the sync listing budget")); }
                    items.push(info);
                }
                ListingItem::Skipped(skipped) => return Err(protocol(skipped.error)),
            }
        }
        // A review keeps the listing, so reaching a child of this folder does not list it again.
        if self.review.borrow().is_some() { self.keep(parent.0, &items); }
        Ok(items)
    }
    /// Adds one folder's listing to the review snapshot within its budgets. Names that differ only
    /// in case are kept side by side.
    fn keep(&self, parent: u64, items: &[ObjectInfo]) {
        let (mut snapshot, mut bytes) = (BTreeMap::new(), 0usize);
        for info in items {
            let key = fold_case(&info.filename);
            bytes = bytes.saturating_add(info.filename.capacity() + key.capacity() + std::mem::size_of::<ObjectInfo>() + 128);
            if bytes + 128 > MAX_METADATA_BYTES { return; }
            snapshot.entry(key).or_insert_with(Vec::new).push(info.clone());
        }
        if let Some(review) = self.review.borrow_mut().as_mut() {
            if review.entries + items.len() > MAX_ASSETS || review.bytes + bytes + 128 > MAX_METADATA_BYTES {
                *review = ReviewListings::default();
            }
            review.entries += items.len();
            review.bytes += bytes + 128;
            review.folders.insert(parent, snapshot);
        }
    }
    fn locate(&self, path: &RelativePath) -> Result<Option<ObjectInfo>> {
        for pause in [0, 50, 200] {
            if pause != 0 { std::thread::sleep(Duration::from_millis(pause)); }
            match self.locate_once(path) {
                Err(crate::Error::Transport { problem:chilpa_sync::TransportProblem::StaleReference, .. }) if pause != 200 => {
                    self.folders.borrow_mut().clear();
                    if let Some(review) = self.review.borrow_mut().as_mut() { *review = ReviewListings::default(); }
                },
                result => return result,
            }
        }
        unreachable!()
    }
    fn locate_once(&self, path: &RelativePath) -> Result<Option<ObjectInfo>> {
        if self.review.borrow().is_some() {
            let mut parent = ObjectHandle::ROOT;
            let mut last = None;
            let mut parts = path.as_str().split('/').peekable();
            while let Some(part) = parts.next() {
                let Some(info) = self.child(parent, part)? else { return Ok(None) };
                if parts.peek().is_some() && !info.is_folder() { return Err(conflict("a file occupies an MTP parent folder")); }
                parent = info.handle;
                last = Some(info);
            }
            return Ok(last);
        }
        let mut parent = ObjectHandle::ROOT;
        let parts: Vec<_> = path.as_str().split('/').collect();
        let mut last = None;
        let mut prefix = String::new();
        for (index, part) in parts.iter().enumerate() {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(part);
            let ancestor = index + 1 < parts.len();
            let cached = self.folders.borrow().get(&prefix).copied();
            let info = if let Some(cached) = cached {
                let info = block_on(self.storage.get_object_info(cached.handle)).map_err(protocol)?;
                // Handles are session-local hints. I revalidate each ancestor, including root
                // parent quirks as originally reported, before resolving its children.
                if cached.parent != parent || info.parent != cached.reported_parent || info.storage_id != cached.storage
                    || info.filename != *part || !info.is_folder() {
                    self.folders.borrow_mut().clear();
                    return Err(conflict("a cached MTP folder changed its name, parent or storage"));
                }
                info
            } else {
                let Some(info) = self.child(parent, part)? else { return Ok(None) };
                if ancestor && !info.is_folder() { return Err(conflict("a file occupies an MTP parent folder")); }
                if info.is_folder() {
                    let mut folders = self.folders.borrow_mut();
                    if folders.len() == FOLDER_CACHE_LIMIT { folders.clear(); }
                    folders.insert(prefix.clone(), FolderRef { handle:info.handle, parent, reported_parent:info.parent, storage:info.storage_id });
                }
                info
            };
            parent = info.handle;
            last = Some(info);
        }
        Ok(last)
    }
    fn ensure(&self, path: &RelativePath) -> Result<ObjectHandle> {
        let mut prefix = String::new();
        for part in path.as_str().split('/') {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(part);
            let current = RelativePath::new(prefix.clone())?;
            if let Some(info) = self.locate(&current)? {
                if !info.is_folder() { return Err(conflict("a file occupies an MTP folder")); }
            } else {
                let parent = if let Some(parent) = current.parent() {
                    self.locate(&parent)?.ok_or_else(|| conflict("MTP parent folder disappeared"))?.handle
                } else { ObjectHandle::ROOT };
                // I never retry a create from its error. A later attempt resolves the path first.
                let parent = (parent != ObjectHandle::ROOT).then_some(parent);
                block_on(self.storage.create_folder(parent, part)).map_err(|e| during("creating folder", protocol(e)))?;
            }
        }
        Ok(self.locate(path)?.ok_or_else(|| conflict("new MTP folder is not visible"))?.handle)
    }
}

#[cfg(test)]
#[path = "mtp_tests.rs"]
mod tests;
impl Drop for Mtp {
    fn drop(&mut self) {
        if let Some(device) = self.device.take() { let _ = block_on(device.close()); }
    }
}

impl Transport for Mtp {
    fn set_cancellation(&mut self, cancel: &Cancellation) { self.cancel = cancel.clone(); }
    fn begin_review(&mut self) {
        self.folders.borrow_mut().clear();
        *self.review.borrow_mut() = Some(ReviewListings::default());
    }
    fn end_review(&mut self) {
        *self.review.borrow_mut() = None;
        self.folders.borrow_mut().clear();
    }
    fn available_bytes(&mut self) -> Result<u64> {
        self.cancel.check()?;
        block_on(self.storage.refresh()).map_err(protocol)?;
        if !self.storage.info().is_writable { return Err(conflict("MTP storage became read-only")); }
        Ok(self.storage.info().free_space)
    }
    fn stat(&mut self, path: &RelativePath) -> Result<Option<Entry>> {
        Ok(self.locate(&self.path(path)?)?.map(|info| Entry { size:info.size, directory:info.is_folder() }))
    }
    fn create_dir_all(&mut self, path: &RelativePath) -> Result<()> { self.end_review(); self.ensure(&self.path(path)?)?; Ok(()) }
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, cancel: &Cancellation) -> Result<()> {
        cancel.check()?;
        let info = self.locate(&self.path(path)?)?.ok_or_else(|| conflict("MTP file disappeared"))?;
        if !self.partial_reads {
            let mut download = block_on(self.storage.download(info.handle, ByteRange::Full)).map_err(protocol)?;
            while let Some(chunk) = block_on(download.next_chunk()) {
                if cancel.check().is_err() {
                    let _ = block_on(download.cancel(Duration::from_secs(3)));
                    return Err(crate::Error::Cancelled);
                }
                output.write_all(&chunk.map_err(protocol)?)?;
            }
            return Ok(());
        }
        // Bounded windows release the protocol transaction before I check cancellation or write.
        let mut download = block_on(self.storage.download_windowed(info.handle, ByteRange::Full, BUFFER_BYTES as u32)).map_err(protocol)?;
        while let Some(window) = block_on(download.next_window()) {
            cancel.check()?;
            output.write_all(&window.map_err(protocol)?)?;
        }
        Ok(())
    }
    fn write_new(&mut self, path: &RelativePath, input: &mut (dyn Read + Send), size: u64,
        cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<()> {
        self.end_review();
        cancel.check()?;
        let full = self.path(path)?;
        if self.locate(&full)?.is_some() { return Err(conflict("MTP upload destination already exists")); }
        let parent = self.ensure(&full.parent().ok_or_else(|| invalid("MTP upload has no parent"))?)?;
        let mut finished = false;
        let mut sent = 0;
        let data = futures::stream::iter(std::iter::from_fn(move || {
            if finished { return None; }
            if cancel.check().is_err() { finished = true; return Some(Err(std::io::Error::other("sync cancelled"))); }
            let mut buffer = vec![0; BUFFER_BYTES];
            match input.read(&mut buffer) {
                Ok(0) => { finished = true; None },
                Ok(n) => { buffer.truncate(n); sent += n as u64; progress(sent); Some(Ok(bytes::Bytes::from(buffer))) },
                Err(e) => { finished = true; Some(Err(e)) },
            }
        }));
        block_on(self.storage.upload(Some(parent), NewObjectInfo::file(full.filename(), size), data)).map_err(|error| protocol(error.source))?;
        cancel.check()?;
        Ok(())
    }
    // An empty folder stays over MTP (`remove_empty_dir`): deleting one there deletes whatever it
    // holds, and some players leave files written a moment ago out of the listing.
    fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()> {
        self.end_review();
        if from.parent() != to.parent() { return Err(invalid("MTP publication needs staging in the same folder")); }
        let (from, to) = (self.path(from)?, self.path(to)?);
        if self.locate(&to)?.is_some() { return Err(conflict("MTP rename destination already exists")); }
        let source = self.locate(&from)?.ok_or_else(|| conflict("MTP rename source disappeared"))?;
        block_on(self.storage.rename(source.handle, to.filename())).map_err(protocol)
    }
    fn remove_file(&mut self, path: &RelativePath) -> Result<()> {
        self.end_review();
        let info = self.locate(&self.path(path)?)?.ok_or_else(|| conflict("MTP removal target disappeared"))?;
        if info.is_folder() { return Err(conflict("MTP sync never recursively removes folders")); }
        block_on(self.storage.delete(info.handle)).map_err(protocol)
    }
    fn list(&mut self, folder: Option<&RelativePath>) -> Result<Vec<Listed>> {
        let parent = match folder {
            Some(folder) => {
                let info = self.locate(&self.path(folder)?)?.ok_or_else(|| conflict("MTP folder disappeared"))?;
                if !info.is_folder() { return Err(conflict("a file occupies an MTP folder")); }
                info.handle
            }
            None if self.whole => ObjectHandle::ROOT,
            None => self.locate(&self.root)?.filter(ObjectInfo::is_folder).ok_or_else(|| conflict("paired MTP folder is missing"))?.handle,
        };
        Ok(self.children(parent)?.into_iter()
            .map(|info| Listed { size: if info.is_folder() { 0 } else { info.size }, directory: info.is_folder(), name: info.filename, unreadable: false })
            .collect())
    }
    fn with_storage(&mut self, use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        let prefix = self.root.clone();
        self.whole = true;
        let result = use_storage(self, &prefix);
        self.whole = false;
        result.map(|()| true)
    }
    fn capacity_bytes(&mut self) -> Result<Option<u64>> {
        self.cancel.check()?;
        block_on(self.storage.refresh()).map_err(protocol)?;
        Ok(Some(self.storage.info().total_capacity))
    }
}
