//! Share the immutable filter cache between Norr processes. A completed
//! update replaces the path, never the contents of a file in use.
use super::MAX_ENGINE;
use std::{
    fs::File,
    io::{self, Read},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{
            FILE_SHARE_DELETE, FILE_SHARE_READ, GetFinalPathNameByHandleW,
            GetVolumeInformationByHandleW, VOLUME_NAME_GUID,
        },
        System::{
            Memory::{
                CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
                PAGE_READONLY, PrefetchVirtualMemory, UnmapViewOfFile, WIN32_MEMORY_RANGE_ENTRY,
            },
            SystemServices::FILE_SUPPORTS_POSIX_UNLINK_RENAME,
            Threading::GetCurrentProcess,
        },
    },
    core::PCWSTR,
};

pub struct EngineData(Storage);

enum Storage {
    Shared(View),
    Owned(Vec<u8>),
}

impl From<Vec<u8>> for EngineData {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Storage::Owned(bytes))
    }
}

impl EngineData {
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        if let Some(view) = View::open(path) {
            return Ok(Self(Storage::Shared(view)));
        }
        // A writer, a remote volume or a failed mapping requires a snapshot.
        // Bound the read even if another window replaced the file meanwhile.
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        if len == 0 || len > MAX_ENGINE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::with_capacity(len as usize + 1);
        file.take(MAX_ENGINE + 1).read_to_end(&mut bytes)?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_ENGINE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes.into())
    }
}

impl AsRef<[u8]> for EngineData {
    fn as_ref(&self) -> &[u8] {
        match &self.0 {
            Storage::Owned(bytes) => bytes,
            // SAFETY: the view covers exactly len bytes. The view and the
            // handle excluding writers live at least as long as this borrow.
            Storage::Shared(view) => unsafe {
                std::slice::from_raw_parts(view.address.Value.cast(), view.len)
            },
        }
    }
}

struct View {
    _guard: File,
    address: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}

// SAFETY: the process-wide mapping has no thread affinity. The private
// owner exposes only immutable slices and unmaps after the last borrow.
unsafe impl Send for View {}
unsafe impl Sync for View {}

impl View {
    fn open(path: &Path) -> Option<Self> {
        // CreateFileW without FILE_SHARE_WRITE rejects both existing writers
        // and writable file mappings, and prevents new ones until Drop.
        let file = File::options()
            .read(true)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
            .open(path)
            .ok()?;
        let len = file.metadata().ok()?.len();
        if len == 0 || len > MAX_ENGINE {
            return None;
        }
        let handle = HANDLE(file.as_raw_handle());
        let mut flags = 0;
        // SAFETY: all calls use the same live File and bounded output buffers.
        let address = unsafe {
            // Network shares lack local volume GUID paths. Require support for
            // std::fs::rename replacing the path even with readers still open.
            let mut path = [0; 512];
            let n = GetFinalPathNameByHandleW(handle, &mut path, VOLUME_NAME_GUID);
            if n == 0 || n as usize >= path.len() {
                return None;
            }
            GetVolumeInformationByHandleW(handle, None, None, None, Some(&mut flags), None).ok()?;
            if flags & FILE_SUPPORTS_POSIX_UNLINK_RENAME == 0 {
                return None;
            }
            let map = CreateFileMappingW(handle, None, PAGE_READONLY, 0, 0, PCWSTR::null()).ok()?;
            let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, len as usize);
            // The view retains its own reference to the mapping object.
            let _ = CloseHandle(map);
            view
        };
        if address.Value.is_null() {
            return None;
        }
        // Request the pages on the loader thread before the UI validates the
        // checksum. A failed prefetch is harmless; normal paging still works.
        let range = WIN32_MEMORY_RANGE_ENTRY {
            VirtualAddress: address.Value,
            NumberOfBytes: len as usize,
        };
        // SAFETY: the live read-only view covers the entire bounded range.
        let _ = unsafe { PrefetchVirtualMemory(GetCurrentProcess(), &[range], 0) };
        Some(Self {
            _guard: file,
            address,
            len: len as usize,
        })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: a successful view is owned exactly once, with _guard still open.
        let _ = unsafe { UnmapViewOfFile(self.address) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{blocker::Blocker, filters::ENGINE, navigation::Settings};
    use std::{fs, time::SystemTime};
    use windows::Win32::System::Memory::{FILE_MAP_WRITE, PAGE_READWRITE};

    fn with_cache(test: impl FnOnce(&Path)) {
        let id = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("norr-map-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut set = adblock::FilterSet::new(false);
        set.add_filter_list("||mapped.example^".into(), Default::default());
        let bytes = adblock::Engine::new_with_filter_set(set).serialize();
        Settings::write_profile_file(&dir, ENGINE, &bytes).unwrap();
        test(&dir.join(ENGINE));
        fs::remove_file(dir.join(ENGINE)).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn mapped_readers_keep_old_bytes_across_atomic_updates_and_reject_corruption() {
        with_cache(|path| {
            let first = EngineData::load(path).unwrap();
            let second = EngineData::load(path).unwrap();
            assert!(matches!(first.0, Storage::Shared(_)));
            assert!(matches!(second.0, Storage::Shared(_)));
            assert!(File::options().write(true).open(path).is_err());
            let mut blocker = Blocker::default();
            assert!(blocker.replace(first));
            let mut corrupt = second.as_ref().to_vec();
            *corrupt.last_mut().unwrap() ^= 1;
            Settings::write_profile_file(path.parent().unwrap(), ENGINE, &corrupt).unwrap();
            assert_ne!(second.as_ref(), corrupt.as_slice());
            let changed = EngineData::load(path).unwrap();
            assert_eq!(changed.as_ref(), corrupt.as_slice());
            assert!(!blocker.replace(changed));
            assert!(blocker.blocks_resource("https://mapped.example/a", None, "script"));
        });
    }

    #[test]
    fn writable_view_outliving_handles_forces_a_private_snapshot() {
        with_cache(|path| {
            let file = File::options().read(true).write(true).open(path).unwrap();
            // SAFETY: this test owns the file and keeps the view until unmap.
            let view = unsafe {
                let map = CreateFileMappingW(
                    HANDLE(file.as_raw_handle()),
                    None,
                    PAGE_READWRITE,
                    0,
                    0,
                    PCWSTR::null(),
                )
                .unwrap();
                let view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 0);
                CloseHandle(map).unwrap();
                view
            };
            assert!(!view.Value.is_null());
            drop(file);
            let snapshot = EngineData::load(path);
            // SAFETY: the writable test view is still live and not borrowed.
            unsafe { UnmapViewOfFile(view).unwrap() };
            let snapshot = snapshot.unwrap();
            assert!(matches!(snapshot.0, Storage::Owned(_)));
            assert!(Blocker::default().replace(snapshot));
        });
    }
}
