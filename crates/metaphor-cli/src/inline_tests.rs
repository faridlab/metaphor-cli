//! The inline-test check: a hand-written Rust file may not hold an inline test module.
//!
//! Unit tests live in a sibling file, declared from the source file as
//!
//! ```text
//! #[cfg(test)]
//! #[path = "<stem>_tests.rs"]
//! mod tests;
//! ```
//!
//! so the source file stays short while the tests keep the same private access. The check rejects
//! `#[cfg(test)] mod <name> { .. }`, also behind a nested cfg such as `all(test, ..)` or
//! `any(test, ..)`; a module under `not(test)` is no test module. Comments, strings and char
//! literals are blanked first, so text that only looks like a test module does not count.

use fancy_regex::Regex;
use std::sync::LazyLock;

static INLINE_MOD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t]*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{").ok()
});

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn starts_with(src: &[char], at: usize, text: &str) -> bool {
    text.chars()
        .enumerate()
        .all(|(k, want)| src.get(at + k) == Some(&want))
}

/// A string literal starting at `at`: the end of its opening (after the quote) and, for a raw
/// string, its hashes.
fn string_open(src: &[char], at: usize) -> Option<(usize, Option<usize>)> {
    let prefixed = matches!(src.get(at), Some('b' | 'c'));
    let starts: &[usize] = if prefixed { &[at + 1, at] } else { &[at] };
    // A raw string first (`r#"`), as the alternation tries it, then a plain one.
    for &start in starts {
        if src.get(start) == Some(&'r') {
            let mut i = start + 1;
            while src.get(i) == Some(&'#') {
                i += 1;
            }
            if src.get(i) == Some(&'"') {
                return Some((i + 1, Some(i - start - 1)));
            }
        }
    }
    for &start in starts {
        if src.get(start) == Some(&'"') {
            return Some((start + 1, None));
        }
    }
    None
}

/// A char literal starting at `at` (`'x'`, `'\n'`, `'\u{..}'`, `b'x'`): its end.
fn char_literal(src: &[char], at: usize) -> Option<usize> {
    let quote = if src.get(at) == Some(&'b') && src.get(at + 1) == Some(&'\'') {
        at + 1
    } else if src.get(at) == Some(&'\'') {
        at
    } else {
        return None;
    };
    let body = quote + 1;
    let closed = |end: usize| (src.get(end) == Some(&'\'')).then_some(end + 1);
    match src.get(body) {
        Some('\\') => {
            let esc = body + 1;
            if src.get(esc) == Some(&'u') && src.get(esc + 1) == Some(&'{') {
                let mut i = esc + 2;
                while src
                    .get(i)
                    .is_some_and(|c| c.is_ascii_hexdigit() || *c == '_')
                {
                    i += 1;
                }
                if src.get(i) == Some(&'}') {
                    if let Some(end) = closed(i + 1) {
                        return Some(end);
                    }
                }
            }
            if src.get(esc) == Some(&'x')
                && src.get(esc + 1).is_some_and(char::is_ascii_hexdigit)
                && src.get(esc + 2).is_some_and(char::is_ascii_hexdigit)
            {
                if let Some(end) = closed(esc + 3) {
                    return Some(end);
                }
            }
            match src.get(esc) {
                Some('\n') | None => None,
                Some(_) => closed(esc + 1),
            }
        }
        Some('\'' | '\n') | None => None,
        Some(_) => closed(body + 1),
    }
}

/// The text with every comment, string and char literal replaced by spaces (newlines kept).
#[must_use]
pub fn blank_literals(text: &str) -> Vec<char> {
    blank(text, false)
}

/// The text with every comment replaced by spaces, strings and char literals kept (newlines kept).
#[must_use]
pub fn blank_comments(text: &str) -> Vec<char> {
    blank(text, true)
}

