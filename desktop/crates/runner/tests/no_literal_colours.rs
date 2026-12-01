//! Every colour of the desktop apps lives in `runner/src/theme.rs`. A colour written anywhere else
//! stays the same in the dark theme, so it would be unreadable there.

use std::path::{Path, PathBuf};

fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// `0xRRGGBB`: a hex literal of six digits. `rgba(0x` covers the colours with an alpha byte.
fn hex_colour_at(text: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find("0x") {
        let digits = rest[at + 2..]
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .count();
        let before_is_word = rest[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if !before_is_word && digits == 6 {
            return true;
        }
        rest = &rest[at + 2..];
    }
    false
}

#[test]
fn no_colour_is_written_outside_the_theme_module() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for member in ["admin", "client", "runner"] {
        rust_files(&crates.join(member).join("src"), &mut files);
    }
    assert!(files.len() > 10, "the sources were not found");
    let mut found = Vec::new();
    for path in files {
        if path.ends_with("runner/src/theme.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if code.contains("rgb(0x")
                || code.contains("rgba(0x")
                || code.contains("hsla(")
                || code.contains("hsl(")
                || hex_colour_at(code)
            {
                found.push(format!(
                    "{}:{}: {}",
                    path.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        found.is_empty(),
        "colours outside theme.rs:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_scan_knows_a_colour_from_other_hex_numbers() {
    assert!(hex_colour_at("rgb(0xffffff)"));
    assert!(hex_colour_at("let a = 0x16202b;"));
    assert!(!hex_colour_at("let code = 0x0800_0000;"));
    assert!(!hex_colour_at("let flags = 0x0;"));
    assert!(!hex_colour_at("let big = 0xdeadbeefcafe;"));
    assert!(!hex_colour_at("x0xffffff"));
}
