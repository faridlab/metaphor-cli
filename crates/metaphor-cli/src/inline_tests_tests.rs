//! Which modules count as inline test modules, and which look-alikes do not.

use super::{blank_literals, cfg_needs_test, inline_test_modules};

const INLINE: &str = "pub fn f() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n";
const SIBLING: &str = "pub fn f() {}\n\n#[cfg(test)]\n#[path = \"x_tests.rs\"]\nmod tests;\n";

fn lines(text: &str) -> Vec<usize> {
    inline_test_modules(text)
        .into_iter()
        .map(|(l, _)| l)
        .collect()
}

#[test]
fn an_inline_test_module_is_found_on_its_line() {
    assert_eq!(inline_test_modules(INLINE), [(4, "tests".to_string())]);
}

#[test]
fn other_cfg_forms_and_module_names_count_too() {
    for text in [
        "#[cfg(test)]\npub mod checks {\n}\n",
        "#[cfg(test)]\n#[allow(dead_code)]\nmod helpers {\n}\n",
        "#[cfg(test)]\npub(crate) mod helpers {\n}\n",
        "  #[ cfg ( test ) ]\n  mod indented {\n}\n",
    ] {
        assert_eq!(lines(text).len(), 1, "{text}");
    }
}

#[test]
fn a_test_cfg_nested_in_all_or_any_counts() {
    for cfg in [
        "all(test, feature = \"x\")",
        "all(feature = \"x\", test)",
        "any(test, feature = \"x\")",
        "all(unix, any(test, feature = \"x\"))",
        "all(test)",
        "all(\n    test,\n    unix\n)",
    ] {
        let text = format!("#[cfg({cfg})]\nmod checks {{\n}}\n");
        assert_eq!(lines(&text).len(), 1, "{text}");
    }
}

#[test]
fn a_module_kept_out_of_tests_does_not_count() {
    for cfg in [
        "not(test)",
        "all(not(test), feature = \"x\")",
        "all(unix, not(any(test, feature = \"x\")))",
        "feature = \"test\"",
        "testing",
        "all(tests_off)",
    ] {
        let text = format!("#[cfg({cfg})]\nmod extra {{\n}}\n");
        assert_eq!(lines(&text), Vec::<usize>::new(), "{text}");
    }
}

#[test]
fn the_sibling_declaration_and_look_alikes_pass() {
    for text in [
        SIBLING,
        "mod plain { pub fn f() {} }\n",
        "// #[cfg(test)]\n// mod tests {\n",
        "const S: &str = \"#[cfg(test)] mod tests {\";\n",
        "const R: &str = r#\"#[cfg(test)]\nmod tests {\"#;\n",
        "/* #[cfg(test)] /* nested */\nmod tests { */\n",
        "#[cfg(feature = \"x\")]\nmod extra {\n}\n",
    ] {
        assert_eq!(lines(text), Vec::<usize>::new(), "{text}");
    }
}

#[test]
fn literals_are_blanked_and_lines_kept() {
    let text = "let c = '\"'; let s = \"a\\\"b\"; // x\nlet l: &'a str = b\"y\";\n";
    let blanked: String = blank_literals(text).into_iter().collect();
    assert_eq!(blanked.len(), text.len());
    assert_eq!(blanked.matches('\n').count(), 2);
    assert!(!blanked.contains('"'));
    assert!(blanked.contains("&'a str"));
}

#[test]
fn cfg_reading() {
    assert!(cfg_needs_test("#[cfg(test)]"));
    assert!(cfg_needs_test("#[cfg(all(unix, test))]"));
    assert!(!cfg_needs_test("#[cfg(not(test))]"));
    assert!(!cfg_needs_test("#[allow(test)]"));
    assert!(!cfg_needs_test("#[cfg(tests)]"));
}
