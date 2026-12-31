use tree_sitter::{Node, Parser, Tree};

use super::decl::{is_objc_method, objc_method_name};
pub use super::language::{SourceLanguage, get_language};
use super::objc_macros::blank_macros;
use super::objc_names::rename_reserved;

pub fn parse_source(source: &str, language: SourceLanguage) -> Option<Tree> {
    let mut parser = Parser::new();
    let ts_lang = language.tree_sitter_language();
    if parser.set_language(&ts_lang).is_err() {
        eprintln!("Failed to set language for {:?}", language);
        return None;
    }
    if language.is_objc_family() {
        let mut readable = blank_macros(source, language);
        rename_reserved(&mut readable);
        return parser.parse(readable, None);
    }
    parser.parse(source.as_bytes(), None)
}

/// Check if a node kind is a function-like construct.
fn is_function_kind(kind: &str) -> bool {
    matches!(
        kind,
        // JS/TS (also shared by Go, PHP, Scala, Haskell)
        "function_declaration"
            | "function"
            | "function_expression"
            | "arrow_function"
            | "method_definition"
            | "generator_function_declaration"
            | "generator_function"
            // Rust
            | "function_item"
            | "closure_expression"
            // Go
            | "method_declaration"
            | "func_literal"
            // Python / C / C++ / PHP / Scala
            | "function_definition"
            // Java / C#
            | "constructor_declaration"
            | "lambda_expression"
            // Objective-C
            | "block_literal"
            // Ruby
            | "method"
            | "singleton_method"
            | "lambda"
            // PHP
            | "anonymous_function_creation_expression"
            // OCaml
            | "let_binding"
            | "value_definition"
            // Almide
            | "test_declaration"
            // Erlang
            | "fun_expr"
            // Gleam: uses "function" which is already listed above
            // Lean 4 (`instance` is handled separately — see `is_lean_instance`,
            // tree-sitter-haskell uses the same node kind for something else)
            | "def"
            | "theorem"
            | "abbrev"
            | "example"
            | "where_aux_def"
    )
}

/// Check if a node is a function definition.
/// Skips redundant nested function nodes (e.g. JS `function` inside `function_declaration`,
/// Lua `function` inside `function_declaration`) to avoid double-counting.
pub fn is_function_node(node: &Node) -> bool {
    let kind = node.kind();
    // Several grammars name a keyword token exactly like the declaration node it
    // introduces (`function` in JS, `def`/`theorem` in Lean). Only the named node
    // is a declaration; the token is not.
    if !node.is_named() || !is_function_kind(kind) {
        return false;
    }
    // An Objective-C `method_declaration` is a prototype in an `@interface` or
    // `@protocol`; the body is in a `method_definition`.
    if kind == "method_declaration" && is_objc_method(node) {
        return false;
    }
    // `function` / `generator_function` nodes that are the direct body of a
    // `function_declaration` / `generator_function_declaration` are redundant.
    if matches!(kind, "function" | "generator_function") {
        if let Some(parent) = node.parent() {
            if is_function_kind(parent.kind()) {
                return false;
            }
        }
    }
    true
}

/// Get a human-readable function name from a function node.
pub fn get_function_name<'a>(node: &Node<'a>, source: &'a [u8]) -> String {
    let kind = node.kind();

    match kind {
        "function_item" | "function_declaration" | "generator_function_declaration"
        | "function_definition" | "method_declaration" | "constructor_declaration" => {
            name_field_or(node, source, "(anonymous)")
        }
        "test_declaration" => name_from_child_kind(node, source, "string_literal", "(test)"),
        "closure_expression" => name_from_closure(node, source),
        "method_definition" if is_objc_method(node) => objc_method_name(node, source),
        "block_literal" => name_from_block(node, source),
        "method_definition" | "method" | "singleton_method" => name_from_method(node, source),
        "arrow_function" | "function_expression" | "function" | "generator_function"
        | "lambda_expression" | "anonymous_function_creation_expression" | "lambda"
        | "func_literal" => {
            name_from_expr(node, source)
        }
        "let_binding" | "value_definition" => name_field_or(node, source, "(anonymous)"),
        "def" | "theorem" | "abbrev" | "where_aux_def" => {
            name_field_or(node, source, "(anonymous)")
        }
        "example" => "(example)".to_string(),
        _ => "(anonymous)".to_string(),
    }
}

