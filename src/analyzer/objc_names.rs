//! Reserved words used as names, which Objective-C allows and the grammar does
//! not.
//!
//! `- (void)add:(int)a struct:(int)b` has a label called `struct`, and outside
//! of `for (x in xs)` the word `in` is a variable like any other. Such a word
//! gets a letter in the other case, `Struct` and `iN`, so the parser sees an
//! identifier and no offset moves. Names are read from the original source.

use super::objc_macros::{directive_end, inert_end, is_word};

const RESERVED: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else",
    "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long", "register",
    "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef",
    "union", "unsigned", "void", "volatile", "while",
];

/// What an open bracket belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// `[`: a message, or a subscript.
    Square,
    /// The header of a `for`, before its `in` has come.
    For,
    Other,
}

/// Offset of the first byte from `from` on that is no white space.
fn skip_space(src: &[u8], from: usize) -> usize {
    from + src[from..]
        .iter()
        .take_while(|b| b.is_ascii_whitespace())
        .count()
}

fn word_at(src: &[u8], from: usize) -> &[u8] {
    let len = src[from..].iter().take_while(|b| is_word(**b)).count();
    &src[from..from + len]
}

/// Is the `in` at `start..end` the one of `for (x in xs)`? A name comes before
/// it and a value after it. In `for (id in in xs)` that is the second one, in
/// `for (id x in in.all)` the first.
fn is_loop_in(src: &[u8], start: usize, end: usize) -> bool {
    let named = src[..start].iter().rev().find(|b| !b.is_ascii_whitespace()).is_some_and(|b| is_word(*b));
    let next = skip_space(src, end);
    let has_value = src.get(next).is_some_and(|b| is_word(*b) || b"[(@*&\"{^".contains(b));
    if !named || !has_value {
        return false;
    }
    // `in in[0]` takes an element of a variable, `in in [a b]` loops over it.
    let after = next + 2;
    let is_second = word_at(src, next) == b"in"
        && src.get(after).is_some_and(|b| b.is_ascii_whitespace())
        && is_loop_in(src, next, after);
    !is_second
}

/// Gives those words another case. `src` has its macros blanked already.
pub fn rename_reserved(src: &mut [u8]) {
    let mut open: Vec<Open> = Vec::new();
    // Brackets that were open where the declaration of a method began.
    let mut declared: Option<usize> = None;
    let mut last_word_is_for = false;
    let mut at_line_start = true;
    let mut i = 0;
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
        if is_word(b) {
            let end = i + word_at(src, i).len();
            rename_word(src, i, end, &mut open, declared);
            last_word_is_for = src[i..end] == *b"for";
            at_line_start = false;
            i = end;
            continue;
        }
        match b {
            b'-' | b'+' if at_line_start && src.get(skip_space(src, i + 1)) == Some(&b'(') => {
                declared = Some(open.len());
            }
            b'(' if last_word_is_for => open.push(Open::For),
            b'[' => open.push(Open::Square),
            b'(' | b'{' => {
                declared = declared.filter(|_| b == b'(');
                open.push(Open::Other);
            }
            b')' | b']' | b'}' => {
                open.pop();
            }
            b';' => declared = None,
            _ => {}
        }
        let space = b.is_ascii_whitespace();
        last_word_is_for &= space;
        at_line_start = b == b'\n' || (at_line_start && space);
        i += 1;
    }
}

fn rename_word(
    src: &mut [u8],
    start: usize,
    end: usize,
    open: &mut [Open],
    declared: Option<usize>,
) {
    let in_labels = declared == Some(open.len());
    if &src[start..end] == b"in" {
        // `(in int)x` in a declaration says which way an argument goes.
        if declared.is_some() && !in_labels {
            return;
        }
        if let Some(header) = open.last_mut().filter(|o| **o == Open::For) {
            if is_loop_in(src, start, end) {
                *header = Open::Other;
                return;
            }
        }
        src[end - 1] = b'N';
        return;
    }
    let is_label = src.get(skip_space(src, end)) == Some(&b':');
    let has_labels = in_labels || open.last() == Some(&Open::Square);
    if is_label && has_labels && RESERVED.iter().any(|w| w.as_bytes() == &src[start..end]) {
        src[start].make_ascii_uppercase();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::ast_utils::{parse_source, SourceLanguage};

    fn renamed(source: &str) -> String {
        let mut out = source.as_bytes().to_vec();
        rename_reserved(&mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn reserved_words_are_labels_in_declarations_and_messages() {
        assert_eq!(
            renamed("- (void)a:(struct S)x struct:(int)y if:(int)z;"),
            "- (void)a:(struct S)x Struct:(int)y If:(int)z;"
        );
        assert_eq!(
            renamed("[x a:1 default:2 for :3];"),
            "[x a:1 Default:2 For :3];"
        );
    }

    #[test]
    fn case_labels_and_types_stay() {
        for src in [
            "switch (x) { default: return y ? 1 : 2; }",
            "[x run:^{ switch (y) { default: break; } }];",
            "- (void)a { switch (x) { default: (void)y; } }",
            "- (void)a:(const int)x;\nstruct S { int a : 3; };",
        ] {
            assert_eq!(renamed(src), src);
        }
    }

    #[test]
    fn in_is_a_name_but_for_the_loop() {
        assert_eq!(
            renamed("int in = 3; in = f(in, a[in]);"),
            "int iN = 3; iN = f(iN, a[iN]);"
        );
        assert_eq!(
            renamed("for (id in in xs) { g(in); }"),
            "for (id iN in xs) { g(iN); }"
        );
        assert_eq!(renamed("for (T *x in in) {}"), "for (T *x in iN) {}");
        assert_eq!(renamed("for (T *x in in.all) {}"), "for (T *x in iN.all) {}");
        assert_eq!(renamed("for (T *x in in[0]) {}"), "for (T *x in iN[0]) {}");
        assert_eq!(renamed("for (id in in [a b]) {}"), "for (id iN in [a b]) {}");
        assert_eq!(
            renamed("for (int in = 0; in < 3; in++) {}"),
            "for (int iN = 0; iN < 3; iN++) {}"
        );
        for src in [
            "for (id x in [a b:c]) {}",
            "for\n(x in @[@1]) {}",
            "- (void)a:(in int)x;",
            "// in\n\"in\"; int inner;",
            "#define in x\n",
        ] {
            assert_eq!(renamed(src), src);
        }
    }

    #[test]
    fn they_parse_in_both_languages() {
        let src = "@implementation A\n\
                   - (void)a:(int)x struct:(S *)r default:(int)in {\n  int k = in;\n\
                   for (id in in xs) { [self a:k struct:r default:in]; }\n}\n@end\n";
        for language in [SourceLanguage::ObjectiveC, SourceLanguage::Wyve] {
            let tree = parse_source(src, language).unwrap();
            assert!(
                !tree.root_node().has_error(),
                "{}",
                tree.root_node().to_sexp()
            );
        }
    }

    #[test]
    fn unbalanced_input_does_not_panic() {
        for src in [
            "in",
            "for (in",
            "- (",
            "]])",
            "for (x in",
            "[if:",
            "-",
            "for",
        ] {
            renamed(src);
        }
    }
}
