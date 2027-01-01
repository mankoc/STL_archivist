//! Crawler rules over archive member names: presupport classification, warnings,
//! scale detection.
//!
//! [`MemberPath`] reads member names as `pathlib` does on Windows, as the first
//! version of these rules did: empty and `.` segments vanish, a leading `X:` is a
//! drive part, and `suffix` / `stem` follow Python 3.14 (`"a."` has suffix `"."`;
//! a name of dots only has no suffix).
//!
//! Presupport filename patterns are regular expressions, case-insensitive,
//! compiled with `fancy-regex` (the defaults use a lookbehind). A pattern can
//! give up on a name (its backtracking limit): that name is checked without it.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use fancy_regex::{Regex, RegexBuilder};

/// The endings of picture files (lower case).
pub const IMAGE_SUFFIXES: &[&str] = &[".jpg", ".jpeg", ".jfif", ".png", ".webp", ".bmp", ".avif", ".gif"];
/// The endings of the archives that are catalogued.
pub const ARCHIVE_SUFFIXES: &[&str] = &[".7z", ".zip", ".rar"];

/// Whether `name` (a file name or path) ends in one of [`ARCHIVE_SUFFIXES`],
/// in any case: the only files the catalog records.
pub fn is_archive_name(name: &str) -> bool {
    let n = name.as_bytes();
    ARCHIVE_SUFFIXES.iter().any(|s| n.len() >= s.len() && n[n.len() - s.len()..].eq_ignore_ascii_case(s.as_bytes()))
}

/// Printable model files: what *Archive without printable files* looks for and
/// what a model's STL file list keeps. Sliced files (G-code, resin layer files)
/// are not among them.
const PRINTABLE_SUFFIXES: &[&str] = &[".stl", ".obj", ".3mf", ".lys", ".lyt", ".chitubox", ".ctp", ".ags"];

/// Whether member `name` is a printable model file ([`PRINTABLE_SUFFIXES`], any case).
pub fn is_printable(name: &str) -> bool {
    PRINTABLE_SUFFIXES.contains(&MemberPath::new(name).suffix_lower().as_str())
}

/// An `.stl` file, but none of those macOS keeps beside the real ones (`__MACOSX/._arm.stl`).
pub fn is_stl(name: &str) -> bool {
    let p = MemberPath::new(name);
    p.suffix_lower() == ".stl" && !p.name.starts_with("._")
}

/// What marks a model file as presupported, unless the library settings say otherwise.
pub const DEFAULT_PRESUPPORT_PATTERNS: &[&str] = &[
    r"[_ -]presupported",
    r"(?<!un)[ _-]supported\.stl$",
    r"^sup_.*\.stl$",
    r"^(?:s|\[s\])_.*\.stl$",
];

/// The warning lines, as `models.warning` stores them.
pub const WARNING_PRESUPPORTED: &str = "Models with presupported stl";
/// See [`WARNING_PRESUPPORTED`].
pub const WARNING_NO_IMAGES: &str = "Archive without images";
/// See [`WARNING_PRESUPPORTED`].
pub const WARNING_NESTED: &str = "Nested archives";
/// See [`WARNING_PRESUPPORTED`].
pub const WARNING_NO_PRINTABLE: &str = "Archive without printable files";

/// Why the rules could not be set up.
#[derive(Debug)]
pub enum RulesError {
    /// A presupport pattern that does not compile.
    Pattern(String),
}

impl fmt::Display for RulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RulesError::Pattern(m) => write!(f, "presupport pattern: {m}"),
        }
    }
}

impl std::error::Error for RulesError {}

fn ci(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("built-in pattern")
}

static PRESUPPORTED_STEM: LazyLock<Regex> = LazyLock::new(|| ci(r"[_ -]supported"));
static SCALE_MM: LazyLock<Regex> = LazyLock::new(|| ci(r"(?<!\d)(\d+)[_ ]?mm(?![A-Za-z0-9])"));
static SCALE_RATIO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?<!\d)1[/\-](\d+)(?![A-Za-z0-9])").expect("built-in pattern"));
static DEFAULT_PRESUPPORT: LazyLock<Regex> = LazyLock::new(|| {
    let alternation: Vec<String> = DEFAULT_PRESUPPORT_PATTERNS.iter().map(|p| format!("(?:{p})")).collect();
    ci(&alternation.join("|"))
});

