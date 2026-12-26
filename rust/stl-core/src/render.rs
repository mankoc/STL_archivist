//! Pictures of archives that have none: a model file of the archive drawn on the CPU (no GPU,
//! so it works in Docker), for the crawler and the "Render missing previews" job.
//!
//! The scene comes from `meshpeek_core` (as the viewer's); it is drawn flat-shaded with a
//! depth buffer, from the front right and a little above (Z is up, as for printers), fitted to
//! a square image, and supersampled for smooth edges. Supports are drawn lighter than models;
//! colours a file brings (vertex or face colours) are kept.

use std::path::Path;

use image::{Rgb, RgbImage};
use meshpeek_core::scene::{ObjectKind, Scene};
use meshpeek_core::{LoadOptions, io};

use crate::archive::{self, ArchiveMember};

/// The side of a rendered picture, before it becomes a thumbnail.
pub const RENDER_SIZE: u32 = 768;
/// The largest model file rendered (its uncompressed size).
pub const MAX_RENDER_BYTES: u64 = 256 << 20;
/// Samples per pixel side (smooth edges).
const SUPERSAMPLE: u32 = 2;
const BACKGROUND: [u8; 3] = [236, 238, 241];
const MODEL: [f32; 3] = [150.0, 172.0, 204.0];
const SUPPORT: [f32; 3] = [205.0, 205.0, 205.0];

/// The suffix of a rendered picture's image name (`<member> (rendered)`): no image
/// extension, so it is never looked for in the archive.
pub const RENDERED_SUFFIX: &str = " (rendered)";

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn normalize(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { [a[0] / l, a[1] / l, a[2] / l] } else { a }
}
fn add_scaled(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

/// The member to draw: the largest model file the viewer shows, up to [`MAX_RENDER_BYTES`]
/// (a sliced file, which carries layers rather than a model, is left out).
pub fn pick_member(members: &[ArchiveMember]) -> Option<&ArchiveMember> {
    members
        .iter()
        .filter(|m| crate::view::is_viewable(&m.name) && !is_sliced(&m.name))
        .filter(|m| m.size.is_some_and(|s| s > 0 && s <= MAX_RENDER_BYTES))
        .max_by_key(|m| m.size)
}

fn is_sliced(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".ctb", ".cbddlp", ".photon", ".goo", ".pwmx", ".gcode"].iter().any(|e| lower.ends_with(e))
}

/// A picture of the archive at `path` (its members `members`): `(image name, PNG)`, or none
/// when it has no model file to draw or the file cannot be read or loaded.
pub fn from_archive(path: &Path, members: &[ArchiveMember], unrar: &str) -> Option<(String, Vec<u8>)> {
    let member = pick_member(members)?;
    let (name, bytes) = archive::read_members_with(path, std::slice::from_ref(&member.name), unrar).ok()?.pop()?;
    let scene = io::load_data(Path::new(&name), io::Data::Owned(bytes), &LoadOptions::default()).ok()?;
    let img = render_scene(&scene, RENDER_SIZE)?;
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some((format!("{name}{RENDERED_SUFFIX}"), png.into_inner()))
}

/// The point `p` through a column-major 4x4 matrix.
fn transform(m: &[f64; 16], p: [f32; 3]) -> V3 {
    let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    let w = m[3] * x + m[7] * y + m[11] * z + m[15];
    let w = if w.abs() > 1e-12 { w } else { 1.0 };
    [(m[0] * x + m[4] * y + m[8] * z + m[12]) / w, (m[1] * x + m[5] * y + m[9] * z + m[13]) / w, (m[2] * x + m[6] * y + m[10] * z + m[14]) / w]
}

/// A triangle in world space with its colour.
struct Tri {
    p: [V3; 3],
    color: [f32; 3],
}

/// The scene's visible objects drawn on a `size` x `size` image; none when it has no
/// triangle.
pub fn render_scene(scene: &Scene, size: u32) -> Option<RgbImage> {
    let mut tris = Vec::new();
    for o in scene.objects.iter().filter(|o| o.visible) {
        let m = o.transform.to_cols_array();
        let world: Vec<V3> = o.mesh.vertices.iter().map(|&v| transform(&m, v)).collect();
        let base = if o.kind == ObjectKind::Support { SUPPORT } else { MODEL };
        for f in &o.mesh.faces {
            let [a, b, c] = f.map(|i| i as usize);
            let (Some(&pa), Some(&pb), Some(&pc)) = (world.get(a), world.get(b), world.get(c)) else { continue };
            let color = match &o.mesh.colors {
                Some(cols) if o.kind == ObjectKind::Model => {
                    let pick = |i: usize| cols.get(i).copied().unwrap_or([0, 0, 0]);
                    let (ca, cb, cc) = (pick(a), pick(b), pick(c));
                    [0, 1, 2].map(|k| (f32::from(ca[k]) + f32::from(cb[k]) + f32::from(cc[k])) / 3.0)
                }
                _ => base,
            };
            tris.push(Tri { p: [pa, pb, pc], color });
        }
    }
    if tris.is_empty() || size == 0 {
        return None;
    }
    Some(draw(&tris, size))
}