fn blank(text: &str, keep_strings: bool) -> Vec<char> {
    let src: Vec<char> = text.chars().collect();
    let n = src.len();
    let mut out = src.clone();
    let mut blank_range = |from: usize, to: usize| {
        for c in out.iter_mut().take(to.min(n)).skip(from) {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };
    let mut i = 0;
    while i < n {
        let after_ident = i > 0 && is_ident(src[i - 1]);
        if starts_with(&src, i, "//") {
            let end = (i..n).find(|&j| src[j] == '\n').unwrap_or(n);
            blank_range(i, end);
            i = end;
        } else if starts_with(&src, i, "/*") {
            let (mut depth, mut j) = (1, i + 2);
            while j < n && depth > 0 {
                if starts_with(&src, j, "/*") {
                    depth += 1;
                    j += 2;
                } else if starts_with(&src, j, "*/") {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            blank_range(i, j);
            i = j;
        } else if let Some((open, hashes)) = string_open(&src, i).filter(|_| !after_ident) {
            let end = if let Some(hashes) = hashes {
                let closing: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                (open..n)
                    .find(|&j| starts_with(&src, j, &closing))
                    .map_or(n, |j| j + 1 + hashes)
            } else {
                let mut end = open;
                while end < n && src[end] != '"' {
                    end += if src[end] == '\\' { 2 } else { 1 };
                }
                end + 1
            };
            if !keep_strings {
                blank_range(i, end);
            }
            i = end;
        } else if let Some(end) = char_literal(&src, i).filter(|_| !after_ident) {
            if !keep_strings {
                blank_range(i, end);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn word_at(text: &[char], at: usize, word: &str) -> bool {
    let len = word.chars().count();
    starts_with(text, at, word)
        && (at == 0 || !is_word(text[at - 1]))
        && text.get(at + len).is_none_or(|c| !is_word(*c))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether an attribute is a `#[cfg(..)]` naming `test` at any depth, outside every `not(..)`.
#[must_use]
pub fn cfg_needs_test(attr: &str) -> bool {
    let a: Vec<char> = attr.chars().collect();
    let n = a.len();
    let skip_space = |mut i: usize| {
        while i < n && a[i].is_whitespace() {
            i += 1;
        }
        i
    };
    // `#\s*\[\s*cfg\s*\(`
    if a.first() != Some(&'#') {
        return false;
    }
    let mut i = skip_space(1);
    if a.get(i) != Some(&'[') {
        return false;
    }
    i = skip_space(i + 1);
    if !starts_with(&a, i, "cfg") {
        return false;
    }
    i = skip_space(i + 3);
    if a.get(i) != Some(&'(') {
        return false;
    }
    i += 1;
    let mut kept: Vec<char> = Vec::new();
    let mut depth = 0_i32;
    while i < n {
        // `\bnot\s*\(`: the word may run on (`nothing(`) as the pattern allows, but not start mid-word.
        if starts_with(&a, i, "not") && (i == 0 || !is_word(a[i - 1])) {
            let open = skip_space(i + 3);
            if a.get(open) == Some(&'(') {
                // Skip the whole balanced `not( .. )`.
                let (mut level, mut j) = (1, open + 1);
                while j < n && level > 0 {
                    match a[j] {
                        '(' => level += 1,
                        ')' => level -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                kept.push(' ');
                i = j;
                continue;
            }
        }
        let c = a[i];
        if c == ')' && depth == 0 {
            break;
        }
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        kept.push(c);
        i += 1;
    }
    (0..kept.len()).any(|at| word_at(&kept, at, "test"))
}

/// The `#[..]` attributes directly above `pos`, nearest first.
#[must_use]
pub fn attributes_above(text: &[char], pos: usize) -> Vec<String> {
    let mut attrs = Vec::new();
    let mut pos = pos;
    loop {
        let Some(k) = (0..pos).rev().find(|&k| !text[k].is_whitespace()) else {
            return attrs;
        };
        if text[k] != ']' {
            return attrs;
        }
        let mut depth = 0_i32;
        let mut s = k;
        let mut found = false;
        loop {
            match text[s] {
                ']' => depth += 1,
                '[' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                found = true;
                break;
            }
            if s == 0 {
                break;
            }
            s -= 1;
        }
        if !found || s == 0 {
            return attrs;
        }
        let mut h = s - 1;
        while matches!(text[h], ' ' | '\t' | '!') {
            if h == 0 {
                return attrs;
            }
            h -= 1;
        }
        if text[h] != '#' {
            return attrs;
        }
        attrs.push(text[h..=k].iter().collect());
        pos = h;
    }
}

/// Each inline test module of a file: its line and module name.
#[must_use]
pub fn inline_test_modules(source: &str) -> Vec<(usize, String)> {
    let blanked = blank_literals(source);
    let text: String = blanked.iter().collect();
    let Some(re) = INLINE_MOD.as_ref() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for caps in re.captures_iter(&text).filter_map(Result::ok) {
        let Some(whole) = caps.get(0) else { continue };
        let lead = whole.as_str().len() - whole.as_str().trim_start().len();
        let start = text[..whole.start() + lead].chars().count();
        if attributes_above(&blanked, start)
            .iter()
            .any(|a| cfg_needs_test(a))
        {
            let line = text[..whole.start()].matches('\n').count() + 1;
            let name = caps.get(1).map_or("", |m| m.as_str()).to_string();
            found.push((line, name));
        }
    }
    found
}

#[cfg(test)]
#[path = "inline_tests_tests.rs"]
mod tests;
