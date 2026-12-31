//! Apple's macros, neutralised before parsing.
//!
//! `NS_ASSUME_NONNULL_BEGIN`, `NS_SWIFT_NAME(...)` and friends expand to
//! attributes or nothing, but a parser without a preprocessor sees a stray
//! identifier, and one in front of an `@interface` can cost the whole file.
//! `NS_ENUM(type, name)` likewise hides an enum. They are overwritten with spaces of the same length, so every offset in the
//! tree still points into the original source.

use crate::analyzer::ast_utils::SourceLanguage;

/// The `@` words Objective-C itself has. In Wyve any other one is a contract,
/// such as `@bounds(xs: n)` or `@simd`, which the grammar does not know.
const OBJC_AT_WORDS: &[&str] = &[
    "autoreleasepool", "available", "catch", "class", "compatibility_alias", "defs", "dynamic",
    "encode", "end", "finally", "implementation", "import", "interface", "optional", "package",
    "private", "property", "protected", "protocol", "public", "required", "selector",
    "synchronized", "synthesize", "throw", "try", "YES", "NO",
];

/// Macros that annotate a declaration and carry no code of their own. An entry
/// ending in `_` is a prefix; anything else must match the whole word.
const ANNOTATIONS: &[&str] = &[
    "NS_ASSUME_NONNULL_",
    "NS_HEADER_AUDIT_",
    "NS_SWIFT_",
    "NS_REFINED_FOR_SWIFT",
    "NS_DESIGNATED_INITIALIZER",
    "NS_REQUIRES_SUPER",
    "NS_REQUIRES_NIL_TERMINATION",
    "NS_UNAVAILABLE",
    "NS_AVAILABLE",
    "NS_AVAILABLE_",
    "NS_DEPRECATED",
    "NS_DEPRECATED_",
    "NS_CLASS_AVAILABLE",
    "NS_CLASS_AVAILABLE_",
    "NS_CLASS_DEPRECATED_",
    "NS_EXTENSION_UNAVAILABLE",
    "NS_EXTENSION_UNAVAILABLE_",
    "NS_RETURNS_",
    "NS_FORMAT_FUNCTION",
    "NS_FORMAT_ARGUMENT",
    "NS_NOESCAPE",
    "NS_ROOT_CLASS",
    "NS_WARN_UNUSED_RESULT",
    "CF_RETURNS_",
    "CF_ASSUME_NONNULL_",
    "CF_IMPLICIT_BRIDGING_",
    "API_AVAILABLE",
    "API_UNAVAILABLE",
    "API_DEPRECATED",
    "API_DEPRECATED_",
    "OBJC_EXPORT",
    "OBJC_ROOT_CLASS",
    "FOUNDATION_EXPORT",
    "FOUNDATION_EXTERN",
    "UIKIT_EXTERN",
    "UI_APPEARANCE_SELECTOR",
    "IB_DESIGNABLE",
];

fn is_annotation(word: &[u8]) -> bool {
    ANNOTATIONS.iter().any(|a| {
        let a = a.as_bytes();
        word == a || (a.ends_with(b"_") && word.starts_with(a))
    })
}

pub(super) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Macros that declare an enum as `MACRO(type, name)`.
fn is_enum_macro(word: &[u8]) -> bool {
    matches!(
        word,
        b"NS_ENUM" | b"NS_OPTIONS" | b"NS_CLOSED_ENUM" | b"NS_ERROR_ENUM" | b"CF_ENUM" | b"CF_OPTIONS"
    )
}

/// A project's own annotation: an ALL_CAPS word alone on the line above an
/// `@interface` or other `@` declaration, like `AS_SUBCLASSING_RESTRICTED`.
fn is_lone_annotation(src: &[u8], start: usize, end: usize) -> bool {
    let caps = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_';
    if !src[start..end].iter().all(caps) || (start > 0 && src[start - 1] != b'\n') {
        return false;
    }
    let gap = src[end..].iter().take_while(|b| b.is_ascii_whitespace()).count();
    src[end..end + gap].contains(&b'\n') && src.get(end + gap) == Some(&b'@')
}

/// End of the balanced `( ... )` that opens at `open`, or `open` if there is
/// none or it never closes.
fn arguments_end(src: &[u8], open: usize) -> usize {
    if src.get(open) != Some(&b'(') {
        return open;
    }
    let mut depth = 0usize;
    for (i, &b) in src.iter().enumerate().skip(open) {
        match b {
            b'(' => depth += 1,
            b')' if depth == 1 => return i + 1,
            b')' => depth -= 1,
            _ => {}
        }
    }
    open
}

