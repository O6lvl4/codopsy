//! Telling languages apart where the extension alone does not.

use super::language::{get_language, SourceLanguage};

/// The language of a file whose content is at hand. Only `.h` needs the
/// content: C and Objective-C share the extension.
pub fn detect_language(file_path: &str, source: &str) -> Option<SourceLanguage> {
    let lang = get_language(file_path)?;
    let is_header = file_path.to_lowercase().ends_with(".h");
    if is_header && looks_like_objc(source) {
        return Some(SourceLanguage::ObjectiveC);
    }
    Some(lang)
}

/// `@interface`, `@protocol` and a bare `@class` are also Doxygen commands, so
/// a C header's comments can start a line with them. Only spellings Doxygen
/// does not share count as evidence.
fn looks_like_objc(source: &str) -> bool {
    source.lines().map(str::trim).any(|line| {
        line == "@end"
            || line.starts_with("#import ")
            || line.starts_with("typedef NS_ENUM(")
            || line.starts_with("typedef NS_OPTIONS(")
            || (line.ends_with(';') && (line.starts_with("@class ") || line.starts_with("@import ")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_told_apart_by_content() {
        let objc = "@interface A : NSObject\n@end\n";
        assert_eq!(detect_language("a.h", objc), Some(SourceLanguage::ObjectiveC));
        let doxygen = "/**\n * @class A\n @interface A\n @endcode\n */\nint a(void);\n";
        assert_eq!(detect_language("a.h", doxygen), Some(SourceLanguage::C));
        assert_eq!(detect_language("a.c", objc), Some(SourceLanguage::C));
    }
}
