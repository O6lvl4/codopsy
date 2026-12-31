/// Node kind classification helpers shared across complexity analysis.
///
/// Node kinds are not globally unique across tree-sitter grammars: `match` is
/// both a Haskell function equation and a Lean 4 pattern match, `instance` is
/// both a Haskell instance head and a Lean instance. Kinds that only ever mean
/// one thing live in the shared tables below; where a kind is contested, the
/// language selects the table.
use tree_sitter::Node;

use crate::analyzer::ast_utils::SourceLanguage;

/// Is this a branching construct for cyclomatic complexity?
pub fn is_cc_increment(kind: &str, lang: SourceLanguage) -> bool {
    if lang == SourceLanguage::Lean {
        return matches!(kind, "if_then_else" | "match_alt" | "by_cases");
    }
    matches!(
        kind,
        // JS/TS / Go / Java / C / C++ / C# / PHP / Scala / Python
        "if_statement"
            | "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "do_statement"
            | "switch_case"
            | "ternary_expression"
            | "catch_clause"
            // Rust
            | "if_expression"
            | "for_expression"
            | "while_expression"
            | "loop_expression"
            | "match_arm"
            // Python
            | "elif_clause"
            | "except_clause"
            | "case_clause"
            // Go
            | "type_case_clause"
            | "communication_case"
            | "select_statement"
            // Ruby
            | "if"
            | "elsif"
            | "unless"
            | "when"
            | "for"
            | "while"
            | "until"
            | "rescue"
            // Haskell
            | "match"
            | "alternative"
            | "guard"
            // Almide
            | "for_in_expression"
            // Erlang
            | "case_expr"
            | "if_expr"
            | "receive_expr"
            | "try_expr"
            | "cr_clause"
            // Gleam: shares "case_clause" with Python
    )
}

/// Branches that need the node, not just its kind: Objective-C spells both
/// `case x:` and `default:` as `case_statement`, and only the former branches.
pub fn is_objc_branch(node: &Node, lang: SourceLanguage) -> bool {
    lang.is_objc_family()
        && match node.kind() {
            "case_statement" => node.child_by_field_name("value").is_some(),
            "conditional_expression" => true,
            _ => false,
        }
}

/// Is this an if-like node?
pub fn is_if_node(kind: &str) -> bool {
    matches!(
        kind,
        "if_statement" | "if_expression" | "if" | "conditional_expression"
            // Lean 4
            | "if_then_else"
    )
}

/// Nodes that only wrap one expression: Almide puts every expression in an
/// `expression` node and most of them in a `primary_expression`, so the `if`
/// of an `else if` sits two nodes below the `else` it continues.
fn is_expression_wrapper(kind: &str) -> bool {
    matches!(kind, "expression" | "primary_expression")
}

/// The expression a wrapper chain holds: `expression > primary_expression >
/// if_expression` is the `if_expression`.
pub fn unwrap_expression<'t>(node: Node<'t>) -> Node<'t> {
    let mut n = node;
    while is_expression_wrapper(n.kind()) && n.named_child_count() == 1 {
        match n.named_child(0) {
            Some(inner) => n = inner,
            None => break,
        }
    }
    n
}

/// Is this `if` the tail of an `else if`, rather than an `if` of its own?
/// It continues a chain, so it neither nests (max-depth, cognitive
/// complexity) nor pays for nesting. Grammars say so three ways: an
/// `else_clause` around it (JS/TS, Rust, Go, C, Java), the `else` field of
/// the parent `if` (Lean 4), or that field through expression wrappers
/// (Almide).
pub fn is_else_if(node: &Node) -> bool {
    if !is_if_node(node.kind()) {
        return false;
    }
    let mut child = *node;
    let mut parent = node.parent();
    while let Some(p) = parent {
        let kind = p.kind();
        if kind == "else_clause" {
            return true;
        }
        if is_expression_wrapper(kind) {
            child = p;
            parent = p.parent();
            continue;
        }
        if is_if_node(kind) {
            let (_, _, else_field) = if_fields(kind);
            return p.child_by_field_name(else_field).is_some_and(|alt| alt.id() == child.id());
        }
        return false;
    }
    false
}

