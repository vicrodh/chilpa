//! What looking at files may cost, in bytes and in time.
use std::io::{Error, Read, Result, Seek, SeekFrom};
use std::time::{Duration, Instant};

/// Bytes read and time spent over every file of one look. The time is asked
/// between reads: one read that hangs on a dead mount is not cut short.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Allowance {
    pub left: u64,
    pub until: Instant,
}

impl Allowance {
    pub fn new() -> Self {
        Self { left: 32 * 1024 * 1024, until: Instant::now() + Duration::from_secs(3) }
    }

    pub fn spent(&self) -> bool {
        self.left == 0 || Instant::now() >= self.until
    }
}

/// A reader that fails once the allowance is spent.
pub(crate) struct Meter<'a, R> {
    pub from: R,
    pub allowance: &'a mut Allowance,
}

impl<R: Read> Read for Meter<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        if self.allowance.spent() {
            return Err(Error::other("the allowance is spent"));
        }
        let most = usize::try_from(self.allowance.left).unwrap_or(usize::MAX).min(into.len());
        let read = self.from.read(&mut into[..most])?;
        self.allowance.left -= read as u64;
        Ok(read)
    }
}

impl<R: Seek> Seek for Meter<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        self.from.seek(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn an_allowance_is_shared_and_ends() {
        let mut allowance = Allowance { left: 10, ..Allowance::new() };
        let mut into = [0u8; 8];
        for (file, read) in [(1, Some(8)), (2, Some(2)), (3, None)] {
            let got = Meter { from: Cursor::new([0u8; 8]), allowance: &mut allowance }.read(&mut into).ok();
            assert_eq!(got, read, "file {file}");
        }
    }

    #[test]
    fn nothing_is_read_once_its_time_is_over() {
        let mut allowance = Allowance { until: Instant::now(), ..Allowance::new() };
        assert!(Meter { from: Cursor::new([0u8; 8]), allowance: &mut allowance }.read(&mut [0u8; 8]).is_err());
    }
}
