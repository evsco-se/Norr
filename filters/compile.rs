//! Compile the local snapshots once at build time, with the same crate as the app.
use adblock::{Engine, FilterSet};
use std::{env, fs, path::PathBuf};
use windows::Win32::Storage::Compression::{
    COMPRESS_ALGORITHM_XPRESS_HUFF, COMPRESSOR_HANDLE, CloseCompressor, Compress, CreateCompressor,
};

pub fn compile() {
    let mut rules = FilterSet::new(false);
    for path in ["filters/easylist.txt", "filters/easyprivacy.txt"] {
        println!("cargo:rerun-if-changed={path}");
        let list = fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        rules.add_filter_list(list, Default::default());
    }

    let engine = Engine::new_with_filter_set(rules);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let data = engine.serialize();
    let packed = pack(&data).expect("compress embedded filters");
    fs::write(out.join("filters.xpress"), packed).expect("write compressed filters");
    fs::write(out.join("filters.len"), data.len().to_string()).expect("write filter size");
    // Kept outside the executable. Unit tests check the round trip byte for byte.
    fs::write(out.join("filters.dat"), data).expect("write compiled filters");
}

fn pack(data: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut handle = COMPRESSOR_HANDLE::default();
    let mut packed = vec![0u8; data.len()];
    let mut size = 0;
    // SAFETY: the source and destination are disjoint, live for the call and
    // have the stated lengths. Close the compressor even if compression failed.
    unsafe {
        CreateCompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, None, &mut handle)?;
        let result = Compress(
            handle,
            Some(data.as_ptr().cast()),
            data.len(),
            Some(packed.as_mut_ptr().cast()),
            packed.len(),
            &mut size,
        );
        CloseCompressor(handle)?;
        result?;
    }
    packed.truncate(size);
    Ok(packed)
}
