//! Pictures of archives that have none: a model file of the archive drawn on the CPU (no GPU,
//! so it works in Docker), for the crawler and the "Render missing previews" job.
//!
//! The scene comes from `meshpeek_core` (as the viewer's), except for a plain binary STL, which
//! most archives hold: that is drawn from the file's bytes ([`PlainStl`]). It is drawn flat-shaded
//! with a depth buffer, from the front right and a little above (Z is up, as for printers), fitted
//! to a square image, and supersampled for smooth edges. Supports are drawn lighter than models;
//! colours a file brings (vertex or face colours) are kept.
//!
//! A crawl draws on every processor at once. So a picture is drawn in bands, whose samples fit in
//! a processor's own cache: with a whole picture's, the processors mostly waited for the memory.

use std::path::Path;

use image::RgbImage;
use meshpeek_core::scene::{ObjectKind, Scene};
use meshpeek_core::{LoadOptions, io};

use crate::archive::{self, ArchiveMember};

/// The largest side of a drawn picture.
const MAX_SIDE: u32 = 768;
/// The largest model file drawn (its uncompressed size).
const MAX_RENDER_BYTES: u64 = 256 << 20;
/// Samples per pixel side (smooth edges).
const SUPERSAMPLE: usize = 2;
/// Pixel rows of a band: 256 KB of samples in a picture of 512 pixels.
const BAND: usize = 16;
/// The part of the picture's side that the model takes.
const FILL: f32 = 0.88;
const BACKGROUND: [u8; 3] = [236, 238, 241];
const MODEL: Color = [150.0, 172.0, 204.0];
const SUPPORT: Color = [205.0, 205.0, 205.0];

/// The suffix of a rendered picture's image name (`<member> (rendered)`): no image
/// extension, so it is never looked for in the archive.
pub const RENDERED_SUFFIX: &str = " (rendered)";

