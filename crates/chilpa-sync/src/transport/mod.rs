//! The device-independent contract used by planning and journal reconciliation.

use crate::{Cancellation, Fingerprint, Result, RelativePath};
use std::io::{Read, Write};

#[derive(Clone, Copy, Debug)]
pub struct Entry { pub size: u64, pub directory: bool }

/// One entry of a folder listing. `unreadable`: the storage lists it but this system cannot open
/// it (on macOS, a FAT or exFAT name another system stored decomposed). It is never walked, and a
/// registry row at or under it stops the review instead of being taken for gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed { pub name: String, pub size: u64, pub directory: bool, pub unreadable: bool }

/// I require an exclusive session for this root until the transport is dropped.
/// Failed lookups and incomplete listings are errors, never an empty collection.
pub trait Transport {
    /// I let metadata enumeration observe the job cancellation between protocol calls.
    fn set_cancellation(&mut self, _cancel: &Cancellation) {}
    /// I allow a bounded metadata snapshot only during a read-only preview.
    fn begin_review(&mut self) {}
    /// I discard every preview hint before execution can inspect or mutate the device.
    fn end_review(&mut self) {}
    fn available_bytes(&mut self) -> Result<u64>;
    fn stat(&mut self, path: &RelativePath) -> Result<Option<Entry>>;
    fn create_dir_all(&mut self, path: &RelativePath) -> Result<()>;
    fn read(&mut self, path: &RelativePath, output: &mut dyn Write, cancel: &Cancellation) -> Result<()>;
    fn write_new(&mut self, path: &RelativePath, input: &mut (dyn Read + Send), size: u64,
        cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<()>;
    fn rename_new(&mut self, from: &RelativePath, to: &RelativePath) -> Result<()>;
    fn remove_file(&mut self, path: &RelativePath) -> Result<()>;
    /// I let a device refresh its own media index after a durable publication or removal.
    fn published(&mut self, _path: &RelativePath, _cancel: &Cancellation) -> Result<()> { Ok(()) }
    /// List one folder of this scope, or the scope's own top, without opening any file.
    fn list(&mut self, _folder: Option<&RelativePath>) -> Result<Vec<Listed>> {
        Err(crate::Error::Transport { problem: crate::TransportProblem::Unsupported, detail: "this transport cannot list folders".into() })
    }
    /// Hand `use_storage` this same session addressing the whole storage that holds the sync
    /// root, with the root's path inside it. False when the session cannot reach past its root.
    fn with_storage(&mut self, _use_storage: &mut dyn FnMut(&mut dyn Transport, &RelativePath) -> Result<()>) -> Result<bool> {
        Ok(false)
    }
    /// The largest file the storage can hold, when its format has a limit worth a warning.
    fn max_file_bytes(&mut self) -> Result<Option<u64>> { Ok(None) }
    /// Removes a folder only if it holds nothing at all, in one step the storage itself refuses
    /// otherwise. False when it stays. A transport without such a step never removes one.
    fn remove_empty_dir(&mut self, _path: &RelativePath) -> Result<bool> { Ok(false) }
    /// The fingerprint of what the storage holds, never of what this computer remembers writing.
    fn verify(&mut self, path: &RelativePath, cancel: &Cancellation, progress: &mut (dyn FnMut(u64) + Send)) -> Result<Option<Fingerprint>> {
        self.fingerprint_with_progress(path, cancel, progress)
    }
    /// The storage's total size, when the transport knows it.
    fn capacity_bytes(&mut self) -> Result<Option<u64>> { Ok(None) }

    fn fingerprint(&mut self, path: &RelativePath, cancel: &Cancellation) -> Result<Option<Fingerprint>> {
        self.fingerprint_with_progress(path, cancel, &mut |_| ())
    }
    fn fingerprint_with_progress(&mut self, path: &RelativePath, cancel: &Cancellation,
        progress: &mut (dyn FnMut(u64) + Send)) -> Result<Option<Fingerprint>> {
        let Some(info) = self.stat(path)? else { return Ok(None) };
        if info.directory { return Err(crate::conflict(format!("a directory occupies {path}"))); }
        let mut writer = crate::model::HashWriter::new(cancel);
        struct Reporting<'a> { writer:&'a mut crate::model::HashWriter, bytes:u64, progress:&'a mut (dyn FnMut(u64) + Send) }
        impl Write for Reporting<'_> {
            fn write(&mut self, bytes:&[u8]) -> std::io::Result<usize> {
                let count = self.writer.write(bytes)?;
                self.bytes += count as u64;
                (self.progress)(self.bytes);
                Ok(count)
            }
            fn flush(&mut self) -> std::io::Result<()> { self.writer.flush() }
        }
        progress(0);
        self.read(path, &mut Reporting { writer:&mut writer, bytes:0, progress }, cancel)?;
        cancel.check()?;
        let digest = writer.finish();
        if digest.size != info.size { return Err(crate::conflict(format!("device file changed while reading {path}"))); }
        Ok(Some(digest))
    }
}

#[cfg(test)]
pub(crate) mod memory;
