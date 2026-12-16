//! What the boundary check counts in one file, kind by kind, and what it leaves alone.

use super::{is_core, Alt, Patterns, ERROR_HELPER};

const APP: (&str, &str) = ("src/application/services/x_service.rs", "src/application");
const PRES: (&str, &str) = ("src/presentation/http/x_handler.rs", "src/presentation");
const INFRA: (&str, &str) = (
    "src/infrastructure/persistence/x_repository.rs",
    "src/infrastructure",
);
const DOMAIN: (&str, &str) = ("src/domain/services/x.rs", "src/domain");
const BOOT: (&str, &str) = ("src/bootstrap/startup.rs", "src/bootstrap");

fn patterns() -> Patterns {
    Patterns::new().expect("patterns compile")
}

fn kinds(at: (&str, &str), src: &str) -> Vec<&'static str> {
    patterns()
        .file_hits(at.0, at.1, src)
        .0
        .into_iter()
        .map(|(_, k, _)| k)
        .collect()
}

const NONE: [&str; 0] = [];

#[test]
fn anyhow_counts_in_application_code_only_and_not_in_prose() {
    assert_eq!(
        kinds(APP, "pub fn f() -> anyhow::Result<()> { Ok(()) }\n"),
        ["anyhow"]
    );
    assert_eq!(
        kinds(APP, "use anyhow;\nfn f() { let _ = anyhow!(\"x\"); }\n"),
        ["anyhow", "anyhow"]
    );
    assert_eq!(
        kinds(APP, "// anyhow::Result is not used here\nfn f() {}\n"),
        NONE
    );
    assert_eq!(kinds(APP, "fn f() -> &str { \"anyhow::Error\" }\n"), NONE);
    assert_eq!(
        kinds(PRES, "fn f() -> anyhow::Result<()> { Ok(()) }\n"),
        NONE
    );
    assert!(!is_core("src/application", "anyhow"));
    assert!(is_core("src/domain", "anyhow"));
    assert!(is_core("src/application", "clock"));
}

#[test]
fn a_crate_path_after_a_word_or_colon_is_not_the_crate() {
    assert_eq!(
        kinds(
            DOMAIN,
            "use sqlx::PgPool;\nfn f() { ::sqlx::query(\"\"); }\n"
        ),
        ["sqlx", "sqlx"]
    );
    assert_eq!(
        kinds(DOMAIN, "fn f() { my_sqlx::x(); a::sqlx::y(); }\n"),
        NONE
    );
    assert_eq!(
        kinds(DOMAIN, "extern crate reqwest;\nuse axum;\n"),
        ["axum", "reqwest"]
    );
}

#[test]
fn presentation_building_adapters_counts() {
    let src = "use crate::infrastructure::persistence::OrderRepositoryImpl;\n\
               fn h(pool: PgPool) { let r = OrderRepositoryImpl::new(pool.clone()); }\n";
    assert_eq!(kinds(PRES, src), ["infrastructure", "repository_new"]);
    assert_eq!(
        kinds(
            PRES,
            "fn h(s: Arc<OrderService>) { let x = OrderService::new(a); }\n"
        ),
        NONE
    );
    assert_eq!(
        kinds(
            PRES,
            "// built by crate::infrastructure in bootstrap\nfn h() {}\n"
        ),
        NONE
    );
    assert_eq!(
        kinds(BOOT, "fn w() { let r = OrderRepositoryImpl::new(pool); }\n"),
        NONE
    );
}

#[test]
fn a_hand_built_error_body_counts_outside_the_shared_helper() {
    assert_eq!(
        kinds(
            PRES,
            "fn f() -> Value { json!({ \"error\": { \"code\": \"x\" } }) }\n"
        ),
        ["error_json"]
    );
    assert_eq!(
        kinds(
            PRES,
            "fn error_response(e: PromoError) -> Response { todo() }\n"
        ),
        ["error_fn"]
    );
    assert_eq!(
        kinds(
            PRES,
            "const B: &str = r#\"{\"error\": {\"code\": \"x\"}}\"#;\n"
        ),
        ["error_json"]
    );
    let shared =
        "pub fn error_response() -> Response { Json(json!({ \"error\": { \"code\": c } })) }\n";
    assert_eq!(kinds((ERROR_HELPER, "src/shared"), shared), NONE);
    assert_eq!(
        kinds(
            PRES,
            "//! answers json!({\"error\": ...}) through the helper\nfn f() {}\n"
        ),
        NONE
    );
    assert_eq!(
        kinds(PRES, "fn f() { json!({ \"status\": \"error\" }); }\n"),
        NONE
    );
}

