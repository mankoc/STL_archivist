//! Thumbnails of any picture (JPEG, PNG, GIF, WebP, BMP, TIFF, AVIF), decoded in this
//! process: rav1d's aborts on damaged AVIF show up here (the server decodes AVIF in a helper).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = stl_core::thumbnail::make_thumbnail(data, 64, true);
});
