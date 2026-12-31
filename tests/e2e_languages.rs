//! End-to-end tests: run codopsy analysis on fixture files and verify
//! that the expected lint rules fire for each language.

use std::collections::HashSet;
use std::path::PathBuf;

use codopsy::analyzer::analyze_file;
use codopsy::config::CodopsyConfig;

/// Parse `// expect: rule-a, rule-b` or `# expect: rule-a, rule-b` comments
/// from the first lines of a fixture file.
fn parse_expected_rules(source: &str) -> HashSet<String> {
    let mut rules = HashSet::new();
    for line in source.lines() {
        let trimmed = line.trim();
        // Match both // and # comment styles
        let after = if let Some(rest) = trimmed.strip_prefix("//") {
            rest.trim()
        } else if let Some(rest) = trimmed.strip_prefix("--") {
            rest.trim()
        } else if let Some(rest) = trimmed.strip_prefix('#') {
            rest.trim()
        } else if let Some(rest) = trimmed.strip_prefix(';') {
            rest.trim()
        } else {
            continue;
        };
        if let Some(rest) = after.strip_prefix("expect:") {
            for rule in rest.split(',') {
                let r = rule.trim();
                if !r.is_empty() {
                    rules.insert(r.to_string());
                }
            }
        }
    }
    rules
}

fn fixture_path(name: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    path.to_string_lossy().to_string()
}

/// A copy of the fixture under a scratch `src/`: the fixtures sit in this
/// crate's `tests/`, which codopsy reads as test code, and a fixture stands
/// for ordinary source.
fn as_ordinary_source(filename: &str, path: &str) -> String {
    let scratch = std::env::temp_dir().join(format!("codopsy-e2e-{}", std::process::id())).join("src");
    std::fs::create_dir_all(&scratch).unwrap();
    let copy = scratch.join(filename);
    std::fs::copy(path, &copy).unwrap();
    copy.to_string_lossy().to_string()
}

fn run_fixture(filename: &str) {
    let path = fixture_path(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read fixture {filename}: {e}"));
    let expected = parse_expected_rules(&source);
    assert!(
        !expected.is_empty(),
        "Fixture {filename} has no `expect:` comments"
    );

    let config = CodopsyConfig::default();
    let analysis = analyze_file(&as_ordinary_source(filename, &path), &config);
    let fired: HashSet<String> = analysis.issues.iter().map(|i| i.rule.clone()).collect();

    let mut missing: Vec<&String> = expected.difference(&fired).collect();
    missing.sort();

    assert!(
        missing.is_empty(),
        "Fixture {filename}: expected rules not fired: {:?}\n  fired: {:?}",
        missing,
        fired
    );
}

/// Assert a fixture produces no lint issues at all (threshold rules aside).
fn run_clean_fixture(filename: &str) {
    let path = fixture_path(filename);
    let config = CodopsyConfig::default();
    let analysis = analyze_file(&as_ordinary_source(filename, &path), &config);
    let fired: Vec<&String> = analysis
        .issues
        .iter()
        .filter(|i| !i.rule.starts_with("max-"))
        .map(|i| &i.rule)
        .collect();
    assert!(fired.is_empty(), "Fixture {filename}: unexpected issues {fired:?}");
}

#[test]
fn e2e_javascript() {
    run_fixture("js_violations.js");
}

#[test]
fn e2e_typescript() {
    run_fixture("ts_violations.ts");
}

#[test]
fn e2e_objective_c() {
    run_fixture("objc_violations.m");
}

/// The header is `.h`, so this also covers telling it apart from C, and the
/// Apple macros the grammar cannot read by itself.
#[test]
fn e2e_objective_c_clean() {
    run_clean_fixture("objc_clean.m");
    run_clean_fixture("objc_clean.h");
}

#[test]
fn e2e_wyve() {
    run_fixture("wyve_violations.wyv");
    run_clean_fixture("wyve_clean.wyv");
}

/// A reserved word as a label parses, and is reported the way it is written.
#[test]
fn e2e_reserved_word_as_label() {
    let found = analyze_file(&fixture_path("wyve_clean.wyv"), &CodopsyConfig::default());
    let names: Vec<_> = found.complexity.functions.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"+[Search sum:struct:]"), "{names:?}");
}

/// `languages` in the config outranks detection by content.
#[test]
fn e2e_language_override() {
    let path = fixture_path("objc_clean.h");
    let mut config = CodopsyConfig::default();
    config.set_language("h", "c");
    let fired = analyze_file(&path, &config).issues;
    assert!(fired.iter().any(|i| i.rule == "syntax-error"), "{fired:?}");
}

