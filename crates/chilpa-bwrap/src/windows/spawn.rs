//! Starting a plugin inside its container and a job that ends with Chilpa.
//!
//! `std::process::Command` cannot start a process in an AppContainer, and
//! it hands the child every inheritable handle of the host. The process is
//! made here with `CreateProcessW`, given exactly its three pipes, placed in
//! its job as it is created, and never runs a moment outside either.

use super::container::{wide, Capability, Sid};
use crate::process::NativeProcess;
use std::ffi::OsString;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows_sys::Win32::Foundation::{CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_TIMEOUT};
use windows_sys::Win32::Security::{SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES};
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
    JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
    JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemServices::SE_GROUP_ENABLED;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// Processes one plugin may run at once: itself and a few helpers.
const PROCESSES: u32 = 16;

/// A plugin's process and the job it runs in. Dropping the job's last
/// handle ends every process in it.
pub(super) struct JobProcess {
    job: OwnedHandle,
    process: OwnedHandle,
}

impl NativeProcess for JobProcess {
    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    fn terminate(&self) {
        // Ending the job ends the plugin and whatever it started; once
        // they are gone it does nothing.
        unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
    }

    fn wait(&self) {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), INFINITE) };
    }
}

/// The host's ends of a plugin's standard streams.
pub(super) struct Streams {
    pub(super) input: File,
    pub(super) output: File,
    pub(super) errors: File,
}

fn owned(handle: HANDLE) -> Option<OwnedHandle> {
    (!handle.is_null() && handle != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE)
        .then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// A pipe with one end for the child and one for the host, neither
/// inheritable: a process another thread of Chilpa starts meanwhile would
/// otherwise take a copy, and the host would never see the plugin's end
/// close. The child's end becomes inheritable only for its own creation.
fn pipe(child_reads: bool) -> Option<(OwnedHandle, OwnedHandle)> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 0,
    };
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    if unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) } == 0 {
        return None;
    }
    let (read, write) = (owned(read)?, owned(write)?);
    Some(if child_reads { (read, write) } else { (write, read) })
}

/// The job: it ends with Chilpa, caps the plugin's committed memory and
/// processes, keeps it off the user's desktop and clipboard, and a crash
/// ends it instead of waiting on an error dialog.
fn job(memory_bytes: usize) -> Option<OwnedHandle> {
    let job = owned(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    limits.BasicLimitInformation.ActiveProcessLimit = PROCESSES;
    limits.ProcessMemoryLimit = memory_bytes;
    let set = unsafe {
        SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation, (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)
    };
    if set == 0 {
        return None;
    }
    let interface = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS | JOB_OBJECT_UILIMIT_HANDLES | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    let set = unsafe {
        SetInformationJobObject(job.as_raw_handle(), JobObjectBasicUIRestrictions, (&interface as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast(),
            std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32)
    };
    (set != 0).then_some(job)
}

/// The attribute list `CreateProcessW` reads, freed with it.
struct Attributes {
    buffer: Vec<u8>,
}

impl Attributes {
    fn new(count: u32) -> Option<Self> {
        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size) };
        let mut buffer = vec![0u8; size];
        let made = unsafe { InitializeProcThreadAttributeList(buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST, count, 0, &mut size) };
        (made != 0).then_some(Self { buffer })
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST
    }

    /// Sets one attribute. `value` must outlive the process's creation.
    fn set<T>(&mut self, attribute: u32, value: *const T, size: usize) -> bool {
        unsafe { UpdateProcThreadAttribute(self.list(), 0, attribute as usize, value.cast(), size, std::ptr::null_mut(), std::ptr::null()) != 0 }
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The environment block: these variables and nothing of the host's,
/// sorted by name as Windows expects, each `NAME=value` and a final null.
fn environment(variables: &[(&str, OsString)]) -> Vec<u16> {
    let mut sorted: Vec<_> = variables.iter().collect();
    sorted.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in sorted {
        let mut line = OsString::from(name);
        line.push("=");
        line.push(value);
        block.extend(wide(line));
    }
    block.push(0);
    block
}

/// A program's path quoted for its command line, its only argument.
fn command_line(program: &Path) -> Vec<u16> {
    let mut line = OsString::from("\"");
    line.push(program);
    line.push("\"");
    wide(line)
}

/// Starts `program` in the container, in a new job, in `directory`, with
/// only `variables` and its three pipes. Nothing starts when any part of
/// the confinement cannot be set up.
pub(super) fn start(program: &Path, directory: &Path, variables: &[(&str, OsString)], container: &Sid,
    capabilities: &[Capability], memory_bytes: usize) -> Option<(JobProcess, Streams)> {
    let job = job(memory_bytes)?;
    let (child_input, input) = pipe(true)?;
    let (child_output, output) = pipe(false)?;
    let (child_errors, errors) = pipe(false)?;

    let mut granted: Vec<SID_AND_ATTRIBUTES> = capabilities.iter()
        .map(|capability| SID_AND_ATTRIBUTES { Sid: capability.as_ptr(), Attributes: SE_GROUP_ENABLED as u32 }).collect();
    let security = SECURITY_CAPABILITIES {
        AppContainerSid: container.as_ptr(),
        Capabilities: if granted.is_empty() { std::ptr::null_mut() } else { granted.as_mut_ptr() },
        CapabilityCount: granted.len() as u32,
        Reserved: 0,
    };
    let inherited: [HANDLE; 3] = [child_input.as_raw_handle(), child_output.as_raw_handle(), child_errors.as_raw_handle()];
    let jobs: [HANDLE; 1] = [job.as_raw_handle()];
    let mut attributes = Attributes::new(3)?;
    if !attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, &security, std::mem::size_of::<SECURITY_CAPABILITIES>())
        || !attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, inherited.as_ptr(), std::mem::size_of_val(&inherited))
        || !attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr(), std::mem::size_of_val(&jobs)) {
        return None;
    }

    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attributes.list();

    // The handle list names exactly these three, and the system requires
    // them inheritable; until now they were not.
    for handle in inherited {
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return None;
        }
    }
    let application = wide(program);
    let mut line = command_line(program);
    let block = environment(variables);
    let current = wide(directory);
    let mut created: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(application.as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT, block.as_ptr().cast(),
            current.as_ptr(), &startup.StartupInfo, &mut created)
    };
    drop(attributes);
    // The child holds its own copies now; the host's go.
    drop((child_input, child_output, child_errors));
    if ok == 0 {
        return None;
    }
    unsafe { CloseHandle(created.hThread) };
    let process = owned(created.hProcess)?;
    let streams = Streams { input: File::from(input), output: File::from(output), errors: File::from(errors) };
    Some((JobProcess { job, process }, streams))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_environment_is_sorted_by_name_and_ends_twice_null() {
        let block = environment(&[("b", "2".into()), ("A", "1".into())]);
        let text = String::from_utf16(&block).unwrap();
        assert_eq!(text, "A=1\0b=2\0\0");
    }

    #[test]
    fn a_program_with_spaces_is_one_argument() {
        let line = command_line(Path::new(r"C:\Program Files\x\plugin.exe"));
        assert_eq!(String::from_utf16(&line).unwrap(), "\"C:\\Program Files\\x\\plugin.exe\"\0");
    }
}