/// A member name as `pathlib.Path(name.replace("\\", "/"))` sees it on Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPath {
    /// `parent.parts`: the drive (if any) and the directory names.
    pub parents: Vec<String>,
    /// The final component (`""` when there is none).
    pub name: String,
}

impl MemberPath {
    pub fn new(raw: &str) -> Self {
        let norm = raw.replace('\\', "/");
        let mut rest = norm.as_str();
        let mut parents = Vec::new();
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            parents.push(rest[..2].to_string());
            rest = &rest[2..];
        }
        let mut segs: Vec<&str> = rest.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
        let name = segs.pop().map(str::to_string).unwrap_or_default();
        if name.is_empty() && !parents.is_empty() {
            // "C:" alone: the drive is the whole path; its name is empty.
            return MemberPath { parents: Vec::new(), name };
        }
        parents.extend(segs.into_iter().map(str::to_string));
        MemberPath { parents, name }
    }

    /// `PurePath.suffix` (Python 3.14).
    pub fn suffix(&self) -> &str {
        crate::winpath::suffix_of(&self.name)
    }

    /// `PurePath.stem` (Python 3.14).
    pub fn stem(&self) -> &str {
        crate::winpath::stem_of(&self.name)
    }

    fn suffix_lower(&self) -> String {
        self.suffix().to_lowercase()
    }
}

/// The presupports one file stands for: `"Lychee"`, `"Chitubox"` or `"Presupported"`.
fn presupport_of(p: &MemberPath) -> Option<&'static str> {
    match p.suffix_lower().as_str() {
        ".lys" | ".lyt" => Some("Lychee"),
        ".chitu" | ".chitubox" | ".ctp" => Some("Chitubox"),
        ".ags" => Some("Presupported"),
        ".stl" => match segment_support_state(p.stem(), false) {
            Some(SupportState::Marked) => Some("Presupported"),
            Some(SupportState::Negated) => None,
            None => PRESUPPORTED_STEM.is_match(p.stem()).unwrap_or(false).then_some("Presupported"),
        },
        _ => None,
    }
}

/// What is known of the supports of an archive's files besides their names (`storage::supports`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    /// Files someone marked as not presupported: it is final.
    pub dismissed: HashSet<String>,
    /// Files whose shape has supports ([`crate::pillars`]), with the CRC-32 they had then.
    pub found: HashMap<String, u32>,
}

impl Marks {
    /// Whether the file `name` counts as presupported; `by_name`: whether its name says so.
    fn count(&self, name: &str, by_name: bool) -> bool {
        !self.dismissed.contains(name) && (by_name || self.found.contains_key(name))
    }

    /// Whether the file `name` counts as presupported: it looks so, or supports were found in it, and
    /// nobody said that it is not.
    pub fn presupported(&self, name: &str, patterns: &PresupportPatterns) -> bool {
        self.count(name, looks_presupported(name, patterns))
    }

    /// Without what was found in files that are others now, in an archive with the files `members`.
    pub fn current(&self, members: &[crate::archive::ArchiveMember]) -> Marks {
        let mut marks = self.clone();
        if !marks.found.is_empty() {
            let now: HashMap<&str, u32> = members.iter().map(|m| (m.name.as_str(), m.crc)).collect();
            marks.found.retain(|name, crc| now.get(name.as_str()) == Some(crc));
        }
        marks
    }
}

/// `detect_presupport`: `"Lychee"`, `"Chitubox"`, `"Presupported"` or `"No"`, the first that a
/// file stands for.
pub fn detect_presupport<S: AsRef<str>>(names: &[S], marks: &Marks) -> &'static str {
    let kind = |n: &str| {
        let by_name = presupport_of(&MemberPath::new(n));
        marks.count(n, by_name.is_some()).then(|| by_name.unwrap_or("Presupported"))
    };
    let found: HashSet<&str> = names.iter().filter_map(|n| kind(n.as_ref())).collect();
    ["Lychee", "Chitubox", "Presupported"].into_iter().find(|k| found.contains(k)).unwrap_or("No")
}

/// Whether the file `name` counts as presupported, for the warning or for the model's presupports.
pub fn looks_presupported(name: &str, patterns: &PresupportPatterns) -> bool {
    let p = MemberPath::new(name);
    presupport_of(&p).is_some() || is_presupported_member(&p, patterns)
}