fn blank(out: &mut [u8]) {
    for byte in out.iter_mut().filter(|b| **b != b'\n') {
        *byte = b' ';
    }
}

/// `typedef NS_ENUM(NSInteger, Name)` becomes `enum Name`, padded so that
/// `Name` keeps its offset. The `typedef` goes because nothing follows the
/// closing brace for it to name.
fn rewrite_enum(out: &mut [u8], word: usize, end: usize, typedef: Option<usize>) {
    let name = out[word..end].iter().position(|&b| b == b',').map(|comma| word + comma + 1);
    blank(&mut out[word..name.unwrap_or(end)]);
    blank(&mut out[end - 1..end]);
    out[word..word + 4].copy_from_slice(b"enum");
    if let Some(start) = typedef {
        blank(&mut out[start..word]);
    }
}

/// Offset just past the current line and any `\\`-continued ones.
pub(super) fn directive_end(src: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < src.len() && (src[i] != b'\n' || src[i - 1] == b'\\') {
        i += 1;
    }
    i
}

/// End of the comment or literal starting at `start`, if one does. Text in
/// there is not code, and an unbalanced `(` in it must not swallow what follows.
pub(super) fn inert_end(src: &[u8], start: usize) -> Option<usize> {
    let rest = &src[start..];
    if rest.starts_with(b"//") {
        return Some(start + rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len()));
    }
    if rest.starts_with(b"/*") {
        let close = rest[2..].windows(2).position(|w| w == b"*/");
        return Some(close.map_or(src.len(), |c| start + 2 + c + 2));
    }
    let quote = rest[0];
    if !matches!(quote, b'"' | b'\'') {
        return None;
    }
    let mut i = start + 1;
    while i < src.len() && src[i] != quote && src[i] != b'\n' {
        i += if src[i] == b'\\' { 2 } else { 1 };
    }
    Some((i + 1).min(src.len()))
}

/// End of the Wyve-only syntax starting with an `@` at `start`, if it is any:
/// a contract with its arguments, or an import or a line of a package manifest,
/// which run to the end of the line.
fn wyve_syntax_end(src: &[u8], start: usize) -> Option<usize> {
    if src[start] != b'@' {
        return None;
    }
    let word_end = start + 1 + src[start + 1..].iter().take_while(|b| is_word(**b)).count();
    let word = &src[start + 1..word_end];
    let line_end = start + src[start..].iter().position(|&b| b == b'\n').unwrap_or(src.len() - start);
    let has_operand = src[word_end..line_end].iter().any(|b| is_word(*b));
    if word == b"package" && has_operand {
        // A manifest: everything up to its `@end` is about packages.
        let end = src[start..].windows(5).position(|w| w == b"\n@end");
        return Some(end.map_or(line_end, |e| start + e + 5));
    }
    if matches!(word, b"import" | b"requires") && has_operand {
        return Some(line_end);
    }
    // `@1` and `@[` are literals.
    let is_name = word.first().is_some_and(|b| !b.is_ascii_digit());
    let known = !is_name || OBJC_AT_WORDS.iter().any(|w| w.as_bytes() == word);
    (!known).then(|| arguments_end(src, word_end))
}

/// `source` with those macros neutralised, byte for byte the same length.
/// Preprocessor lines are left alone: `#define NS_UNAVAILABLE` needs its name.
pub fn blank_macros(source: &str, language: SourceLanguage) -> Vec<u8> {
    let src = source.as_bytes();
    let mut out = src.to_vec();
    let mut i = 0;
    let is_wyve = language == SourceLanguage::Wyve;
    let mut at_line_start = true;
    // Where a `typedef` started, while only whitespace has followed it.
    let mut typedef = None;
    while i < src.len() {
        let b = src[i];
        if b == b'#' && at_line_start {
            i = directive_end(src, i);
            continue;
        }
        if let Some(end) = inert_end(src, i) {
            at_line_start = false;
            i = end;
            continue;
        }
        if let Some(end) = wyve_syntax_end(src, i).filter(|_| is_wyve) {
            blank(&mut out[i..end]);
            i = end;
            continue;
        }
        if !is_word(b) {
            let space = b.is_ascii_whitespace();
            at_line_start = b == b'\n' || (at_line_start && space);
            typedef = typedef.filter(|_| space);
            i += 1;
            continue;
        }
        at_line_start = false;
        let word_end = i + src[i..].iter().take_while(|b| is_word(**b)).count();
        let word = &src[i..word_end];
        let args_end = arguments_end_if_macro(src, word, word_end);
        if is_enum_macro(word) && args_end > word_end {
            rewrite_enum(&mut out, i, args_end, typedef);
        } else if is_annotation(word) || is_lone_annotation(src, i, word_end) {
            blank(&mut out[i..args_end]);
        } else if word == b"auto" {
            // C23 and C++ infer the type; the grammar wants to see one.
            out[i..word_end].copy_from_slice(b"long");
        }
        typedef = (word == b"typedef").then_some(i);
        i = args_end;
    }
    out
}