#[test]
fn e2e_rust() {
    run_fixture("rust_violations.rs");
}

#[test]
fn e2e_go() {
    run_fixture("go_violations.go");
}

/// Go 1.27 generic methods must actually parse — not fall through as an
/// unanalyzed error region. Guards the tree-sitter-go fork that adds
/// `type_parameters` to `method_declaration`; if the grammar reverts, the
/// method body becomes unreadable and this fails.
#[test]
fn e2e_go_generic_method_parses() {
    let path = fixture_path("go_generic_method.go");
    let analysis = analyze_file(&path, &CodopsyConfig::default());

    assert!(
        !analysis.unanalyzed,
        "generic method fixture came back unanalyzed — grammar cannot read Go 1.27 methods"
    );
    assert!(
        !analysis
            .issues
            .iter()
            .any(|i| i.rule == "syntax-error" || i.rule == "parse-error"),
        "generic method fixture produced parse errors: {:?}",
        analysis.issues
    );
    // The method body was read: its function shows up in complexity analysis.
    assert!(
        analysis
            .complexity
            .functions
            .iter()
            .any(|f| f.name.contains("Map")),
        "expected the `Map` method to be recognized, got {:?}",
        analysis
            .complexity
            .functions
            .iter()
            .map(|f| &f.name)
            .collect::<Vec<_>>()
    );
}

/// Current Almide must parse: `T?`, module-qualified types, `-> T!`, fan
/// blocks, escaped quotes in strings. Before tree-sitter-almide v0.3.0 each
/// was an error region and almai, comide and golemide files dropped out of
/// the score as `unanalyzed`.
#[test]
fn e2e_almide_current_syntax_parses() {
    let path = fixture_path("almide_current.almd");
    let analysis = analyze_file(&path, &CodopsyConfig::default());

    assert!(
        !analysis.unanalyzed,
        "Almide fixture came back unanalyzed — the grammar cannot read current Almide"
    );
    assert!(
        !analysis
            .issues
            .iter()
            .any(|i| i.rule == "syntax-error" || i.rule == "parse-error"),
        "Almide fixture produced parse errors: {:?}",
        analysis.issues
    );
    let names: Vec<&String> = analysis.complexity.functions.iter().map(|f| &f.name).collect();
    for expected in ["first_long", "finish_of", "stopped", "load", "clamp", "both"] {
        assert!(
            names.iter().any(|n| n.contains(expected)),
            "expected `{expected}` among the functions, got {names:?}"
        );
    }
}

#[test]
fn e2e_python() {
    run_fixture("python_violations.py");
}

#[test]
fn e2e_java() {
    run_fixture("java_violations.java");
}

#[test]
fn e2e_c() {
    run_fixture("c_violations.c");
}

#[test]
fn e2e_elixir() {
    run_fixture("elixir_violations.ex");
}

#[test]
fn e2e_clojure() {
    run_fixture("clojure_violations.clj");
}

#[test]
fn e2e_gleam() {
    run_fixture("gleam_violations.gleam");
}

#[test]
fn e2e_lean() {
    run_fixture("lean_violations.lean");
}

/// A Lean file the grammar reads end to end must not be reported as unparsed —
/// otherwise `syntax-error` would be noise on every Lean project.
/// 型の位置でしか使われない import を、未使用と誤って報告しないこと。
///
/// TypeScript の型注釈に出てくる名前は `type_identifier` という別の種類に
/// なる。`identifier` だけを見ていたため、`import type { Foo }` も
/// `import { Foo }` を型として使う場合も、すべて未使用と報告されていた。
#[test]
fn e2e_typescript_type_only_imports_are_used() {
    run_clean_fixture("ts_clean.ts");
}

#[test]
fn e2e_lean_clean_file_parses() {
    run_clean_fixture("lean_clean.lean");
}

/// Verify that a clean file produces no issues (except threshold rules).
#[test]
fn e2e_clean_file_no_violations() {
    let source = "function add(a, b) { return a + b; }\n";
    let tmp = std::env::temp_dir().join("codopsy_e2e_clean.js");
    std::fs::write(&tmp, source).expect("write temp fixture");

    let config = CodopsyConfig::default();
    let analysis = analyze_file(&tmp.to_string_lossy(), &config);

    let lint_issues: Vec<_> = analysis
        .issues
        .iter()
        .filter(|i| !i.rule.starts_with("max-"))
        .collect();
    assert!(
        lint_issues.is_empty(),
        "Clean file should have no lint issues, got: {:?}",
        lint_issues.iter().map(|i| &i.rule).collect::<Vec<_>>()
    );

    let _ = std::fs::remove_file(&tmp);
}