fn draw(tris: &[Tri], size: u32) -> RgbImage {
    // The camera: from the front right, a little above; Z is up.
    let eye = normalize([0.75, -1.0, 0.7]);
    let forward = [-eye[0], -eye[1], -eye[2]];
    let right = normalize(cross(forward, [0.0, 0.0, 1.0]));
    let up = cross(right, forward);
    // Light from above left of the camera.
    let light = normalize(add_scaled(add_scaled(eye, up, 0.8), right, -0.5));

    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for t in tris {
        for p in t.p {
            let s = [dot(p, right), dot(p, up)];
            for k in 0..2 {
                lo[k] = lo[k].min(s[k]);
                hi[k] = hi[k].max(s[k]);
            }
        }
    }
    let side = size * SUPERSAMPLE;
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let scale = f64::from(side) * 0.88 / span;
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let half = f64::from(side) / 2.0;
    let to_screen = |p: V3| [(dot(p, right) - centre[0]) * scale + half, half - (dot(p, up) - centre[1]) * scale, dot(p, eye)];

    let n = (side * side) as usize;
    let mut depth = vec![f64::NEG_INFINITY; n];
    let mut pixels = vec![BACKGROUND.map(f32::from); n];
    for t in tris {
        let normal = normalize(cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0])));
        let lambert = dot(normal, light).abs(); // both sides lit: files' windings vary
        let shade = (0.4 + 0.6 * lambert) as f32;
        let color = t.color.map(|c| c * shade);
        let [a, b, c] = t.p.map(to_screen);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-12 {
            continue;
        }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as u32;
        let x1 = (a[0].max(b[0]).max(c[0]).ceil().max(0.0) as u32).min(side - 1);
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as u32;
        let y1 = (a[1].max(b[1]).max(c[1]).ceil().max(0.0) as u32).min(side - 1);
        for y in y0..=y1 {
            let py = f64::from(y) + 0.5;
            for x in x0..=x1 {
                let px = f64::from(x) + 0.5;
                // Barycentric weights; the sign of the area takes either winding.
                let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                let i = (y * side + x) as usize;
                if z > depth[i] {
                    depth[i] = z;
                    pixels[i] = color;
                }
            }
        }
    }
    // Each pixel: the mean of its samples.
    let ss = SUPERSAMPLE as usize;
    RgbImage::from_fn(size, size, |x, y| {
        let mut sum = [0f32; 3];
        for dy in 0..ss {
            for dx in 0..ss {
                let i = (y as usize * ss + dy) * side as usize + x as usize * ss + dx;
                for k in 0..3 {
                    sum[k] += pixels[i][k];
                }
            }
        }
        let count = (ss * ss) as f32;
        Rgb(sum.map(|s| (s / count).round().clamp(0.0, 255.0) as u8))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshpeek_core::mesh::Mesh;
    use meshpeek_core::scene::SceneObject;

    /// A cube of side 10 with one corner at the origin, as an ASCII STL.
    fn cube_stl() -> String {
        let v = |x: u8| f32::from(x) * 10.0;
        let corners: Vec<[f32; 3]> = (0..8).map(|i| [v(i & 1), v((i >> 1) & 1), v((i >> 2) & 1)]).collect();
        let faces = [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
        let mut s = String::from("solid cube\n");
        for f in faces {
            s.push_str("facet normal 0 0 0\nouter loop\n");
            for i in f {
                let p = corners[i];
                s.push_str(&format!("vertex {} {} {}\n", p[0], p[1], p[2]));
            }
            s.push_str("endloop\nendfacet\n");
        }
        s + "endsolid cube\n"
    }

    fn scene(mesh: Mesh) -> Scene {
        Scene { objects: vec![SceneObject::new("m", mesh, "m.stl")], ..Default::default() }
    }

    #[test]
    fn a_cube_fills_the_middle_and_leaves_the_corners() {
        let scene = io::load_data(Path::new("cube.stl"), io::Data::Owned(cube_stl().into_bytes()), &LoadOptions::default()).unwrap();
        let img = render_scene(&scene, 64).unwrap();
        assert_eq!(img.dimensions(), (64, 64));
        assert_eq!(img.get_pixel(0, 0).0, BACKGROUND, "a corner is background");
        let centre = img.get_pixel(32, 32).0;
        assert_ne!(centre, BACKGROUND, "the model is drawn in the middle");
        // Three faces seen, lit differently: more than one shade of the model colour.
        let shades: std::collections::BTreeSet<[u8; 3]> = img.pixels().map(|p| p.0).filter(|p| *p != BACKGROUND).collect();
        assert!(shades.len() >= 3, "{shades:?}");
    }

    #[test]
    fn file_colours_are_drawn() {
        let mut mesh = Mesh::new(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]], vec![[0, 1, 2]]);
        mesh.colors = Some(vec![[255, 0, 0]; 3]);
        let img = render_scene(&scene(mesh), 32).unwrap();
        let red = img.pixels().filter(|p| p.0[0] > 100 && p.0[1] < 40 && p.0[2] < 40).count();
        assert!(red > 50, "{red} red pixels");
    }

    #[test]
    fn nothing_to_draw_is_no_picture() {
        assert!(render_scene(&Scene::default(), 32).is_none());
        let flat = Mesh::new(vec![[0.0, 0.0, 0.0]; 3], vec![[0, 1, 2]]);
        assert!(render_scene(&scene(flat), 32).is_some_and(|img| img.pixels().all(|p| p.0 == BACKGROUND)), "a degenerate triangle draws nothing");
    }

    #[test]
    fn the_largest_model_file_is_chosen() {
        let m = |name: &str, size: u64| ArchiveMember { name: name.into(), size: Some(size), crc: 0 };
        let members = [m("readme.txt", 900), m("small.stl", 10), m("big.obj", 500), m("print.ctb", 9000), m("huge.stl", MAX_RENDER_BYTES + 1)];
        assert_eq!(pick_member(&members).map(|m| m.name.as_str()), Some("big.obj"));
        assert!(pick_member(&[m("notes.pdf", 10)]).is_none());
    }
}
