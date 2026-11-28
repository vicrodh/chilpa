//! The driver's interface, declared from its published shape.
//!
//! An ASIO driver is a COM object whose methods after `IUnknown` break the
//! COM convention: on 32-bit Windows they are `__thiscall` (`this` in ECX),
//! while `IUnknown`'s stay `__stdcall`, and the callbacks the host hands it
//! are plain `__cdecl`. On 64-bit Windows there is one convention. Structures
//! are packed to 4 bytes. Integers the interface calls `long` are 32 bits on
//! Windows.

use std::ffi::c_void;

pub const ASE_OK: i32 = 0;
/// What `future` answers when it did what was asked: `ASE_OK` is not enough.
pub const ASE_SUCCESS: i32 = 0x3f48_47a0;

pub const ASIO_TRUE: i32 = 1;

/// `future` selectors for switching the driver between PCM and DSD.
pub const SET_IO_FORMAT: i32 = 0x2311_1961;
pub const CAN_DO_IO_FORMAT: i32 = 0x2311_2004;
pub const PCM_FORMAT: i32 = 0;
pub const DSD_FORMAT: i32 = 1;

/// Sample types this host plays.
pub const INT16_LSB: i32 = 16;
pub const INT24_LSB: i32 = 17;
pub const INT32_LSB: i32 = 18;
pub const FLOAT32_LSB: i32 = 19;
/// One-bit audio, 8 samples per byte, the first in the lowest bit.
pub const DSD_INT8_LSB1: i32 = 32;
/// One-bit audio, 8 samples per byte, the first in the highest bit.
pub const DSD_INT8_MSB1: i32 = 33;
/// One-bit audio, one sample per byte.
pub const DSD_INT8_NER8: i32 = 40;

/// Messages a driver sends through `asioMessage`.
pub const SELECTOR_SUPPORTED: i32 = 1;
pub const ENGINE_VERSION: i32 = 2;
pub const RESET_REQUEST: i32 = 3;
pub const RESYNC_REQUEST: i32 = 5;
pub const LATENCIES_CHANGED: i32 = 6;

/// What an error code says, with the driver's own words when it has any:
/// a driver that fails often says nothing at all.
pub fn explain(code: i32, said: &str) -> String {
    let meaning = match code {
        -1000 => "no input or output is present",
        -999 => "the hardware is not working",
        -998 => "a parameter was refused",
        -997 => "the driver is in the wrong mode",
        -996 => "the hardware is not moving its sample position",
        -995 => "no clock source is available",
        -994 => "the driver ran out of memory",
        _ => "an error the interface does not name",
    };
    let said = said.trim();
    if said.is_empty() {
        format!("{meaning} ({code})")
    } else {
        format!("{said} ({meaning}, {code})")
    }
}

/// The object the driver hands back: a pointer to its table of methods.
#[repr(C)]
pub struct Iasio {
    pub vtbl: *const Vtbl,
}

#[repr(C, packed(4))]
pub struct ChannelInfo {
    pub channel: i32,
    pub is_input: i32,
    pub is_active: i32,
    pub channel_group: i32,
    pub sample_type: i32,
    pub name: [u8; 32],
}

#[repr(C, packed(4))]
pub struct BufferInfo {
    pub is_input: i32,
    pub channel_num: i32,
    pub buffers: [*mut c_void; 2],
}

#[repr(C, packed(4))]
pub struct IoFormat {
    pub format_type: i32,
    pub future: [u8; 508],
}

impl IoFormat {
    pub fn new(format_type: i32) -> IoFormat {
        IoFormat { format_type, future: [0; 508] }
    }
}

#[repr(C, packed(4))]
pub struct Samples {
    pub hi: u32,
    pub lo: u32,
}

#[repr(C)]
pub struct Callbacks {
    pub buffer_switch: extern "C" fn(index: i32, direct: i32),
    pub sample_rate_did_change: extern "C" fn(rate: f64),
    pub asio_message: extern "C" fn(selector: i32, value: i32, message: *mut c_void, opt: *mut f64) -> i32,
    pub buffer_switch_time_info: extern "C" fn(time: *mut c_void, index: i32, direct: i32) -> *mut c_void,
}

