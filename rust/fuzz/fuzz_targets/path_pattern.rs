//! Path patterns and the paths they parse: the input is "pattern\npath".
#![no_main]
use libfuzzer_sys::fuzz_target;
use stl_core::path_pattern;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (pattern, path) = text.split_once('\n').unwrap_or((&text, "Ann/2024-05 Heroes/Knight (32mm).zip"));
    let _ = path_pattern::compile(pattern);
    let _ = path_pattern::parse_path(pattern, path);
});