/// Is this a nesting construct for cognitive complexity?
pub fn is_nesting_construct(kind: &str, lang: SourceLanguage) -> bool {
    if lang == SourceLanguage::Lean {
        return matches!(kind, "match" | "induction");
    }
    matches!(
        kind,
        // JS/TS / Go / Java / C / C++ / C# / PHP
        "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "do_statement"
            | "switch_statement"
            | "catch_clause"
            | "ternary_expression"
            // Rust
            | "for_expression"
            | "while_expression"
            | "loop_expression"
            | "match_expression"
            // Python
            | "except_clause"
            // Go
            | "select_statement"
            // Ruby
            | "for"
            | "while"
            | "until"
            | "unless"
            | "case"
            | "rescue"
            // Almide
            | "for_in_expression"
            // Erlang
            | "case_expr"
            | "receive_expr"
            // Gleam: shares "case" with Ruby
    )
}

/// Is this a break/continue node?
pub fn is_break_continue(kind: &str) -> bool {
    matches!(
        kind,
        "break_statement"
            | "continue_statement"
            | "break_expression"
            | "continue_expression"
            | "break"
    )
}

/// Is this a logical operator?
pub fn is_logical_op(op: &str) -> bool {
    // `∧` / `∨` are Lean 4's `And` / `Or` connectives.
    matches!(op, "&&" | "||" | "??" | "and" | "or" | "∧" | "∨")
}

/// Field names for the (left, operator, right) parts of a binary expression.
/// tree-sitter grammars disagree on the naming; Lean 4 uses lhs/op/rhs.
pub fn binary_op_fields(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match kind {
        "binary_expression" => Some(("left", "operator", "right")),
        "binary_op" => Some(("lhs", "op", "rhs")),
        _ => None,
    }
}

/// Field names for the (condition, consequence, alternative) parts of an if node.
pub fn if_fields(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "if_then_else" => ("cond", "then", "else"),
        _ => ("condition", "consequence", "alternative"),
    }
}

/// Operator text of a binary node, if it is a *logical* operator.
/// Returns `None` for non-binary nodes and for arithmetic/comparison operators.
pub fn logical_op_text<'a>(node: &Node, source: &'a [u8]) -> Option<&'a str> {
    let (_, op_field, _) = binary_op_fields(node.kind())?;
    let op = node.child_by_field_name(op_field)?.utf8_text(source).unwrap_or("");
    is_logical_op(op).then_some(op)
}

/// Collect logical operator kinds from a binary expression tree (flattened).
fn collect_logical_ops(node: &Node, source: &[u8], ops: &mut Vec<String>) {
    let Some((left_field, _, right_field)) = binary_op_fields(node.kind()) else { return };
    let Some(op) = logical_op_text(node, source) else { return };
    if let Some(left) = node.child_by_field_name(left_field) {
        collect_logical_ops(&left, source, ops);
    }
    ops.push(op.to_string());
    if let Some(right) = node.child_by_field_name(right_field) {
        collect_logical_ops(&right, source, ops);
    }
}

/// Count the number of distinct adjacent operator "groups" in a logical expression.
pub fn count_logical_op_switches(node: &Node, source: &[u8]) -> usize {
    let mut ops = Vec::new();
    collect_logical_ops(node, source, &mut ops);
    let mut count = 0;
    let mut prev_op: Option<&str> = None;
    for op in &ops {
        if prev_op != Some(op.as_str()) {
            count += 1;
        }
        prev_op = Some(op.as_str());
    }
    count
}

/// Check if a node is a top-level logical binary expression.
pub fn is_top_level_logical(node: &Node, source: &[u8]) -> bool {
    if logical_op_text(node, source).is_none() {
        return false;
    }
    let Some(parent) = node.parent() else { return true };
    logical_op_text(&parent, source).is_none()
}
