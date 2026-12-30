//! Whether a model file has print supports, by its shape: supports are many thin pillars side by
//! side, so a level cut a little above the build plate gives many small outlines. A model without
//! them gives a few, mostly larger ones.

use std::collections::HashMap;

/// A corner of a triangle, in millimetres.
type V3 = [f32; 3];

/// Where the model is cut, above its lowest point (mm): above the feet or the raft, below most of the model.
const HEIGHTS: [f32; 3] = [1.5, 2.5, 4.0];
/// The widest outline (mm, in x and y) that can be a pillar's.
const THIN: f32 = 4.0;
/// Corners closer than this are one (mm).
const GRID: f32 = 1e-3;

/// The outlines of a cut, those of pillars among them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outlines {
    pub all: usize,
    pub thin: usize,
}

/// The thin outlines that make supports. Of 244 files looked at (`outlines_of_listed_files`),
/// those with supports had 32 or more, and nearly all others 24 or fewer. A relief of many studs,
/// as on a texture plate, can have as many as supports.
const PILLARS: usize = 25;

impl Outlines {
    /// Whether the model stands on supports.
    pub fn supports(self) -> bool {
        self.thin >= PILLARS
    }
}

/// The cut with the most thin outlines, of the triangles `triangles` gives (each time it is
/// asked; those with a corner that is no number are passed over).
pub(crate) fn outlines<I: Iterator<Item = [V3; 3]>>(triangles: impl Fn() -> I) -> Outlines {
    let triangles = || triangles().filter(|t| t.iter().flatten().all(|v| v.is_finite()));
    let bottom = triangles().flatten().map(|c| c[2]).fold(f32::INFINITY, f32::min);
    if !bottom.is_finite() {
        return Outlines::default();
    }
    let mut cuts = HEIGHTS.map(|h| Cut::new(bottom + h));
    for t in triangles() {
        cuts.iter_mut().for_each(|c| c.add(&t));
    }
    cuts.into_iter().map(Cut::outlines).max_by_key(|o| (o.thin, o.all)).unwrap_or_default()
}

/// An edge of a triangle that crosses the cut, by its corners on [`GRID`]: the triangles on its
/// two sides share it.
type Edge = [[i32; 3]; 2];

/// The outlines of the model at one height, as they grow triangle by triangle.
struct Cut {
    z: f32,
    edges: HashMap<Edge, usize>,
    /// The edges' points in the cut; `parent` links those of one outline.
    points: Vec<[f32; 2]>,
    parent: Vec<usize>,
}

impl Cut {
    fn new(z: f32) -> Cut {
        Cut { z, edges: HashMap::new(), points: Vec::new(), parent: Vec::new() }
    }

    fn add(&mut self, t: &[V3; 3]) {
        let above = t.map(|c| c[2] > self.z);
        if above == [above[0]; 3] {
            return;
        }
        // Two of its three edges cross.
        let mut first = None;
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            if above[a] != above[b] {
                let p = self.point(&t[a], &t[b]);
                match first {
                    None => first = Some(p),
                    Some(other) => self.join(other, p),
                }
            }
        }
    }

    /// The number of the point where the edge from `a` to `b` crosses.
    fn point(&mut self, a: &V3, b: &V3) -> usize {
        let on_grid = |c: &V3| c.map(|v| (v / GRID).round() as i32);
        let mut edge = [on_grid(a), on_grid(b)];
        edge.sort_unstable();
        *self.edges.entry(edge).or_insert_with(|| {
            let along = (self.z - a[2]) / (b[2] - a[2]);
            self.points.push([0, 1].map(|k| a[k] + (b[k] - a[k]) * along));
            self.parent.push(self.parent.len());
            self.parent.len() - 1
        })
    }

    fn root(&mut self, mut p: usize) -> usize {
        while self.parent[p] != p {
            self.parent[p] = self.parent[self.parent[p]];
            p = self.parent[p];
        }
        p
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.parent[a] = b;
    }

    fn outlines(mut self) -> Outlines {
        let mut boxes: HashMap<usize, [[f32; 2]; 2]> = HashMap::new();
        for p in 0..self.points.len() {
            let (root, at) = (self.root(p), self.points[p]);
            let b = boxes.entry(root).or_insert([at, at]);
            b[0] = [b[0][0].min(at[0]), b[0][1].min(at[1])];
            b[1] = [b[1][0].max(at[0]), b[1][1].max(at[1])];
        }
        let thin = boxes.values().filter(|[lo, hi]| hi[0] - lo[0] <= THIN && hi[1] - lo[1] <= THIN).count();
        Outlines { all: boxes.len(), thin }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi`, as twelve triangles.
    fn block(lo: V3, hi: V3) -> Vec<[V3; 3]> {
        let c = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] });
        [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]]
            .into_iter()
            .flat_map(|[a, b, d, e]| [[c(a), c(b), c(d)], [c(a), c(d), c(e)]])
            .collect()
    }

    #[test]
    fn pillars_are_supports_and_other_shapes_are_not() {
        let of = |t: &Vec<[V3; 3]>| outlines(|| t.iter().copied());
        let body = block([0.0, 0.0, 6.0], [40.0, 40.0, 60.0]);
        assert_eq!(of(&body), Outlines { all: 1, thin: 0 });
        let pillars = |width: f32| -> Vec<[V3; 3]> {
            let at = |i: usize| [(i % 8) as f32 * 12.0, (i / 8) as f32 * 12.0];
            (0..40).map(at).flat_map(|[x, y]| block([x, y, 0.0], [x + width, y + width, 7.0])).chain(body.clone()).collect()
        };
        assert_eq!(of(&pillars(1.0)), Outlines { all: 40, thin: 40 });
        assert!(of(&pillars(1.0)).supports());
        assert_eq!(of(&pillars(8.0)), Outlines { all: 40, thin: 0 }, "a plate of parts");
        assert_eq!(of(&Vec::new()), Outlines::default());
        assert_eq!(of(&vec![[[f32::NAN; 3]; 3]]), Outlines::default());
    }


    /// Calibration, by hand: `STL_PILLARS` names a file of lines `label TAB archive TAB member`;
    /// what each has goes to that name + `.out`, until five minutes have passed.
    #[test]
    #[ignore = "reads the archives a list names"]
    fn outlines_of_listed_files() {
        use std::io::Write;
        let list = std::env::var("STL_PILLARS").unwrap();
        let lines: Vec<String> = std::fs::read_to_string(&list).unwrap().lines().map(str::to_string).collect();
        let out = std::sync::Mutex::new(std::fs::File::create(format!("{list}.out")).unwrap());
        let (start, next) = (std::time::Instant::now(), std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    while start.elapsed().as_secs() < 300
                        && let Some(line) = lines.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let f: Vec<&str> = line.split('\t').collect();
                        let read = crate::archive::read_members(std::path::Path::new(f[1]), &[f[2].to_string()]).ok().and_then(|mut r| r.pop());
                        let Some(o) = read.and_then(|(name, bytes)| crate::render::outlines_of(&name, bytes)) else { continue };
                        writeln!(out.lock().unwrap(), "{}\t{}\t{}\t{}", f[0], o.all, o.thin, f[2]).unwrap();
                    }
                });
            }
        });
    }
}