#[test]
fn environment_reads_count_outside_the_edge() {
    assert_eq!(
        kinds(APP, "fn f() { let k = std::env::var(\"KEY\"); }\n"),
        ["std_env", "env_read"]
    );
    assert_eq!(
        kinds(PRES, "fn f() { let k = env::var_os(\"KEY\"); }\n"),
        ["env_read"]
    );
    assert_eq!(
        kinds(APP, "fn f() { let c = JwtConfig::from_env(); }\n"),
        ["env_read"]
    );
    assert_eq!(
        kinds(INFRA, "fn f() { dotenvy::dotenv().ok(); }\n"),
        ["env_read"]
    );
    let read = "fn f() { let k = std::env::var(\"KEY\"); }\n";
    assert_eq!(kinds(BOOT, read), NONE);
    assert_eq!(
        kinds(("src/configuration/mod.rs", "src/configuration"), read),
        NONE
    );
    assert_eq!(kinds(("src/main.rs", "src"), read), NONE);
    assert_eq!(
        kinds(INFRA, "pub fn from_env() -> Self { Self {} }\n"),
        NONE
    );
}

#[test]
fn a_read_that_falls_back_to_a_default_counts_everywhere_unless_it_panics() {
    let src = "fn f() { let e = std::env::var(\"APP_ENV\").unwrap_or_else(|_| \"dev\".into()); }\n";
    assert_eq!(kinds(BOOT, src), ["env_default"]);
    let multi = "fn f() {\n    let p: u16 = std::env::var(\"PORT\")\n        .ok()\n        .and_then(|v| v.parse().ok())\n        .unwrap_or(9000);\n}\n";
    assert_eq!(kinds(BOOT, multi), ["env_default"]);
    assert_eq!(
        kinds(
            BOOT,
            "fn f() -> R { let e = std::env::var(\"APP_ENV\")?; Ok(()) }\n"
        ),
        NONE
    );
    let panics = "fn f() { std::env::var(\"K\").unwrap_or_else(|_| panic!(\"K must be set\")); }\n";
    assert_eq!(kinds(BOOT, panics), NONE);
    assert_eq!(
        kinds(
            BOOT,
            "fn f() { let k = std::env::var(\"K\"); let n = m.unwrap_or(1); }\n"
        ),
        NONE
    );
}

#[test]
fn a_dropped_failure_counts_unless_a_reason_is_stated_close_by() {
    assert_eq!(
        kinds(
            APP,
            "async fn f() { let m = repo.find(id).await.ok().flatten(); }\n"
        ),
        ["swallowed"]
    );
    assert_eq!(
        kinds(
            DOMAIN,
            "fn f(s: &str) -> Option<u32> { let n = s.parse().ok()?; Some(n) }\n"
        ),
        ["swallowed"]
    );
    assert_eq!(
        kinds(
            APP,
            "async fn f() -> Option<()> { repo.find(id).await.ok()?; None }\n"
        ),
        ["swallowed"]
    );
    assert_eq!(
        kinds(
            APP,
            "async fn f() -> R { let m = repo.find(id).await?; Ok(m) }\n"
        ),
        NONE
    );
    let above = "async fn f() {\n    // failure-ignored: a missing preference falls back to the store default\n    let m = repo.find(id).await.ok();\n}\n";
    assert_eq!(kinds(APP, above), NONE);
    assert_eq!(patterns().file_hits(APP.0, APP.1, above).1, 1);
    let stmt = "async fn f() {\n    // failure-ignored: the cache is a hint, the source of truth is the db\n    let m = repo\n        .find(id)\n        .await\n        .ok();\n}\n";
    assert_eq!(kinds(APP, stmt), NONE);
    let short =
        "async fn f() {\n    // failure-ignored: fine\n    let m = repo.find(id).await.ok();\n}\n";
    assert_eq!(kinds(APP, short), ["swallowed"]);
    let far = "async fn f() {\n    // failure-ignored: a missing preference falls back to the default\n    let a = 1;\n    let m = repo.find(id).await.ok();\n}\n";
    assert_eq!(kinds(APP, far), ["swallowed"]);
}

#[test]
fn a_file_over_500_lines_counts_by_its_length() {
    let hits = patterns()
        .file_hits(INFRA.0, INFRA.1, &"fn f() {}\n".repeat(501))
        .0;
    assert_eq!(hits, [(INFRA.0.to_string(), "lines", 501)]);
    assert_eq!(kinds(INFRA, &"fn f() {}\n".repeat(500)), NONE);
    assert_eq!(
        kinds(("tests/big_db.rs", "tests"), &"x\n".repeat(900)),
        NONE
    );
    assert_eq!(
        patterns()
            .file_hits("build.rs", "build.rs", &"x\n".repeat(600))
            .0
            .len(),
        1
    );
}

#[test]
fn an_alternation_takes_the_leftmost_match_and_the_first_branch_on_a_tie() {
    fn never(_: &str) -> bool {
        false
    }
    let alt = Alt::new(vec![(r"ab", never), (r"a", never), (r"b", never)]).expect("alt");
    assert_eq!(alt.find_all("ab b a"), [(0, 2), (3, 4), (5, 6)]);
}
