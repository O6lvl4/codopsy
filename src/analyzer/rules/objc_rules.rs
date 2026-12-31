use tree_sitter::{Node, Tree};

use crate::analyzer::ast_utils::{find_child_by_kind, node_text};
use crate::analyzer::decl::{is_objc_method, objc_selector};
use crate::types::{Issue, Severity};

use super::run_check;

/// Detect `NSLog` (use os_log instead).
pub fn check_no_nslog(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        if node.kind() != "call_expression" {
            return;
        }
        let Some(func) = node.child_by_field_name("function") else { return };
        if node_text(&func, ctx.source) == "NSLog" {
            ctx.report(node, "no-nslog", "Avoid `NSLog`; use `os_log`".into());
        }
    })
}

/// Detect `@catch` blocks that swallow the exception without a word. A comment
/// explaining why counts as a word.
pub fn check_no_empty_catch(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        if node.kind() != "catch_clause" {
            return;
        }
        let Some(body) = find_child_by_kind(node, "compound_statement") else { return };
        if body.named_child_count() == 0 {
            ctx.report(node, "no-empty-catch", "Empty `@catch` block".into());
        }
    })
}

/// The operands of an `==` / `!=` comparison.
fn equality_operands<'t>(node: &Node<'t>) -> Option<[Node<'t>; 2]> {
    if node.kind() != "binary_expression" {
        return None;
    }
    let op = node.child_by_field_name("operator")?;
    if !matches!(op.kind(), "==" | "!=") {
        return None;
    }
    Some([node.child_by_field_name("left")?, node.child_by_field_name("right")?])
}

/// Detect `s == @"literal"`, which compares pointers rather than text.
pub fn check_no_string_literal_compare(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        let Some(operands) = equality_operands(node) else { return };
        if operands.iter().any(|o| node_text(o, ctx.source).starts_with("@\"")) {
            ctx.report(
                node,
                "no-string-literal-compare",
                "`==` compares string pointers; use `isEqualToString:`".into(),
            );
        }
    })
}

/// Detect `flag == YES`: a `BOOL` can hold a true value other than 1 where it
/// is a `signed char`.
pub fn check_no_yes_compare(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        let Some(operands) = equality_operands(node) else { return };
        if operands.iter().any(|o| node_text(o, ctx.source) == "YES") {
            ctx.report(node, "no-yes-compare", "Do not compare with `YES`; test the value itself".into());
        }
    })
}

/// What a `@property` declares, as far as the ownership rules care.
struct Property<'a> {
    name: &'a str,
    /// Source text of the type and declarator: `NSString *name`.
    declaration: &'a str,
    attributes: Vec<&'a str>,
}

impl Property<'_> {
    fn has(&self, attribute: &str) -> bool {
        self.attributes.contains(&attribute)
    }

    fn is_explicitly_strong(&self) -> bool {
        self.has("strong") || self.has("retain")
    }

    /// `strong` is the default for objects under ARC. A `readonly` property
    /// without an attribute states nothing about how it is stored.
    fn is_strong(&self) -> bool {
        let other = ["weak", "assign", "copy", "unsafe_unretained", "readonly", "class"];
        self.is_explicitly_strong() || !other.iter().any(|a| self.has(a))
    }

    fn is_block(&self) -> bool {
        self.declaration.contains("(^")
    }

    fn is_object(&self) -> bool {
        self.declaration.contains('*') || self.declaration.starts_with("id")
    }
}

fn property<'a>(node: &Node, source: &'a [u8]) -> Option<Property<'a>> {
    if node.kind() != "property_declaration" {
        return None;
    }
    let declaration = find_child_by_kind(node, "struct_declaration")?;
    let mut declarator = find_child_by_kind(&declaration, "struct_declarator")?;
    while declarator.kind() != "identifier" {
        declarator = declarator
            .child_by_field_name("declarator")
            .or_else(|| declarator.named_child(0))?;
    }
    let mut attributes = Vec::new();
    if let Some(list) = find_child_by_kind(node, "property_attributes_declaration") {
        let mut cursor = list.walk();
        attributes.extend(list.named_children(&mut cursor).map(|a| node_text(&a, source)));
    }
    Some(Property {
        name: node_text(&declarator, source),
        declaration: node_text(&declaration, source),
        attributes,
    })
}

fn is_delegate_name(name: &str) -> bool {
    matches!(name, "delegate" | "dataSource") || name.ends_with("Delegate") || name.ends_with("DataSource")
}

/// Detect delegates held strongly, the classic retain cycle.
/// Inspired by SwiftLint's weak_delegate.
pub fn check_weak_delegate(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        let Some(p) = property(node, ctx.source) else { return };
        if is_delegate_name(p.name) && p.is_object() && !p.is_block() && p.is_strong() {
            let message = format!("`{}` is held strongly; declare it `weak` to avoid a retain cycle", p.name);
            ctx.report(node, "weak-delegate", message);
        }
    })
}

/// Detect `strong` strings and blocks. A caller can hand over an
/// `NSMutableString` and change it later; a block may still live on the stack.
pub fn check_prefer_copy_property(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        let Some(p) = property(node, ctx.source) else { return };
        let copied = p.is_block() || p.declaration.starts_with("NSString ");
        if copied && p.is_explicitly_strong() && !p.has("readonly") {
            let message = format!("Declare `{}` as `copy` instead of `strong`", p.name);
            ctx.report(node, "prefer-copy-property", message);
        }
    })
}

/// Overrides whose documentation requires a call to `super`.
const MUST_CALL_SUPER: &[&str] = &[
    "viewDidLoad",
    "viewWillAppear:",
    "viewDidAppear:",
    "viewWillDisappear:",
    "viewDidDisappear:",
    "didReceiveMemoryWarning",
    "awakeFromNib",
    "prepareForReuse",
    "updateConstraints",
];

fn sends_to_super(node: &Node, selector: &str, source: &[u8]) -> bool {
    if node.kind() == "message_expression" {
        let receiver = node.child_by_field_name("receiver");
        let method = node.child_by_field_name("method");
        if let (Some(receiver), Some(method)) = (receiver, method) {
            if node_text(&receiver, source) == "super"
                && node_text(&method, source) == selector.trim_end_matches(':')
            {
                return true;
            }
        }
    }
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(|c| sends_to_super(&c, selector, source));
    found
}

/// Detect lifecycle overrides that never call `super`.
/// Inspired by OCLint's MissingCallToSuper.
pub fn check_missing_super_call(tree: &Tree, source: &[u8], fp: &str, sev: Severity) -> Vec<Issue> {
    run_check(tree, source, fp, sev, |node, ctx| {
        if node.kind() != "method_definition" || !is_objc_method(node) {
            return;
        }
        let selector = objc_selector(node, ctx.source);
        if MUST_CALL_SUPER.contains(&selector.as_str()) && !sends_to_super(node, &selector, ctx.source) {
            ctx.report(node, "missing-super-call", format!("`{selector}` must call `super`"));
        }
    })
}