/// The member to draw: the largest model file the viewer shows, up to [`MAX_RENDER_BYTES`]
/// (a sliced file, which carries layers rather than a model, is left out).
fn pick_member(members: &[ArchiveMember]) -> Option<&ArchiveMember> {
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

/// A thumbnail, at most `max_size` pixels wide, of the archive at `path` (its members
/// `members`): `(image name, JPEG)`, or none when it has no model file to draw or the file
/// cannot be read or loaded.
pub fn from_archive(path: &Path, members: &[ArchiveMember], unrar: &str, max_size: u32) -> Option<(String, Vec<u8>)> {
    let member = pick_member(members)?;
    let (name, bytes) = archive::read_members_with(path, std::slice::from_ref(&member.name), unrar).ok()?.pop()?;
    let picture = picture_of(&name, bytes, max_size)?;
    Some((format!("{name}{RENDERED_SUFFIX}"), crate::thumbnail::encode(picture).ok()?))
}

/// The model file `name` drawn, at most `max_size` pixels wide.
pub fn picture_of(name: &str, bytes: Vec<u8>, max_size: u32) -> Option<RgbImage> {
    let size = max_size.min(MAX_SIDE);
    if let Some(stl) = PlainStl::of(name, &bytes) {
        return draw(&stl, size);
    }
    let scene = io::load_data(Path::new(name), io::Data::Owned(bytes), &LoadOptions::default()).ok()?;
    draw(&Placed::of(&scene), size)
}

/// The outlines of the model file `name` cut a little above its bottom ([`crate::pillars`]);
/// none when it cannot be loaded.
pub fn outlines_of(name: &str, bytes: Vec<u8>) -> Option<crate::pillars::Outlines> {
    fn of(model: &impl Model) -> crate::pillars::Outlines {
        crate::pillars::outlines(|| (0..model.len()).filter_map(|i| Some(model.triangle(i)?.0)))
    }
    if let Some(stl) = PlainStl::of(name, &bytes) {
        return Some(of(&stl));
    }
    let scene = io::load_data(Path::new(name), io::Data::Owned(bytes), &LoadOptions::default()).ok()?;
    Some(of(&Placed::of(&scene)))
}

// ── models ───────────────────────────────────────────────────────────────────

/// Red, green and blue, 0 to 255.
type Color = [f32; 3];
type V3 = [f32; 3];

/// What is drawn: triangles, by number.
trait Model {
    fn len(&self) -> usize;
    /// Triangle `i`'s corners and colour; none when the file gives it a corner it does not have.
    /// (The corners are measured from the first triangle's first: far from 0 an `f32` is coarse.)
    fn triangle(&self, i: usize) -> Option<([V3; 3], Color)>;
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A binary STL without colours, drawn as its bytes lie: as a scene, its corners would first be
/// sorted to find the shared ones, which takes several times as long as drawing them all.
struct PlainStl<'a> {
    /// A normal, three corners, and two bytes that can hold a colour.
    records: &'a [[u8; 50]],
    origin: V3,
}

impl<'a> PlainStl<'a> {
    /// Any other file (text, with colours, of an odd size) is `meshpeek_core`'s to read.
    fn of(name: &str, bytes: &'a [u8]) -> Option<Self> {
        if !name.to_ascii_lowercase().ends_with(".stl") {
            return None;
        }
        let (header, rest) = bytes.split_at_checked(84)?;
        let (records, tail) = rest.as_chunks::<50>();
        let count = u32::from_le_bytes([header[80], header[81], header[82], header[83]]);
        let colored = || header.windows(6).any(|w| w == b"COLOR=") || records.iter().any(|r| r[49] & 0x80 != 0);
        if records.len() != count as usize || !tail.is_empty() || colored() {
            return None;
        }
        Some(PlainStl { origin: corner(records.first()?, 0), records })
    }
}

/// Corner `k` of an STL record.
fn corner(record: &[u8; 50], k: usize) -> V3 {
    let at = |i: usize| f32::from_le_bytes([record[i], record[i + 1], record[i + 2], record[i + 3]]);
    [at(12 + 12 * k), at(16 + 12 * k), at(20 + 12 * k)]
}

impl Model for PlainStl<'_> {
    fn len(&self) -> usize {
        self.records.len()
    }

    #[inline(always)]
    fn triangle(&self, i: usize) -> Option<([V3; 3], Color)> {
        let (r, o) = (&self.records[i], self.origin);
        Some(([sub(corner(r, 0), o), sub(corner(r, 1), o), sub(corner(r, 2), o)], MODEL))
    }
}

/// A scene's visible objects, where they stand in it.
struct Placed<'a>(Vec<Object<'a>>);

struct Object<'a> {
    /// The number of its first triangle.
    first: usize,
    corners: Vec<V3>,
    faces: &'a [[u32; 3]],
    /// A colour for each corner.
    colors: Option<&'a [[u8; 3]]>,
    color: Color,
}

impl<'a> Placed<'a> {
    fn of(scene: &'a Scene) -> Self {
        let mut objects = Vec::new();
        let (mut first, mut origin) = (0, None);
        for o in scene.objects.iter().filter(|o| o.visible && !o.mesh.faces.is_empty()) {
            let m = o.transform.to_cols_array();
            let world = |p: &[f32; 3]| transform(&m, *p);
            let from = *origin.get_or_insert_with(|| o.mesh.vertices.get(o.mesh.faces[0][0] as usize).map(world).unwrap_or_default());
            let corners = o.mesh.vertices.iter().map(world).map(|p| [0, 1, 2].map(|k| (p[k] - from[k]) as f32)).collect();
            let model = o.kind == ObjectKind::Model;
            let colors = o.mesh.colors.as_deref().filter(|_| model);
            objects.push(Object { first, corners, faces: &o.mesh.faces, colors, color: if model { MODEL } else { SUPPORT } });
            first += o.mesh.faces.len();
        }
        Placed(objects)
    }
}

