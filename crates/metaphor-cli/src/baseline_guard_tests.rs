//! The trailer log reading and the header kept on a rewrite.

use super::{parse_trailers, rewritten};

#[test]
fn trailers_are_read_per_commit_with_their_reasons() {
    let log = "abc1234\x1fdeny.toml: the reason  spans\n  lines\x1escripts/x.baseline:short\x1d\n\
               def5678\x1f\x1d\n";
    assert_eq!(
        parse_trailers(log),
        [
            (
                "abc1234".to_string(),
                "deny.toml".to_string(),
                "the reason spans lines".to_string()
            ),
            (
                "abc1234".to_string(),
                "scripts/x.baseline".to_string(),
                "short".to_string()
            ),
        ]
    );
}

#[test]
fn a_rewrite_keeps_the_current_header_and_drops_the_candidates() {
    let current = "# mine\n# two\ncodes: []\n";
    let candidate = "# generated\ncodes:\n  - a\n";
    assert_eq!(
        rewritten(Some(current), candidate),
        "# mine\n# two\ncodes:\n  - a\n"
    );
    assert_eq!(rewritten(None, candidate), candidate);
}