/// Arguments are only skipped for the macros handled here; an ordinary call's
/// arguments are scanned like any other code.
fn arguments_end_if_macro(src: &[u8], word: &[u8], word_end: usize) -> usize {
    if is_enum_macro(word) || is_annotation(word) {
        arguments_end(src, word_end)
    } else {
        word_end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::ast_utils::parse_source;

    fn blanked(source: &str) -> String {
        let out = blanked_as(source, SourceLanguage::ObjectiveC);
        out
    }

    fn blanked_as(source: &str, language: SourceLanguage) -> String {
        let out = String::from_utf8(blank_macros(source, language)).unwrap();
        assert_eq!(out.len(), source.len(), "offsets must not move");
        out
    }

    #[test]
    fn wyve_contracts_go_and_objc_words_stay() {
        let wyve = |s| blanked_as(s, SourceLanguage::Wyve);
        assert_eq!(wyve("@bounds(xs: n)\n@simd\n+ (int)a;"), "              \n     \n+ (int)a;");
        assert_eq!(wyve("@import Maps (World as W);"), " ".repeat(26));
        let manifest = wyve("@package Game from:@\"x\"\n@requires P at:@\"../p\"\n@end\n");
        assert_eq!(manifest.trim(), "");
        for kept in ["@interface A", "@selector(a:)", "@[@1, @\"@bounds(\"]", "@package\nint a;"] {
            assert_eq!(wyve(kept), kept);
        }
        assert_eq!(blanked("@bounds(xs: n)"), "@bounds(xs: n)", "only Wyve has contracts");
    }

    #[test]
    fn comments_and_strings_are_not_code() {
        for src in ["// NS_SWIFT_NAME(\nint a;", "/* auto NS_ENUM( */ int a;", "@\"NS_UNAVAILABLE \\\" auto\""] {
            assert_eq!(blanked(src), src);
        }
    }

    #[test]
    fn annotations_go_and_everything_else_stays() {
        assert_eq!(blanked("- (id)a NS_SWIFT_NAME(b(c:));"), "- (id)a                     ;");
        assert_eq!(blanked("NS_ASSUME_NONNULL_BEGIN\nint é;"), "                       \nint é;");
        assert_eq!(blanked("MY_NS_UNAVAILABLE(x)"), "MY_NS_UNAVAILABLE(x)");
    }

    #[test]
    fn preprocessor_lines_are_untouched() {
        let define = "#define NS_UNAVAILABLE \\\n  NS_SWIFT_NAME(x)\n";
        assert_eq!(blanked(define), define);
    }

    #[test]
    fn enum_macros_become_enums() {
        assert_eq!(blanked("typedef NS_ENUM(NSInteger, A) {"), "        enum               A  {");
        assert_eq!(blanked("NS_ENUM(NSInteger) {"), "enum               {");
    }

    #[test]
    fn lone_annotations_need_a_declaration_below() {
        assert_eq!(blanked("MY_FINAL\n@interface A"), "        \n@interface A");
        assert_eq!(blanked("MY_FINAL\nint a;"), "MY_FINAL\nint a;");
    }

    #[test]
    fn unbalanced_and_truncated_input_does_not_panic() {
        for src in ["NS_ENUM(", "typedef NS_ENUM(a, b", "NS_SWIFT_NAME((", "#", "NS_ENUM", "NS_ENUM()", "\"a\\", "/*", "/", "@"] {
            blanked(src);
            blanked_as(src, SourceLanguage::Wyve);
        }
    }

    #[test]
    fn a_typical_header_parses_cleanly() {
        let src = "NS_ASSUME_NONNULL_BEGIN\n\
                   typedef NS_OPTIONS(NSUInteger, O) {\n  OA = 1 << 0,\n};\n\
                   MY_FINAL\n@interface A : NSObject\n\
                   - (instancetype)init NS_UNAVAILABLE;\n@end\n\
                   NS_ASSUME_NONNULL_END\n";
        let tree = parse_source(src, SourceLanguage::ObjectiveC).unwrap();
        assert!(!tree.root_node().has_error(), "{}", tree.root_node().to_sexp());
    }
}
