//! The memory ceiling, in a process of its own: once set it stays for the
//! life of the process.
#![cfg(windows)]

#[test]
#[allow(unsafe_code)]
fn memory_past_the_ceiling_is_refused() {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    };
    // Asked of Windows itself: a sanitizer's allocator stops the process on a
    // refusal instead of reporting it.
    let ask = |bytes: usize| {
        // SAFETY: a new block wherever Windows chooses; nothing else is touched.
        let block = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                bytes,
                MEM_RESERVE | MEM_COMMIT,
                PAGE_READWRITE,
            )
        };
        if !block.is_null() {
            // SAFETY: the block just given, released whole.
            unsafe { VirtualFree(block, 0, MEM_RELEASE) };
        }
        !block.is_null()
    };
    assert!(ask(2 << 30), "the PC can give 2 GiB without the ceiling");
    assert!(aifrs_backend::limits::cap_memory());
    assert!(!ask(2 << 30));
    assert!(ask(1 << 20));
}