macro_rules! table {
    ($abi:literal) => {
        /// The driver's methods, in the order the interface declares them.
        #[repr(C)]
        pub struct Vtbl {
            pub query_interface: unsafe extern "system" fn(*mut Iasio, *const c_void, *mut *mut c_void) -> i32,
            pub add_ref: unsafe extern "system" fn(*mut Iasio) -> u32,
            pub release: unsafe extern "system" fn(*mut Iasio) -> u32,
            pub init: unsafe extern $abi fn(*mut Iasio, *mut c_void) -> i32,
            pub get_driver_name: unsafe extern $abi fn(*mut Iasio, *mut u8),
            pub get_driver_version: unsafe extern $abi fn(*mut Iasio) -> i32,
            pub get_error_message: unsafe extern $abi fn(*mut Iasio, *mut u8),
            pub start: unsafe extern $abi fn(*mut Iasio) -> i32,
            pub stop: unsafe extern $abi fn(*mut Iasio) -> i32,
            pub get_channels: unsafe extern $abi fn(*mut Iasio, *mut i32, *mut i32) -> i32,
            pub get_latencies: unsafe extern $abi fn(*mut Iasio, *mut i32, *mut i32) -> i32,
            pub get_buffer_size: unsafe extern $abi fn(*mut Iasio, *mut i32, *mut i32, *mut i32, *mut i32) -> i32,
            pub can_sample_rate: unsafe extern $abi fn(*mut Iasio, f64) -> i32,
            pub get_sample_rate: unsafe extern $abi fn(*mut Iasio, *mut f64) -> i32,
            pub set_sample_rate: unsafe extern $abi fn(*mut Iasio, f64) -> i32,
            pub get_clock_sources: unsafe extern $abi fn(*mut Iasio, *mut c_void, *mut i32) -> i32,
            pub set_clock_source: unsafe extern $abi fn(*mut Iasio, i32) -> i32,
            pub get_sample_position: unsafe extern $abi fn(*mut Iasio, *mut Samples, *mut Samples) -> i32,
            pub get_channel_info: unsafe extern $abi fn(*mut Iasio, *mut ChannelInfo) -> i32,
            pub create_buffers: unsafe extern $abi fn(*mut Iasio, *mut BufferInfo, i32, i32, *const Callbacks) -> i32,
            pub dispose_buffers: unsafe extern $abi fn(*mut Iasio) -> i32,
            pub control_panel: unsafe extern $abi fn(*mut Iasio) -> i32,
            pub future: unsafe extern $abi fn(*mut Iasio, i32, *mut c_void) -> i32,
            pub output_ready: unsafe extern $abi fn(*mut Iasio) -> i32,
        }
    };
}

#[cfg(target_arch = "x86")]
table!("thiscall");
#[cfg(not(target_arch = "x86"))]
table!("C");

/// A loaded driver. Every call goes through its table; dropping it lets the
/// driver go.
pub struct Driver(*mut Iasio);

// The driver is only called from the thread that loaded it and from its own
// callback thread, which is how the interface is meant to be used.
unsafe impl Send for Driver {}
unsafe impl Sync for Driver {}

impl Driver {
    /// # Safety
    /// `raw` must be the interface `CoCreateInstance` returned for an ASIO
    /// driver's CLSID, with one reference that this value now owns.
    pub unsafe fn from_raw(raw: *mut Iasio) -> Driver {
        Driver(raw)
    }

    fn table(&self) -> &Vtbl {
        // SAFETY: a live COM object always points at its table.
        unsafe { &*(*self.0).vtbl }
    }

    pub fn init(&self, window: *mut c_void) -> bool {
        unsafe { (self.table().init)(self.0, window) == ASIO_TRUE }
    }

    pub fn name(&self) -> String {
        let mut buffer = [0u8; 64];
        unsafe { (self.table().get_driver_name)(self.0, buffer.as_mut_ptr()) };
        text(&buffer)
    }

    pub fn error_message(&self) -> String {
        let mut buffer = [0u8; 256];
        unsafe { (self.table().get_error_message)(self.0, buffer.as_mut_ptr()) };
        text(&buffer)
    }

    pub fn start(&self) -> i32 {
        unsafe { (self.table().start)(self.0) }
    }

    pub fn stop(&self) -> i32 {
        unsafe { (self.table().stop)(self.0) }
    }