fn name_field_or(node: &Node, source: &[u8], fallback: &str) -> String {
    // Direct "name" field (most languages)
    if let Some(n) = node.child_by_field_name("name") {
        return node_text(&n, source).to_string();
    }
    // PHP uses "function_name" child
    if let Some(n) = find_child_by_kind(node, "function_name") {
        return node_text(&n, source).to_string();
    }
    // C/C++: name is inside "declarator" field (possibly nested as function_declarator)
    if let Some(declarator) = node.child_by_field_name("declarator") {
        return extract_declarator_name(&declarator, source)
            .unwrap_or_else(|| fallback.to_string());
    }
    fallback.to_string()
}

/// Extract the function name from a C/C++ declarator node.
/// Handles `function_declarator(declarator: identifier)` nesting.
fn extract_declarator_name(node: &Node, source: &[u8]) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(node, source).to_string()),
        "function_declarator" | "pointer_declarator" | "reference_declarator" => {
            node.child_by_field_name("declarator")
                .and_then(|d| extract_declarator_name(&d, source))
        }
        _ => {
            // Try "declarator" field generically
            node.child_by_field_name("declarator")
                .and_then(|d| extract_declarator_name(&d, source))
                .or_else(|| {
                    // Fallback: first identifier child
                    find_child_by_kind(node, "identifier")
                        .map(|n| node_text(&n, source).to_string())
                })
        }
    }
}

pub(crate) fn find_child_by_kind<'a>(node: &Node<'a>, kind: &str) -> Option<Node<'a>> {
    (0..node.child_count()).find_map(|i| {
        node.child(i).filter(|c| c.kind() == kind)
    })
}

fn name_from_child_kind(node: &Node, source: &[u8], kind: &str, fallback: &str) -> String {
    find_child_by_kind(node, kind)
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| fallback.to_string())
}

fn name_from_closure(node: &Node, source: &[u8]) -> String {
    node.parent()
        .filter(|p| p.kind() == "let_declaration")
        .and_then(|p| p.child_by_field_name("pattern"))
        .map(|pat| node_text(&pat, source).to_string())
        .unwrap_or_else(|| "(closure)".to_string())
}

/// A block is named after the variable it initialises, if any.
fn name_from_block(node: &Node, source: &[u8]) -> String {
    node.parent()
        .filter(|p| p.kind() == "init_declarator")
        .and_then(|p| p.child_by_field_name("declarator"))
        .and_then(|d| block_variable_name(&d, source))
        .unwrap_or_else(|| "(block)".to_string())
}

/// The `name` in `void (^name)(int)`, however deep the declarators nest.
fn block_variable_name(node: &Node, source: &[u8]) -> Option<String> {
    if node.kind() == "identifier" {
        return Some(node_text(node, source).to_string());
    }
    let mut cursor = node.walk();
    let found = node
        .named_children(&mut cursor)
        .filter(|c| c.kind() != "parameter_list")
        .find_map(|c| block_variable_name(&c, source));
    found
}

fn name_from_method(node: &Node, source: &[u8]) -> String {
    let Some(name_node) = node.child_by_field_name("name") else {
        return "(anonymous)".to_string();
    };
    let text = node_text(&name_node, source);
    if let Some(first_child) = node.child(0) {
        let prefix = node_text(&first_child, source);
        if prefix == "get" || prefix == "set" {
            return format!("{prefix} {text}");
        }
    }
    text.to_string()
}

fn name_from_expr(node: &Node, source: &[u8]) -> String {
    let kind = node.kind();
    if kind == "function_expression" || kind == "function" {
        if let Some(name_node) = node.child_by_field_name("name") {
            return node_text(&name_node, source).to_string();
        }
    }
    if let Some(parent) = node.parent() {
        let field = match parent.kind() {
            "variable_declarator" | "short_var_declaration" | "assignment" => "name",
            "pair" => "key",
            _ => return "(anonymous)".to_string(),
        };
        if let Some(n) = parent.child_by_field_name(field) {
            return node_text(&n, source).to_string();
        }
    }
    "(anonymous)".to_string()
}

pub fn node_text<'a>(node: &Node, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}

/// Get line number (1-based) from a tree-sitter node.
pub fn node_line(node: &Node) -> usize {
    node.start_position().row + 1
}

/// Get column number (1-based) from a tree-sitter node.
pub fn node_column(node: &Node) -> usize {
    node.start_position().column + 1
}
