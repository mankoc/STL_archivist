//! Golden outputs: the stored perceptual hashes (`"2:"` + 32 hex) and AI embeddings must stay
//! comparable with what a library already holds, so an upgrade of a decoder or of the
//! resampler that changes a pixel must fail here rather than quietly degrade Duplicates and
//! Find by Image. A deliberate change updates these values, with a changelog note (and for
//! dHash a new format number, `dhash::parse`).
//!
//! The images (`tests/data/golden_*`) were made once with Pillow: the application's logo at
//! 192 px (PNG with alpha), Mandelbrot sets over gradients as a 320 × 240 JPEG and a
//! 3000 × 2040 one (decoded shrunk, by the JPEG's DCT scaling); `quads_444.avif` is the AVIF.

use stl_core::{clip, dhash};

const IMAGES: [(&str, &[u8]); 4] = [
    ("golden_logo.png", include_bytes!("data/golden_logo.png")),
    ("golden_photo.jpg", include_bytes!("data/golden_photo.jpg")),
    ("golden_large.jpg", include_bytes!("data/golden_large.jpg")),
    ("quads_444.avif", include_bytes!("data/quads_444.avif")),
];

/// `(image, stored dHash)`.
const DHASHES: [(&str, &str); 4] = [
    ("golden_logo.png", "2:6cdef1c68a3e028068c8e1c090f0d496"),
    ("golden_photo.jpg", "2:0000000000000000e090989498906068"),
    ("golden_large.jpg", "2:090416060f0d08180000040404050808"),
    ("quads_444.avif", "2:000fd00f0ff00f002424242424242424"),
];

/// `(image, mean of each channel, values at SAMPLES)` of the CLIP input tensor.
const CLIP: [(&str, [f64; 3], [f32; 4]); 4] = [
    ("golden_logo.png", [-1.3150060669320887, -1.0376787751745316, -0.7861459035472568], [-1.7922626, 0.67487156, -1.7520971, -1.4802198]),
    ("golden_photo.jpg", [-1.5724810794895625, 0.16162246011035397, -1.262911204985926], [-1.6900735, -1.7922626, 2.059876, -1.2811389]),
    ("golden_large.jpg", [0.06313912751239532, -1.6621228765551845, -1.3907897860363447], [-1.1791286, 0.061737604, -1.7520971, -1.4659997]),
    ("quads_444.avif", [0.1363214876123957, 0.19181174760082545, 0.42748903506153324], [1.4193913, 0.16392669, -1.1517864, -0.9256371]),
];

/// Indices into the `(3, 224, 224)` tensor: corners and centre of different channels.
const SAMPLES: [usize; 4] = [0, 224 * 112 + 112, 224 * 224 + 224 * 223 + 5, 2 * 224 * 224 + 224 * 60 + 200];

fn image(name: &str) -> &'static [u8] {
    IMAGES.iter().find(|(n, _)| *n == name).unwrap().1
}

#[test]
fn dhashes_are_unchanged() {
    let got: Vec<(&str, String)> = DHASHES.iter().map(|(n, _)| (*n, format!("2:{:032x}", dhash::dhash(image(n)).unwrap()))).collect();
    let want: Vec<(&str, String)> = DHASHES.iter().map(|(n, h)| (*n, h.to_string())).collect();
    assert_eq!(got, want);
}

#[test]
fn clip_inputs_are_unchanged() {
    let n = (clip::INPUT * clip::INPUT) as usize;
    let got: Vec<(Vec<f64>, Vec<f32>)> = CLIP
        .iter()
        .map(|(name, _, _)| {
            let t = clip::preprocess(image(name)).unwrap();
            assert_eq!(t.len(), 3 * n);
            let means: Vec<f64> = (0..3).map(|c| t[c * n..(c + 1) * n].iter().map(|&v| f64::from(v)).sum::<f64>() / n as f64).collect();
            let samples: Vec<f32> = SAMPLES.iter().map(|&i| t[i]).collect();
            // The lines to paste into CLIP after a deliberate change (`-- --nocapture`).
            println!("(\"{name}\", {means:?}, {samples:?}),");
            (means, samples)
        })
        .collect();
    for ((name, means, samples), (got_means, got_samples)) in CLIP.iter().zip(&got) {
        // Means to 1e-6 (a few pixels a level off); single values to well under one level of 255 (≈ 0.015 after STD).
        for c in 0..3 {
            assert!((got_means[c] - means[c]).abs() < 1e-6, "{name}: channel {c} mean {} (pinned {})", got_means[c], means[c]);
        }
        for (i, (g, w)) in got_samples.iter().zip(samples).enumerate() {
            assert!((g - w).abs() < 1e-3, "{name}: sample {i} is {g} (pinned {w})");
        }
    }
}
