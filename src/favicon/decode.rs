use windows::Win32::{
    Graphics::Imaging::{
        CLSID_WICImagingFactory, CLSID_WICPngDecoder, GUID_WICPixelFormat32bppPBGRA,
        GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder, IWICImagingFactory,
        WICBitmapInterpolationModeHighQualityCubic, WICConvertBitmapSource,
        WICDecodeMetadataCacheOnDemand,
    },
    System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STREAM_SEEK_END, STREAM_SEEK_SET,
    },
};

const SIDE: u32 = 32;
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_SIDE: u32 = 1024;

// Check the IHDR dimensions before asking WIC to allocate a decoded image.
fn valid_header(header: &[u8; 24]) -> bool {
    header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && header[16..]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|dimension| (1..=MAX_SIDE).contains(&u32::from_be_bytes(*dimension)))
}

/// Decode WebView2's PNG stream on its COM thread, returning straight RGBA.
pub(super) fn rgba(stream: &IStream) -> Option<Vec<u8>> {
    unsafe {
        let mut len = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len)).ok()?;
        if !(33..=MAX_BYTES).contains(&len) {
            return None;
        }
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut header = [0; 24];
        let mut read = 0;
        stream
            .Read(
                header.as_mut_ptr().cast(),
                header.len() as u32,
                Some(&mut read),
            )
            .ok()
            .ok()?;
        if read != header.len() as u32 || !valid_header(&header) {
            return None;
        }
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let decoder: IWICBitmapDecoder =
            CoCreateInstance(&CLSID_WICPngDecoder, None, CLSCTX_INPROC_SERVER).ok()?;
        decoder
            .Initialize(stream, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        let source = if (width, height) == (SIDE, SIDE) {
            WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame).ok()?
        } else {
            // Interpolate premultiplied colors so transparent edges stay clean.
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let scaler = factory.CreateBitmapScaler().ok()?;
            let input = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame).ok()?;
            scaler
                .Initialize(
                    &input,
                    SIDE,
                    SIDE,
                    WICBitmapInterpolationModeHighQualityCubic,
                )
                .ok()?;
            WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &scaler).ok()?
        };
        let mut pixels = vec![0; (SIDE * SIDE * 4) as usize];
        source
            .CopyPixels(std::ptr::null(), SIDE * 4, &mut pixels)
            .ok()?;
        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        StructuredStorage::CreateStreamOnHGlobal,
    };

    // One half-transparent red pixel.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 16, 73, 68, 65, 84, 120, 1, 1, 5, 0, 250, 255, 0, 255,
        0, 0, 128, 4, 129, 1, 128, 25, 47, 133, 176, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[test]
    fn rejects_invalid_or_oversized_png_header() {
        let mut header: [u8; 24] = PNG[..24].try_into().unwrap();
        assert!(valid_header(&header));
        header[16..20].copy_from_slice(&(MAX_SIDE + 1).to_be_bytes());
        assert!(!valid_header(&header));
        header[16..20].copy_from_slice(&0u32.to_be_bytes());
        assert!(!valid_header(&header));
        header[16..20].copy_from_slice(&1u32.to_be_bytes());
        header[0] = 0;
        assert!(!valid_header(&header));
    }

    #[test]
    fn scales_png_to_straight_rgba() {
        let pixels = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let stream = CreateStreamOnHGlobal(Default::default(), true).unwrap();
            stream
                .Write(PNG.as_ptr().cast(), PNG.len() as u32, None)
                .ok()
                .unwrap();
            let result = rgba(&stream);
            drop(stream);
            CoUninitialize();
            result.unwrap()
        };
        assert_eq!(pixels.len(), 4096);
        let center = 4 * (16 * 32 + 16);
        assert_eq!(&pixels[center..center + 4], &[255, 0, 0, 128]);
    }
}