/// The point `p` through a column-major 4x4 matrix.
fn transform(m: &[f64; 16], p: [f32; 3]) -> [f64; 3] {
    let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
    let w = m[3] * x + m[7] * y + m[11] * z + m[15];
    let w = if w.abs() > 1e-12 { w } else { 1.0 };
    [(m[0] * x + m[4] * y + m[8] * z + m[12]) / w, (m[1] * x + m[5] * y + m[9] * z + m[13]) / w, (m[2] * x + m[6] * y + m[10] * z + m[14]) / w]
}

impl Model for Placed<'_> {
    fn len(&self) -> usize {
        self.0.last().map_or(0, |o| o.first + o.faces.len())
    }

    #[inline(always)]
    fn triangle(&self, i: usize) -> Option<([V3; 3], Color)> {
        let o = &self.0[self.0.partition_point(|o| o.first <= i) - 1];
        let [a, b, c] = o.faces[i - o.first].map(|k| k as usize);
        let color = match o.colors {
            Some(colors) => {
                let of = |k: usize| colors.get(k).copied().unwrap_or_default().map(f32::from);
                let (a, b, c) = (of(a), of(b), of(c));
                [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)
            }
            None => o.color,
        };
        Some(([*o.corners.get(a)?, *o.corners.get(b)?, *o.corners.get(c)?], color))
    }
}

// ── arithmetic ───────────────────────────────────────────────────────────────

/// Four numbers, on which the compiler lets the processor work at once.
type Four = [f32; 4];

#[inline(always)]
fn four(f: impl Fn(usize) -> f32) -> Four {
    [f(0), f(1), f(2), f(3)]
}