/// Words of a folder's name that say its files have supports, besides [`SUPPORTED_WORD`].
static DIR_TOKENS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| ["ps", "sups", "support", "supports"].into_iter().collect());
/// Words that say so in a file's name too, where a `support` may be the part itself: `supported`
/// however it is misspelt, `sup`, `presup`…
static SUPPORTED_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(?:pres?)?su+p+r?o+r?t+e?d|pres?su+p+(?:r?o+r?t+)?s?|sup+)$").expect("built-in pattern"));
/// `unsupported`, `nosup`, `nonsupport`, `supportless`… however they are misspelt.
static UNSUPPORTED_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(?:un|non?|not)s[uo]+p+(?:r?o+r?t+(?:e?d|s)?)?|nops|su+p+ortless)$").expect("built-in pattern"));
static NEGATIONS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| ["un", "no", "non", "not", "without", "wo"].into_iter().collect());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SupportState {
    Marked,
    Negated,
}

/// `_segment_support_state`: tokens split on anything but `[a-z0-9]`, read in order (a number
/// at a word's end is not part of it). `folder`: the words only a folder's name says it with count.
fn segment_support_state(segment: &str, folder: bool) -> Option<SupportState> {
    let lower = segment.to_lowercase();
    let tokens: Vec<&str> =
        lower.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|t| !t.is_empty()).collect();
    let mut marked = false;
    for (i, tok) in tokens.iter().enumerate() {
        let word = tok.trim_end_matches(|c: char| c.is_ascii_digit());
        // Most words are neither: only those with a `p` are looked at closer.
        if !word.contains('p') {
            continue;
        }
        if UNSUPPORTED_WORD.is_match(word).unwrap_or(false) {
            return Some(SupportState::Negated);
        }
        let only_folders = DIR_TOKENS.contains(tok);
        if only_folders || SUPPORTED_WORD.is_match(word).unwrap_or(false) {
            if i > 0 && NEGATIONS.contains(tokens[i - 1]) {
                return Some(SupportState::Negated);
            }
            marked |= folder || !only_folders;
        }
    }
    marked.then_some(SupportState::Marked)
}

/// A presupport pattern compiled, or why it is not valid. `\Z` is what older
/// versions saved for the end of a name.
pub fn compile_pattern(p: &str) -> Result<Regex, String> {
    RegexBuilder::new(&p.replace(r"\Z", r"\z")).case_insensitive(true).build().map_err(|e| format!("not a valid regular expression ({e})"))
}

/// Compiled presupport filename patterns, with how often each gave up on a
/// name ([`PresupportPatterns::gave_up`]): share one set across a whole crawl
/// or job, and report afterwards.
#[derive(Debug)]
pub struct PresupportPatterns(Vec<Pattern>);

#[derive(Debug)]
struct Pattern {
    /// As the settings have it (`None`: the built-in defaults).
    source: Option<String>,
    rx: Regex,
    gave_up: AtomicUsize,
}

impl Pattern {
    fn new(source: Option<&str>, rx: Regex) -> Pattern {
        Pattern { source: source.map(str::to_string), rx, gave_up: AtomicUsize::new(0) }
    }
}

