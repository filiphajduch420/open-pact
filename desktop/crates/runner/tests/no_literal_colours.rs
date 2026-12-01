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

/// A colour function that takes a number written in the code: `rgb(0x16202b)`, `rgba(0)`,
/// `hsla(0., 0., 0., 1.)`. A call that takes a token, as `rgb(pal().ink)`, is the way to write one.
/// The text is a whole file, so a call that breaks across lines, as `rgba(\n 0)`, is found too.
fn colour_call_with_literal(text: &str) -> bool {
    colour_call_offset(text).is_some()
}

/// The offset of the first colour call with a number written in the code.
fn colour_call_offset(text: &str) -> Option<usize> {
    ["rgb(", "rgba(", "hsla(", "hsl("].iter().find_map(|call| {
        text.match_indices(call).find_map(|(at, _)| {
            let word_before = text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_');
            let first = text[at + call.len()..].trim_start().chars().next();
            // `hsl(` and `hsla(` take no token: any call to them is a literal colour.
            (!word_before && (call.starts_with("hsl") || first.is_some_and(|c| c.is_ascii_digit())))
                .then_some(at)
        })
    })
}

/// `0xRRGGBB`: a hex literal of six digits, or `0xRRGGBBAA`: eight digits on a line that names a
/// colour. Eight digits alone are as likely an OS error code, such as `0x80070057`.
fn hex_colour_at(text: &str) -> bool {
    let names_colour = ["rgba", "colo", "scrim", "alpha"]
        .iter()
        .any(|word| text.to_ascii_lowercase().contains(word));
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
        if !before_is_word && (digits == 6 || (digits == 8 && names_colour)) {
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
        // Comments go, line by line, with the line breaks kept so a line number still fits.
        let code: String = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(at) = colour_call_offset(&code) {
            let number = code[..at].matches('\n').count();
            found.push(format!(
                "{}:{}: {}",
                path.display(),
                number + 1,
                code.lines().nth(number).unwrap_or("").trim()
            ));
        }
        for (number, line) in code.lines().enumerate() {
            if hex_colour_at(line) {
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
    assert!(hex_colour_at("scrim: 0x16202b48,"));
    assert!(!hex_colour_at(r#"assert!(error.contains("0x80070057"))"#));
    assert!(!hex_colour_at("let big = 0xdeadbeefcafe;"));
    assert!(!hex_colour_at("x0xffffff"));
}

#[test]
fn the_scan_knows_a_colour_call_with_a_number_from_one_with_a_token() {
    assert!(colour_call_with_literal("div().border_color(rgba(0))"));
    assert!(colour_call_with_literal("let c = rgb(0x16202b);"));
    assert!(colour_call_with_literal("hsla(0., 0., 0., 1.)"));
    assert!(!colour_call_with_literal("div().bg(rgb(pal().ink))"));
    assert!(!colour_call_with_literal("Hsla::from(rgba(p.scrim))"));
    assert!(!colour_call_with_literal("fn xrgb(1)"));
    assert!(colour_call_with_literal("let c = rgba(\n    0,\n);"));
    assert!(colour_call_with_literal("let c = rgb(\n\n  0x16202b);"));
    assert!(!colour_call_with_literal("let c = rgb(\n  pal().ink);"));
}
