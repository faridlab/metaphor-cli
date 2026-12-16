//! How each ratchet format is read, and what counts as a rise.

use super::{measure, py_repr, rises, Format, Measure, Measures};

fn read(format: Format, text: &str) -> Measures {
    measure(format, text).expect("readable")
}

fn rise(format: Format, head: &str, main: &str) -> Vec<String> {
    rises("f", format, &read(format, head), &read(format, main), None)
}

#[test]
fn rows_count_per_row_and_skip_the_sums_and_options() {
    let text =
        "# c\noptions=per-folder\nfmt_files=3\nclippy_errors=2\nsrc/domain\tunwrap_used\t1\n";
    let m = read(Format::Rows, text);
    assert_eq!(m.get("total clippy_errors"), Some(&Measure::Count(2)));
    assert_eq!(m.get("src/domain unwrap_used"), Some(&Measure::Count(1)));
    assert_eq!(m.len(), 2);
}

#[test]
fn an_unreadable_row_or_total_is_named_as_written() {
    assert_eq!(
        measure(Format::Rows, "a\tb\n"),
        Err("unreadable row 'a\\tb'".to_string())
    );
    assert_eq!(
        measure(Format::Rows, "x=y\n"),
        Err("unreadable total 'x=y'".to_string())
    );
    assert_eq!(py_repr("it's"), "\"it's\"");
}

#[test]
fn a_higher_or_new_row_rises_and_a_lower_one_does_not() {
    assert_eq!(
        rise(Format::Rows, "a\tb\t2\n", "a\tb\t1\n"),
        ["f a b: 2 (origin/main 1)"]
    );
    assert_eq!(
        rise(Format::Rows, "c\td\t1\n", ""),
        ["f c d: 1 (origin/main 0)"]
    );
    assert_eq!(rise(Format::Rows, "", "a\tb\t1\n"), Vec::<String>::new());
}

#[test]
fn a_count_main_lowered_after_the_fork_is_not_blamed() {
    let head = read(Format::Rows, "a\tb\t2\n");
    let main = read(Format::Rows, "a\tb\t1\n");
    let fork = read(Format::Rows, "a\tb\t2\n");
    assert_eq!(
        rises("f", Format::Rows, &head, &main, Some(&fork)),
        Vec::<String>::new()
    );
}

#[test]
fn lists_read_counts_lists_and_entries() {
    let text = "# head\nwarnings: 3 # note\nbypassable: []\ncodes:\n  - a\n  - 'b'\nother: text\n";
    let m = read(Format::Lists, text);
    assert_eq!(m.get("warnings"), Some(&Measure::Count(3)));
    assert_eq!(
        m.get("bypassable"),
        Some(&Measure::Set(std::collections::BTreeSet::new()))
    );
    let Some(Measure::Set(codes)) = m.get("codes") else {
        panic!("codes")
    };
    assert_eq!(
        codes.iter().map(String::as_str).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(!m.contains_key("other"));
}

#[test]
fn a_new_entry_rises_and_names_at_most_eight() {
    let head = format!(
        "codes:\n{}",
        (0..10)
            .map(|i| format!("  - c{i}\n"))
            .collect::<Vec<_>>()
            .concat()
    );
    let found = rise(Format::Lists, &head, "codes:\n  - c0\n");
    assert_eq!(
        found,
        ["f codes: 10 entries (origin/main 1), new: c1, c2, c3, c4, c5, c6, c7, c8 ..."]
    );
}

#[test]
fn deny_exceptions_and_looser_levels_rise() {
    let main = "[advisories]\nignore = []\n";
    assert_eq!(
        rise(
            Format::Deny,
            "[advisories]\nignore = [{ id = \"RUSTSEC-1\" }]\n",
            main
        ),
        ["f advisories.ignore: 1 entries (origin/main 0), new: RUSTSEC-1"]
    );
    assert_eq!(
        rise(
            Format::Deny,
            "[bans]\nmultiple-versions = \"allow\"\n",
            "[bans]\nmultiple-versions = \"deny\"\n"
        ),
        ["f bans.multiple-versions: allow (origin/main deny), a looser setting"]
    );
    assert_eq!(
        rise(Format::Deny, "[licenses]\nconfidence-threshold = 0.5\n", ""),
        ["f licenses.confidence-threshold: 0.5 (origin/main 0.8), a looser setting"]
    );
    assert_eq!(
        rise(
            Format::Deny,
            "[licenses]\nexceptions = [{ crate = \"x\", allow = [\"GPL\"] }]\n",
            ""
        ),
        ["f licenses.exceptions: 1 entries (origin/main 0), new: x: GPL"]
    );
}

#[test]
fn a_lint_made_looser_or_a_deny_removed_rises() {
    let main = "[lints.clippy]\nunwrap_used = \"deny\"\n";
    assert_eq!(
        rise(
            Format::CargoLints,
            "[lints.clippy]\nunwrap_used = \"warn\"\n",
            main
        ),
        ["f [lints.clippy] unwrap_used: warn (origin/main deny), a looser setting"]
    );
    assert_eq!(
        rise(Format::CargoLints, "[package]\nname = \"x\"\n", main),
        ["f [lints.clippy] unwrap_used: unset (origin/main deny), a looser setting"]
    );
    let allow = "[lints.rust]\nx = { level = \"allow\", priority = 1 }\n";
    assert_eq!(rise(Format::CargoLints, "", allow), Vec::<String>::new());
    assert_eq!(
        rise(Format::CargoLints, "[lints]\nworkspace = true\n", ""),
        Vec::<String>::new()
    );
}

#[test]
fn broken_toml_is_an_error() {
    assert!(measure(Format::Deny, "[advisories\n").is_err());
    assert!(measure(Format::CargoLints, "[lints.clippy]\nx = 3\n").is_err());
}