impl PresupportPatterns {
    /// `None`: the built-in defaults.
    pub fn new<S: AsRef<str>>(patterns: Option<&[S]>) -> Result<Self, RulesError> {
        match patterns {
            None => Ok(PresupportPatterns(vec![Pattern::new(None, DEFAULT_PRESUPPORT.clone())])),
            Some(ps) => ps
                .iter()
                .map(|p| {
                    let p = p.as_ref();
                    compile_pattern(p).map(|rx| Pattern::new(Some(p), rx)).map_err(|e| RulesError::Pattern(format!("{p}: {e}")))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(PresupportPatterns),
        }
    }

    /// Whether a pattern matches `name`. One that gives up on it (fancy-regex's
    /// backtracking limit) is counted and skipped; the others still decide.
    fn any_match(&self, name: &str) -> bool {
        self.0.iter().any(|p| {
            p.rx.is_match(name).unwrap_or_else(|_| {
                p.gave_up.fetch_add(1, Ordering::Relaxed);
                false
            })
        })
    }

    /// One line per pattern that gave up on names since these were compiled,
    /// for the log: the warnings of those names were found without it.
    pub fn gave_up(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|p| {
                let n = p.gave_up.load(Ordering::Relaxed);
                let which = match &p.source {
                    Some(s) => format!("the presupport pattern \"{s}\""),
                    None => "the built-in presupport patterns".to_string(),
                };
                (n > 0).then(|| format!("{which} gave up on {n} file name(s), too complex to check; they were checked without it"))
            })
            .collect()
    }
}

/// `_is_presupported_member`.
fn is_presupported_member(p: &MemberPath, patterns: &PresupportPatterns) -> bool {
    if p.suffix_lower() != ".stl" {
        return false;
    }
    let mut states: Vec<Option<SupportState>> = p.parents.iter().map(|s| segment_support_state(s, true)).collect();
    states.push(segment_support_state(p.stem(), false));
    if states.contains(&Some(SupportState::Negated)) {
        return false;
    }
    if states.contains(&Some(SupportState::Marked)) {
        return true;
    }
    patterns.any_match(&p.name)
}

/// Which warnings to check (the crawler's configuration flags).
#[derive(Debug, Clone, Copy)]
pub struct Checks {
    pub presupported: bool,
    pub no_images: bool,
    pub nested_archive: bool,
    pub no_printable: bool,
}

impl Default for Checks {
    fn default() -> Self {
        Checks { presupported: true, no_images: true, nested_archive: true, no_printable: true }
    }
}

/// `explain_warnings`: `(warning, members that triggered it)` in canonical order.
/// Warnings raised by an absence carry no members.
pub fn explain_warnings<S: AsRef<str>>(names: &[S], checks: Checks, patterns: &PresupportPatterns, marks: &Marks) -> Vec<(&'static str, Vec<String>)> {
    let (mut presupported, mut nested) = (Vec::new(), Vec::new());
    let (mut has_image, mut has_printable) = (false, false);
    for name in names {
        let name = name.as_ref();
        let p = MemberPath::new(name);
        let suffix = p.suffix_lower();
        if checks.no_images && IMAGE_SUFFIXES.contains(&suffix.as_str()) {
            has_image = true;
        }
        if checks.no_printable && PRINTABLE_SUFFIXES.contains(&suffix.as_str()) {
            has_printable = true;
        }
        if checks.presupported && marks.count(name, is_presupported_member(&p, patterns)) {
            presupported.push(name.to_string());
        }
        if checks.nested_archive && ARCHIVE_SUFFIXES.contains(&suffix.as_str()) {
            nested.push(name.to_string());
        }
    }
    let mut out = Vec::new();
    if checks.presupported && !presupported.is_empty() {
        out.push((WARNING_PRESUPPORTED, presupported));
    }
    if checks.no_images && !has_image {
        out.push((WARNING_NO_IMAGES, Vec::new()));
    }
    if checks.nested_archive && !nested.is_empty() {
        out.push((WARNING_NESTED, nested));
    }
    if checks.no_printable && !has_printable {
        out.push((WARNING_NO_PRINTABLE, Vec::new()));
    }
    out
}

/// `detect_warnings`: the warning lines joined with `\n` (`""` when none apply).
pub fn detect_warnings<S: AsRef<str>>(names: &[S], checks: Checks, patterns: &PresupportPatterns, marks: &Marks) -> String {
    let lines: Vec<&str> = explain_warnings(names, checks, patterns, marks).into_iter().map(|(w, _)| w).collect();
    lines.join("\n")
}

/// `detect_scale`: `"<n> mm"` and `"1/<n>"` found in each name's stem, first
/// appearance order, without duplicates.
pub fn detect_scale<S: AsRef<str>>(names: &[S]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for name in names {
        let p = MemberPath::new(name.as_ref());
        let stem = p.stem();
        for (rx, before, after) in [(&*SCALE_MM, "", " mm"), (&*SCALE_RATIO, "1/", "")] {
            for caps in rx.captures_iter(stem).flatten() {
                let n = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                let scale = format!("{before}{n}{after}");
                if seen.insert(scale.clone()) {
                    found.push(scale);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_names() {
        for yes in ["a.zip", "Studio/Dragon.7Z", "B\u{00fc}ste.RaR", "x.part1.rar"] {
            assert!(is_archive_name(yes), "{yes}");
        }
        for no in ["server.db", "a.zip.txt", "zip", "a.z", "", "B\u{00fc}ste.7"] {
            assert!(!is_archive_name(no), "{no}");
        }
    }

    #[test]
    fn member_path_matches_windows_pathlib() {
        // (name, parent parts, name, suffix, stem) from Python 3.14 WindowsPath.
        let cases: &[(&str, &[&str], &str, &str, &str)] = &[
            ("a.", &[], "a.", ".", "a"),
            (".hidden", &[], ".hidden", "", ".hidden"),
            ("x/.stl", &["x"], ".stl", "", ".stl"),
            ("dir/file.STL", &["dir"], "file.STL", ".STL", "file"),
            ("C:foo.stl", &["C:"], "foo.stl", ".stl", "foo"),
            ("a/b/../c.stl", &["a", "b", ".."], "c.stl", ".stl", "c"),
            ("a//b.stl", &["a"], "b.stl", ".stl", "b"),
            ("trail/", &[], "trail", "", "trail"),
            ("a.tar.gz", &[], "a.tar.gz", ".gz", "a.tar"),
            ("..", &[], "..", "", ".."),
            ("a/./b.stl", &["a"], "b.stl", ".stl", "b"),
            ("w\\x\\y.stl", &["w", "x"], "y.stl", ".stl", "y"),
        ];
        for &(raw, parents, name, suffix, stem) in cases {
            let p = MemberPath::new(raw);
            assert_eq!(p.parents, parents, "{raw}");
            assert_eq!((p.name.as_str(), p.suffix(), p.stem()), (name, suffix, stem), "{raw}");
        }
    }

    #[test]
    fn presupport_classification() {
        let detect_presupport = |names: &[&str]| detect_presupport(names, &Marks::default());
        assert_eq!(detect_presupport(&["a/body.stl", "x.lys"]), "Lychee");
        assert_eq!(detect_presupport(&["a.ctp", "b_supported.stl"]), "Chitubox");
        assert_eq!(detect_presupport(&["arm-Supported.stl"]), "Presupported");
        assert_eq!(detect_presupport(&["arm.ags"]), "Presupported");
        assert_eq!(detect_presupport(&["arm.ags", "x.lys"]), "Lychee");
        assert_eq!(detect_presupport(&["arm.stl", "pic.jpg"]), "No");
    }

    #[test]
    fn names_say_supported_in_many_spellings() {
        let pats = PresupportPatterns::new::<&str>(None).unwrap();
        let supported = |name: &str| (is_presupported_member(&MemberPath::new(name), &pats), presupport_of(&MemberPath::new(name)).is_some());
        for yes in [
            "Pre-supported_Kraken_Water.stl", "Files/Torso_MM_Sup.stl", "75mm_Sup_Solid.stl", "Nursblin_base_Supp.stl", "Base_Suppoted.stl",
            "tank_suppported2.stl", "vol2-02a-presupport.stl", "Presupp_Trophy.stl",
        ] {
            assert_eq!(supported(yes), (true, true), "{yes}");
        }
        for folder in ["75mm/Suported/Hero.stl", "pressuported/bangs.stl", "Hybrid_presuported/arm.stl", "Hero PS/arm.stl", "supp/a.stl"] {
            assert_eq!(supported(folder), (true, false), "{folder}");
        }
        for no in [
            "Files/Lower_support_01.stl", "Support1.stl", "HOTR_28mm_PS.stl", "belt_Superior.stl", "Super Mario/Base.stl", "suspension.stl",
            "Pose 1/Unsuported/Base.stl", "SWORD_BASE6_UNSUPORTED1.stl", "Merge-NonSupport.stl", "Supported/Orgoroth_Supportless.stl",
            "75mm/Unsopported/BASE.stl", "1pose_notsup.stl", "tank_no_suport/body.STL", "body_not_supported.stl", "psylocke/arm.stl",
        ] {
            assert_eq!(supported(no), (false, false), "{no}");
        }
    }

    #[test]
    fn supports_found_in_a_file_count_until_it_changes() {
        let pats = PresupportPatterns::new::<&str>(None).unwrap();
        let member = |crc| crate::archive::ArchiveMember { name: "arm.stl".into(), size: Some(1), crc };
        let marks = Marks { found: HashMap::from([("arm.stl".to_string(), 7)]), ..Marks::default() };
        let seen = |marks: &Marks| (detect_presupport(&["arm.stl"], marks), explain_warnings(&["arm.stl", "a.png"], Checks::default(), &pats, marks).len());
        assert_eq!(seen(&marks.current(&[member(7)])), ("Presupported", 1));
        assert_eq!(seen(&marks.current(&[member(8)])), ("No", 0));
        assert_eq!(seen(&Marks { dismissed: HashSet::from(["arm.stl".to_string()]), ..marks }), ("No", 0), "a person knows better");
    }

    #[test]
    fn files_marked_as_not_presupported_do_not_count() {
        let pats = PresupportPatterns::new::<&str>(None).unwrap();
        let names = ["Support/arm.stl", "leg_supported.stl", "x.lys", "a.png"];
        assert_eq!(names.map(|n| looks_presupported(n, &pats)), [true, true, true, false]);
        let without = |marked: &[&str]| {
            let marked = Marks { dismissed: marked.iter().map(|s| s.to_string()).collect(), ..Marks::default() };
            (detect_presupport(&names, &marked), detect_warnings(&names, Checks::default(), &pats, &marked))
        };
        assert_eq!(without(&["Support/arm.stl", "x.lys"]), ("Presupported", WARNING_PRESUPPORTED.to_string()));
        assert_eq!(without(&names[..3]), ("No", String::new()));
    }

    #[test]
    fn warnings_follow_the_python_rules() {
        let pats = PresupportPatterns::new::<&str>(None).unwrap();
        let w = |names: &[&str]| detect_warnings(names, Checks::default(), &pats, &Marks::default());
        assert_eq!(w(&["Presupported/body.stl", "a.jpg"]), WARNING_PRESUPPORTED);
        assert_eq!(w(&["supports/Unsupported/120MM_Unsup.stl", "a.jpg"]), "");
        assert_eq!(w(&["No_Supported/x.stl", "a.png"]), "");
        assert_eq!(w(&["Props/x.stl", "a.png"]), "");
        assert_eq!(w(&["body_presupported.stl", "sub.zip"]), "Models with presupported stl\nArchive without images\nNested archives");
        assert_eq!(w(&["unsupported.stl", "a.jpg"]), "");
        assert_eq!(w(&["readme.txt"]), "Archive without images\nArchive without printable files");
        // 3MF is a printable file; sliced files are not.
        assert_eq!(w(&["Plates/plate.3MF", "a.jpg"]), "");
        assert_eq!(w(&["plate.gcode", "plate.ctb", "a.jpg"]), WARNING_NO_PRINTABLE);
        assert!(is_printable("x/Bust.3mf") && is_printable("a.STL") && !is_printable("a.bgcode") && !is_printable("a.ply"));
    }

    #[test]
    fn invalid_pattern_is_an_error() {
        assert!(PresupportPatterns::new(Some(&["(unclosed"])).is_err());
    }

    #[test]
    fn custom_patterns() {
        for p in DEFAULT_PRESUPPORT_PATTERNS {
            assert!(compile_pattern(p).is_ok(), "{p}");
        }
        assert!(compile_pattern(r"\w+_sup\.stl$").is_ok());
        let pats = PresupportPatterns::new(Some(&[r"_sup\.stl\Z"])).unwrap();
        assert!(pats.any_match("a_SUP.stl"), "case-insensitive, and \\Z as saved by older versions");
        assert!(!pats.any_match("a_sup.stl.bak"));
        assert!(pats.gave_up().is_empty());
    }

    /// A pattern that gives up on a name (here at a tiny backtracking limit) is
    /// skipped for it: the other patterns and every other warning still count.
    #[test]
    fn a_pattern_that_gives_up_is_skipped_and_reported() {
        let build = |p: &str, limit: usize| RegexBuilder::new(p).case_insensitive(true).backtrack_limit(limit).build().unwrap();
        let hard = r"^(a+)+\1b";
        let pats = PresupportPatterns(vec![Pattern::new(Some(hard), build(hard, 10)), Pattern::new(Some(r"_sup\.stl$"), build(r"_sup\.stl$", 10))]);
        let names = ["aaaaaaaaaaaaaaaaaaaaaaaa.stl", "x_sup.stl", "parts.zip"];
        assert_eq!(detect_warnings(&names, Checks::default(), &pats, &Marks::default()), "Models with presupported stl\nArchive without images\nNested archives");
        let found = explain_warnings(&names, Checks::default(), &pats, &Marks::default());
        assert_eq!(found[0], (WARNING_PRESUPPORTED, vec!["x_sup.stl".to_string()]));
        assert_eq!(
            pats.gave_up(),
            [r#"the presupport pattern "^(a+)+\1b" gave up on 2 file name(s), too complex to check; they were checked without it"#]
        );
    }

    #[test]
    fn scales() {
        assert_eq!(detect_scale(&["Hero_32mm_Base.stl", "x/75 mm.stl", "1-35 tank.stl", "a_28MM.stl", "128mmx.stl"]),
                   vec!["32 mm", "75 mm", "1/35", "28 mm"]);
        assert_eq!(detect_scale(&["11/35.stl", "2028mm"]), vec!["2028 mm"]);
    }
}
