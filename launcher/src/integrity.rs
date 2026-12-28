use std::{
    ffi::{OsStr, c_void},
    fs::File,
    io::Read,
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    ptr::null_mut,
};
type Ptr = *mut c_void;
const PAGE_READONLY: u32 = 2;
const FILE_MAP_READ: u32 = 4;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(
        file: Ptr,
        security: Ptr,
        protection: u32,
        hi: u32,
        lo: u32,
        name: *const u16,
    ) -> Ptr;
    fn MapViewOfFile(mapping: Ptr, access: u32, hi: u32, lo: u32, size: usize) -> Ptr;
    fn UnmapViewOfFile(address: Ptr) -> i32;
    fn CloseHandle(handle: Ptr) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        algorithm: *mut Ptr,
        id: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptHash(
        algorithm: Ptr,
        key: *const u8,
        key_len: u32,
        input: *const u8,
        count: u32,
        output: *mut u8,
        len: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: Ptr, flags: u32) -> i32;
}
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
pub fn digest(file: &mut File) -> Option<[u8; 32]> {
    let length = file.metadata().ok()?.len();
    if length == 0 || length > 128 * 1024 * 1024 {
        return None;
    }
    // Map the loader's already locked file only while verifying it. The OS
    // can reuse these pages for the module rather than filling a second buffer.
    // SAFETY: MapViewOfFile covers the exact byte count passed to BCryptHash.
    // The view has its own lifetime independent of the mapping handle.
    unsafe {
        let map = CreateFileMappingW(
            file.as_raw_handle(),
            null_mut(),
            PAGE_READONLY,
            0,
            0,
            std::ptr::null(),
        );
        if !map.is_null() {
            let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, length as usize);
            CloseHandle(map);
            if !view.is_null() {
                let hash = hash_bytes(view.cast(), length as u32);
                UnmapViewOfFile(view);
                return hash;
            }
        }
    }
    let mut buffer = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut buffer).ok()?;
    if length != buffer.len() as u64 {
        return None;
    }
    // SAFETY: a full read was verified and buffer stays live for the call.
    unsafe { hash_bytes(buffer.as_ptr(), length as u32) }
}

// SAFETY: input must point to count readable bytes until the call returns.
unsafe fn hash_bytes(input: *const u8, count: u32) -> Option<[u8; 32]> {
    let mut digest = [0u8; 32];
    let mut alg = null_mut();
    // SAFETY: all buffers and the provider handle remain alive until hashing ends.
    unsafe {
        if BCryptOpenAlgorithmProvider(
            &mut alg,
            wide(OsStr::new("SHA256")).as_ptr(),
            std::ptr::null(),
            0,
        ) < 0
        {
            return None;
        }
        let result = BCryptHash(
            alg,
            std::ptr::null(),
            0,
            input,
            count,
            digest.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(alg, 0);
        (result >= 0).then_some(digest)
    }
}