/// The lesser of two; the second when either is no number. (`f32::min` takes longer.)
#[inline(always)]
fn less(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// The greater of two; the second when either is no number.
#[inline(always)]
fn more(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `v`, which is not below 0, rounded up. (`f32::ceil` is a call on older processors.)
#[inline(always)]
fn up(v: f32) -> i32 {
    let whole = v as i32;
    whole.saturating_add(i32::from((whole as f32) < v))
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(a: V3) -> V3 {
    let length = dot(a, a).sqrt();
    a.map(|v| v / length)
}

// ── drawing ──────────────────────────────────────────────────────────────────

/// A sample of the picture: how near the surface seen there is, above the bits of its colour.
/// Of two, the nearer is the greater. (It cannot be negative.)
type Sample = i64;

/// The bits of a colour's channel: 8, and room to add up a pixel's samples.
const CHANNEL: u32 = 12;
const COLOR_BITS: u32 = 3 * CHANNEL;
const COLOR_MASK: Sample = (1 << COLOR_BITS) - 1;
/// How near a surface can be: the background is at 0, the model from [`MARGIN`] to as much below
/// this.
const NEAREST: f32 = (1u32 << (63 - COLOR_BITS)) as f32;
/// Rounding may take a surface a little further than its corners.
const MARGIN: f32 = NEAREST / 256.0;

#[inline(always)]
fn ink(color: Color) -> Sample {
    let [r, g, b] = color.map(|c| Sample::from((c + 0.5) as i32));
    r << (2 * CHANNEL) | g << CHANNEL | b
}

/// `near`, among a sample's bits.
#[inline(always)]
fn depth(near: f32) -> Sample {
    (near * (1u64 << COLOR_BITS) as f32) as Sample
}

/// How far, in samples, a row of a triangle may reach over its edges: rounding must not leave
/// gaps between two triangles.
const SLACK: f32 = 1e-3;

/// How a model lies in the picture.
struct View {
    /// From the model to samples: the columns of a matrix, to the right, down, and nearer. The last
    /// column is added.
    place: [Four; 4],
    /// As many samples as one step nearer is long.
    step: f32,
    /// Towards the light, in samples.
    light: V3,
    /// Samples on a side of the picture.
    side: usize,
}

/// A triangle in the picture: its corners, and the box of the samples whose centres it may cover.
struct Seen {
    corners: [Four; 3],
    low: Four,
    high: Four,
}

impl Seen {
    fn rows(&self) -> std::ops::RangeInclusive<usize> {
        up(self.low[1]) as usize..=self.high[1] as usize
    }
}

impl View {
    /// A view that `model` fills; none when it has no triangle.
    fn of(model: &impl Model, side: usize) -> Option<Self> {
        // The camera: from the front right, a little above; Z is up.
        let eye = normalize([0.75, -1.0, 0.7]);
        let right = normalize(cross([0.0, 0.0, 1.0], eye));
        let upward = cross(eye, right);
        let column = |k: usize| [right[k], upward[k], eye[k], 0.0];
        let mut place = [column(0), column(1), column(2), [0.0; 4]];

        let unplaced = View { place, step: 1.0, light: eye, side };
        let (mut low, mut high, mut any) = ([f32::INFINITY; 4], [f32::NEG_INFINITY; 4], false);
        for i in 0..model.len() {
            let Some(([a, b, c], _)) = model.triangle(i) else { continue };
            let (a, b, c) = (unplaced.at(a), unplaced.at(b), unplaced.at(c));
            any = true;
            // A damaged file's numbers.
            if !(a[0] + b[0] + c[0]).is_finite() {
                continue;
            }
            low = four(|k| less(a[k], less(b[k], less(c[k], low[k]))));
            high = four(|k| more(a[k], more(b[k], more(c[k], high[k]))));
        }
        if !any {
            return None;
        }
        let span = (high[0] - low[0]).max(high[1] - low[1]).max(1e-9);
        let scale = side as f32 * FILL / span;
        // (A flat model gets some depth: how near it is would be lost in rounding.)
        let nearer = (NEAREST - 2.0 * MARGIN) / (high[2] - low[2]).max(span * 1e-3);
        for column in &mut place {
            *column = [column[0] * scale, -column[1] * scale, column[2] * nearer, 0.0];
        }
        let half = side as f32 / 2.0;
        place[3] = [half - (low[0] + high[0]) / 2.0 * scale, half + (low[1] + high[1]) / 2.0 * scale, MARGIN - low[2] * nearer, 0.0];
        // From above left of the camera.
        Some(View { place, step: scale / nearer, light: normalize([-0.5, -0.8, 1.0]), side })
    }

    #[inline(always)]
    fn at(&self, p: V3) -> Four {
        let m = &self.place;
        four(|k| m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2] + m[3][k])
    }

    /// None when no sample's centre lies in its box, as for many triangles of a dense mesh.
    #[inline(always)]
    fn see(&self, [a, b, c]: [V3; 3]) -> Option<Seen> {
        let (a, b, c) = (self.at(a), self.at(b), self.at(c));
        let last = (self.side - 1) as f32;
        let low = four(|k| more(less(a[k], less(b[k], c[k])) - 0.5 - SLACK, 0.0));
        let high = four(|k| less(more(a[k], more(b[k], c[k])) - 0.5 + SLACK, last));
        (up(low[0]) as f32 <= high[0] && up(low[1]) as f32 <= high[1]).then_some(Seen { corners: [a, b, c], low, high })
    }

    /// Draw a triangle on `samples`, whole rows of the picture from row `top` on.
    #[inline(always)]
    fn draw(&self, seen: &Seen, color: Color, samples: &mut [Sample], top: usize) {
        let Seen { corners: [a, b, c], low, high } = seen;
        let edge = |p: &Four| [p[0] - a[0], p[1] - a[1], (p[2] - a[2]) * self.step];
        let normal = cross(edge(b), edge(c));
        // Twice the triangle's area; negative when its corners go round the other way.
        let area = normal[2];
        if !(area.is_finite() && area.abs() > 1e-9) {
            return;
        }
        // Lit on both sides: files' windings vary.
        let shade = 0.4 + 0.6 * (dot(normal, self.light) / dot(normal, normal).sqrt()).abs();
        let ink = ink([color[0] * shade, color[1] * shade, color[2] * shade]);

        let first = (*seen.rows().start()).max(top);
        let last = (*seen.rows().end()).min(top + samples.len() / self.side - 1);
        let start = first as f32 + 0.5;
        // Where each edge crosses the first row, and how much further right the next: an edge on
        // the triangle's left begins its rows, one on its right ends them. The last lane is the box.
        let (x, y) = ([a[0], b[0], c[0], 0.0], [a[1], b[1], c[1], 0.0]);
        let (next_x, next_y) = ([b[0], c[0], a[0], 0.0], [b[1], c[1], a[1], 1.0]);
        let down = four(|e| next_y[e] - y[e]);
        let slope = four(|e| (next_x[e] - x[e]) / down[e]);
        let cross = four(|e| x[e] + (start - y[e]) * slope[e] - 0.5);
        let side = four(|e| down[e] * area);
        let slope = four(|e| if side[e] == 0.0 { 0.0 } else { slope[e] });
        let mut from = four(|e| if side[e] < 0.0 { cross[e] - SLACK } else { f32::NEG_INFINITY });
        let mut to = four(|e| if side[e] > 0.0 { cross[e] + SLACK } else { f32::INFINITY });
        (from[3], to[3]) = (low[0], high[0]);
        // How near the triangle is at the first row's column 0, and how much nearer to the right and
        // further down.
        let per = -1.0 / (area * self.step);
        let (right, below) = (normal[0] * per, normal[1] * per);
        let near = a[2] + (0.5 - a[0]) * right + (start - a[1]) * below;
        for y in first..=last {
            let row = (y - first) as f32;
            let (from, to) = (four(|e| from[e] + slope[e] * row), four(|e| to[e] + slope[e] * row));
            let from = up(more(more(from[0], from[1]), more(from[2], from[3])));
            let to = less(less(to[0], to[1]), less(to[2], to[3]));
            if from as f32 <= to {
                let mut at = depth(near + below * row + right * from as f32);
                let next = depth(right);
                let row = (y - top) * self.side;
                for sample in &mut samples[row + from as usize..=row + to as usize] {
                    *sample = (*sample).max(at & !COLOR_MASK | ink);
                    at = at.wrapping_add(next);
                }
            }
        }
    }
}

/// `model` drawn on a `size` x `size` image; none when it has no triangle.
fn draw(model: &impl Model, size: u32) -> Option<RgbImage> {
    if size == 0 {
        return None;
    }
    let side = size as usize * SUPERSAMPLE;
    let view = View::of(model, side)?;
    // The triangles to be seen in each band, by number.
    let rows = BAND * SUPERSAMPLE;
    let mut bands = vec![Vec::new(); side.div_ceil(rows)];
    for i in 0..model.len() {
        if let Some((corners, _)) = model.triangle(i)
            && let Some(seen) = view.see(corners)
        {
            for band in &mut bands[seen.rows().start() / rows..=seen.rows().end() / rows] {
                band.push(i as u32);
            }
        }
    }
    let mut pixels = Vec::with_capacity(size as usize * size as usize * 3);
    let mut samples = vec![0; rows * side];
    for (k, band) in bands.iter().enumerate() {
        let top = k * rows;
        let samples = &mut samples[..rows.min(side - top) * side];
        samples.fill(ink(BACKGROUND.map(f32::from)));
        for &i in band {
            if let Some((corners, color)) = model.triangle(i as usize)
                && let Some(seen) = view.see(corners)
            {
                view.draw(&seen, color, samples, top);
            }
        }
        average(samples, side, &mut pixels);
    }
    RgbImage::from_raw(size, size, pixels)
}

/// Add the pixels of whole rows of `samples`: each the mean of its samples.
fn average(samples: &[Sample], side: usize, pixels: &mut Vec<u8>) {
    let count = (SUPERSAMPLE * SUPERSAMPLE) as Sample;
    let mut columns = vec![0; side];
    for rows in samples.chunks_exact(SUPERSAMPLE * side) {
        columns.fill(0);
        for row in rows.chunks_exact(side) {
            for (sum, sample) in columns.iter_mut().zip(row) {
                *sum += sample & COLOR_MASK;
            }
        }
        for pixel in columns.as_chunks::<SUPERSAMPLE>().0 {
            let sum: Sample = pixel.iter().sum();
            pixels.extend([2 * CHANNEL, CHANNEL, 0].map(|k| (((sum >> k & ((1 << CHANNEL) - 1)) + count / 2) / count) as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshpeek_core::mesh::Mesh;
    use meshpeek_core::scene::SceneObject;

    fn render_scene(scene: &Scene, size: u32) -> Option<RgbImage> {
        draw(&Placed::of(scene), size)
    }

    fn cube() -> Vec<[V3; 3]> {
        let v = |x: u8| f32::from(x) * 10.0;
        let corners: Vec<V3> = (0..8).map(|i| [v(i & 1), v((i >> 1) & 1), v((i >> 2) & 1)]).collect();
        let faces = [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]];
        faces.iter().map(|f| f.map(|i| corners[i])).collect()
    }

    /// Triangles as an ASCII STL.
    fn text_stl(triangles: &[[V3; 3]]) -> Vec<u8> {
        let mut s = String::from("solid cube\n");
        for t in triangles {
            s.push_str("facet normal 0 0 0\nouter loop\n");
            for p in t {
                s.push_str(&format!("vertex {} {} {}\n", p[0], p[1], p[2]));
            }
            s.push_str("endloop\nendfacet\n");
        }
        (s + "endsolid cube\n").into_bytes()
    }

    /// Triangles as a binary STL.
    fn binary_stl(triangles: &[[V3; 3]]) -> Vec<u8> {
        let mut out = b"solid by name only".to_vec();
        out.resize(80, b' ');
        out.extend((triangles.len() as u32).to_le_bytes());
        for t in triangles {
            out.extend([0; 12]);
            t.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
            out.extend([0; 2]);
        }
        out
    }

    fn scene(mesh: Mesh) -> Scene {
        Scene { objects: vec![SceneObject::new("m", mesh, "m.stl")], ..Default::default() }
    }

    #[test]
    fn a_cube_fills_the_middle_and_leaves_the_corners() {
        let img = picture_of("cube.stl", text_stl(&cube()), 64).unwrap();
        assert_eq!(img.dimensions(), (64, 64));
        assert_eq!(img.get_pixel(0, 0).0, BACKGROUND, "a corner is background");
        // It is fitted: six in a hundred of the picture are free at the top and at the bottom.
        let rows: Vec<u32> = img.enumerate_pixels().filter(|(_, _, p)| p.0 != BACKGROUND).map(|(_, y, _)| y).collect();
        assert_eq!((rows.iter().min(), rows.iter().max()), (Some(&4), Some(&59)));
        // Three faces seen, lit differently.
        let shade = |x, y| img.get_pixel(x, y).0;
        let (top, left, right) = (shade(32, 14), shade(20, 40), shade(46, 40));
        assert!(top != left && left != right && right != top && ![top, left, right].contains(&BACKGROUND), "{top:?} {left:?} {right:?}");
        assert!(picture_of("cube.stl", text_stl(&cube()), 0).is_none());
        assert_eq!(picture_of("cube.stl", text_stl(&cube()), 5000).unwrap().dimensions(), (MAX_SIDE, MAX_SIDE));
    }

    /// A binary STL drawn from its bytes looks as it does through a scene, its triangles in any
    /// place, order and winding.
    #[test]
    fn a_binary_stl_is_drawn_from_its_bytes() {
        let mut triangles = cube();
        triangles.extend(cube().iter().map(|t| [t[2], t[1], t[0]].map(|p| [p[0] * 0.3 - 7.0, p[1] * 0.4 + 1.5, p[2] * 1.7 + 0.1])));
        let bytes = binary_stl(&triangles);
        let stl = PlainStl::of("Part.STL", &bytes).expect("a plain STL");
        let loaded = io::load_data(Path::new("Part.STL"), io::Data::Owned(bytes.clone()), &LoadOptions::default()).unwrap();
        let drawn = draw(&stl, 100).unwrap();
        assert!(drawn == render_scene(&loaded, 100).unwrap());
        triangles.reverse();
        let far = triangles.iter().map(|t| t.map(|p| [p[0] + 4096.0, p[1] - 8192.0, p[2]])).collect::<Vec<_>>();
        let moved = picture_of("m.stl", binary_stl(&far), 100).unwrap();
        let differ = drawn.pixels().zip(moved.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 1)).count();
        assert!(differ < 20, "{differ} pixels differ");
    }

    #[test]
    fn other_stl_files_go_through_a_scene() {
        let plain = binary_stl(&cube());
        assert!(PlainStl::of("m.stl", &plain).is_some());
        assert!(PlainStl::of("m.obj", &plain).is_none());
        assert!(PlainStl::of("m.stl", &text_stl(&cube())).is_none());
        assert!(PlainStl::of("m.stl", &binary_stl(&[])).is_none(), "no triangle");
        assert!(PlainStl::of("m.stl", &plain[..plain.len() - 1]).is_none(), "cut short");
        assert!(PlainStl::of("m.stl", &[&plain[..], b"more"].concat()).is_none());
        let mut one_red = plain.clone();
        one_red[84 + 48..84 + 50].copy_from_slice(&(0x8000u16 | 31 << 10).to_le_bytes());
        assert!(PlainStl::of("m.stl", &one_red).is_none());
        // The header's colour, for the triangles that say so with the top bit.
        let mut all_red = plain;
        all_red[20..30].copy_from_slice(b"COLOR=\xff\0\0\xff");
        all_red[84..].chunks_mut(50).for_each(|r| r[49] = 0x80);
        assert!(PlainStl::of("m.stl", &all_red).is_none());
        let img = picture_of("m.stl", all_red, 32).unwrap();
        let [r, g, b] = img.get_pixel(16, 16).0;
        assert!(r > 100 && g < 40 && b < 40, "{r} {g} {b}");
    }

    /// Nothing shows through between the triangles of a surface, small or large, nor at the borders
    /// of the bands.
    #[test]
    fn a_surface_of_many_triangles_has_no_gaps() {
        for n in [1, 7, 150] {
            // A tilted square of n x n smaller ones, cut along either diagonal.
            let at = |i: usize, j: usize| [i as f32 / n as f32 * 37.0, j as f32 / n as f32 * 41.0, (i + 2 * j) as f32 / n as f32 * 5.0];
            let mut triangles = Vec::new();
            for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
                let [a, b, c, d] = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                triangles.extend(if (i + j) % 2 == 0 { [[a, b, c], [a, c, d]] } else { [[b, c, d], [d, b, a]] });
            }
            let img = picture_of("m.stl", binary_stl(&triangles), 200).unwrap();
            let shade = img.get_pixel(100, 100).0;
            let near = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 1);
            // Along every row: background, an edge, only the surface, an edge, background.
            for y in 0..200 {
                let inside: Vec<u32> = (0..200).filter(|&x| near(img.get_pixel(x, y).0, shade)).collect();
                if let (Some(first), Some(last)) = (inside.first(), inside.last()) {
                    assert_eq!(inside.len() as u32, last - first + 1, "{n}: a gap in row {y}");
                }
            }
        }
    }

    #[test]
    fn the_nearer_surface_hides_the_other() {
        // Two squares facing the camera's side, the nearer one smaller and tilted to another shade.
        let square = |y: f32, s: f32, tilt: f32| {
            let p = |x: f32, z: f32| [x * s, y + z * tilt, z * s];
            [[p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)], [p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)]]
        };
        let (behind, front) = (square(1.0, 10.0, 0.0), square(-1.0, 3.0, 2.0));
        let drawn = |t: &[[V3; 3]]| picture_of("m.stl", binary_stl(t), 64).unwrap();
        let both = drawn(&[behind, front].concat());
        assert!(both == drawn(&[front, behind].concat()), "in any order");
        let alone = drawn(&behind).get_pixel(32, 32).0;
        assert_ne!(both.get_pixel(32, 32).0, alone);
        assert_eq!(both.get_pixel(32, 12).0, alone, "beside the nearer one");
    }

    #[test]
    fn file_colours_are_drawn() {
        let mut mesh = Mesh::new(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]], vec![[0, 1, 2]]);
        mesh.colors = Some(vec![[255, 0, 0]; 3]);
        let img = render_scene(&scene(mesh), 32).unwrap();
        let red = img.pixels().filter(|p| p.0[0] > 100 && p.0[1] < 40 && p.0[2] < 40).count();
        assert!(red > 50, "{red} red pixels");
    }

    /// Every object of a scene where it stands: hidden ones left out, supports lighter.
    #[test]
    fn a_scenes_objects_are_drawn_where_they_stand() {
        let wall = |x: f32| Mesh::new(vec![[x, 0.0, 0.0], [x + 4.0, 0.0, 0.0], [x + 4.0, 0.0, 10.0], [x, 0.0, 10.0]], vec![[0, 1, 2], [0, 2, 3]]);
        let mut s = scene(wall(0.0));
        let mut support = SceneObject::new("s", wall(0.0), "m.lys");
        support.kind = ObjectKind::Support;
        support.transform.w_axis.x = 6.0; // moved to the right
        let mut hidden = SceneObject::new("h", wall(100.0), "m.lys");
        hidden.visible = false;
        s.objects.extend([SceneObject::new("empty", Mesh::default(), "m.lys"), hidden, support]);
        let img = render_scene(&s, 100).unwrap();
        let [left, gap, right] = [30, 50, 70].map(|x| img.get_pixel(x, 50).0);
        assert_eq!(gap, BACKGROUND);
        assert!(left[2] > left[0] && right[0] == right[2] && right[0] > left[0], "{left:?} {right:?}");
        // A corner the file does not have.
        s.objects[0].mesh.faces.push([0, 1, 99]);
        assert!(render_scene(&s, 100).unwrap() == img);
    }

    #[test]
    fn nothing_to_draw_is_no_picture() {
        assert!(render_scene(&Scene::default(), 32).is_none());
        let flat = Mesh::new(vec![[0.0, 0.0, 0.0]; 3], vec![[0, 1, 2]]);
        assert!(render_scene(&scene(flat), 32).is_some_and(|img| img.pixels().all(|p| p.0 == BACKGROUND)), "a degenerate triangle draws nothing");
    }

    /// Numbers that are none, or endless, leave out their triangle and no other.
    #[test]
    fn damaged_numbers_leave_the_rest() {
        let whole = picture_of("m.stl", binary_stl(&cube()), 50).unwrap();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for at in 0..9 {
                let mut triangles = cube();
                triangles.push([[1.0; 3]; 3]);
                triangles[12][at / 3][at % 3] = bad;
                assert!(picture_of("m.stl", binary_stl(&triangles), 50).unwrap() == whole, "{bad} at {at}");
            }
        }
        for huge in [1e30, f32::MAX, f32::MIN_POSITIVE] {
            let triangles: Vec<[V3; 3]> = cube().iter().map(|t| t.map(|p| p.map(|v| (v - 5.0) * huge))).collect();
            picture_of("m.stl", binary_stl(&triangles), 50).unwrap();
        }
    }

    #[test]
    fn the_largest_model_file_is_chosen() {
        let m = |name: &str, size: u64| ArchiveMember { name: name.into(), size: Some(size), crc: 0 };
        let members = [m("readme.txt", 900), m("small.stl", 10), m("big.obj", 500), m("print.ctb", 9000), m("huge.stl", MAX_RENDER_BYTES + 1)];
        assert_eq!(pick_member(&members).map(|m| m.name.as_str()), Some("big.obj"));
        assert!(pick_member(&[m("notes.pdf", 10)]).is_none());
    }
}
