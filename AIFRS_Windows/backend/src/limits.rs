//! A ceiling on the memory of the process that reads a statement, so a file
//! made to swell cannot take the PC with it.

/// Far more than any real statement needs.
#[cfg(windows)]
const MEMORY: usize = 1 << 30;

#[cfg(not(windows))]
pub fn cap_memory() -> bool {
    false
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn cap_memory() -> bool {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: an all-zero value is a valid "no limits" for this plain C struct.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.ProcessMemoryLimit = MEMORY;
    // SAFETY: no attributes and no name; the call only returns a new handle.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return false;
    }
    // SAFETY: the struct is the one this class names and its size is given.
    let set = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    // SAFETY: the pseudo handle of this process is always valid.
    let me = unsafe { GetCurrentProcess() };
    // SAFETY: both handles are valid. The job lasts as long as the process, so
    // its handle is left open.
    set != 0 && unsafe { AssignProcessToJobObject(job, me) } != 0
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_accepts_the_ceiling() {
        assert!(super::cap_memory());
        assert!(Vec::<u8>::new().try_reserve(2 << 30).is_err());
    }
}