    pub fn channels(&self) -> Result<(i32, i32), i32> {
        let (mut inputs, mut outputs) = (0, 0);
        match unsafe { (self.table().get_channels)(self.0, &mut inputs, &mut outputs) } {
            ASE_OK => Ok((inputs, outputs)),
            error => Err(error),
        }
    }

    /// Smallest, largest, preferred and granularity, in the driver's units.
    pub fn buffer_size(&self) -> Result<(i32, i32, i32, i32), i32> {
        let (mut min, mut max, mut preferred, mut granularity) = (0, 0, 0, 0);
        match unsafe { (self.table().get_buffer_size)(self.0, &mut min, &mut max, &mut preferred, &mut granularity) } {
            ASE_OK => Ok((min, max, preferred, granularity)),
            error => Err(error),
        }
    }

    pub fn can_sample_rate(&self, rate: f64) -> bool {
        unsafe { (self.table().can_sample_rate)(self.0, rate) == ASE_OK }
    }

    pub fn set_sample_rate(&self, rate: f64) -> i32 {
        unsafe { (self.table().set_sample_rate)(self.0, rate) }
    }

    /// The sample type of an output.
    pub fn output_type(&self, channel: i32) -> Result<i32, i32> {
        let mut info = ChannelInfo { channel, is_input: 0, is_active: 0, channel_group: 0, sample_type: 0, name: [0; 32] };
        match unsafe { (self.table().get_channel_info)(self.0, &mut info) } {
            ASE_OK => Ok(info.sample_type),
            error => Err(error),
        }
    }

    pub fn create_buffers(&self, infos: &mut [BufferInfo], size: i32, callbacks: &'static Callbacks) -> i32 {
        unsafe { (self.table().create_buffers)(self.0, infos.as_mut_ptr(), infos.len() as i32, size, callbacks) }
    }

    pub fn dispose_buffers(&self) -> i32 {
        unsafe { (self.table().dispose_buffers)(self.0) }
    }

    /// Switches between PCM and DSD. Only before buffers are created.
    pub fn set_io_format(&self, format_type: i32) -> bool {
        let mut format = IoFormat::new(format_type);
        let answer = unsafe { (self.table().future)(self.0, SET_IO_FORMAT, (&mut format as *mut IoFormat).cast()) };
        // `ASE_SUCCESS` is the documented answer; some drivers say `ASE_OK`.
        answer == ASE_SUCCESS || answer == ASE_OK
    }

    pub fn can_do_io_format(&self, format_type: i32) -> bool {
        let mut format = IoFormat::new(format_type);
        let answer = unsafe { (self.table().future)(self.0, CAN_DO_IO_FORMAT, (&mut format as *mut IoFormat).cast()) };
        answer == ASE_SUCCESS || answer == ASE_OK
    }

    /// Whether the driver wants `output_ready` after each buffer is filled.
    pub fn output_ready(&self) -> bool {
        unsafe { (self.table().output_ready)(self.0) == ASE_OK }
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        unsafe { (self.table().release)(self.0) };
    }
}

fn text(buffer: &[u8]) -> String {
    let end = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layouts the driver reads, as the interface declares them packed
    /// to 4 bytes: a wrong size here is a driver reading past a structure.
    #[test]
    fn the_structures_have_the_interface_s_sizes() {
        assert_eq!(std::mem::size_of::<ChannelInfo>(), 52);
        assert_eq!(std::mem::size_of::<IoFormat>(), 512);
        assert_eq!(std::mem::size_of::<Samples>(), 8);
        let pointer = std::mem::size_of::<*mut c_void>();
        assert_eq!(std::mem::size_of::<BufferInfo>(), 8 + 2 * pointer);
        assert_eq!(std::mem::size_of::<Callbacks>(), 4 * pointer);
    }

    #[test]
    fn an_error_says_its_code_when_the_driver_says_nothing() {
        assert_eq!(explain(-994, ""), "the driver ran out of memory (-994)");
        assert_eq!(explain(-1000, " device busy "), "device busy (no input or output is present, -1000)");
        assert_eq!(explain(7, ""), "an error the interface does not name (7)");
    }

    #[test]
    fn a_driver_s_name_stops_at_its_terminator() {
        assert_eq!(text(b"BRAVO-HD\0garbage"), "BRAVO-HD");
        assert_eq!(text(b"no terminator"), "no terminator");
    }
}
