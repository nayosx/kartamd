//! Lightweight, zero-dependency syntax highlighting for fenced code blocks in Read/Split view.
//! Maps tokens directly onto the active [`Palette`] so every theme looks cohesive.

use crate::theme::Palette;
use eframe::egui::{text::LayoutJob, FontId, TextFormat};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Js,
    Python,
    Shell,
    Json,
    Yaml,
    Toml,
    Sql,
    Html,
    Css,
    Go,
    C,
    Java,
}

fn parse_lang(lang: &str) -> Option<Lang> {
    match lang.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => Some(Lang::Rust),
        "js" | "javascript" | "mjs" | "cjs" | "ts" | "typescript" | "jsx" | "tsx" => Some(Lang::Js),
        "py" | "python" => Some(Lang::Python),
        "sh" | "bash" | "zsh" | "shell" | "console" => Some(Lang::Shell),
        "json" | "jsonc" => Some(Lang::Json),
        "yaml" | "yml" => Some(Lang::Yaml),
        "toml" => Some(Lang::Toml),
        "sql" => Some(Lang::Sql),
        "html" | "xml" | "svg" | "htm" => Some(Lang::Html),
        "css" | "scss" | "sass" => Some(Lang::Css),
        "go" | "golang" => Some(Lang::Go),
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" => Some(Lang::C),
        "java" | "kt" | "kotlin" | "swift" => Some(Lang::Java),
        _ => None,
    }
}

/// Highlights `code` using the palette colors, preserving exact 1:1 bytes (`job.text == code`).
pub fn highlight_code(code: &str, lang: &str, font: FontId, p: &Palette) -> LayoutJob {
    let Some(lang) = parse_lang(lang) else {
        return LayoutJob::single_section(code.to_string(), TextFormat::simple(font, p.text));
    };

    let mut job = LayoutJob::default();
    let plain = TextFormat::simple(font.clone(), p.text);
    let comment = TextFormat { italics: true, ..TextFormat::simple(font.clone(), p.faint) };
    let string = TextFormat::simple(font.clone(), p.green);
    let number = TextFormat::simple(font.clone(), p.purple);
    let keyword = TextFormat::simple(font.clone(), p.red);
    let ty = TextFormat::simple(font.clone(), p.yellow);
    let func = TextFormat::simple(font.clone(), p.blue);
    let attr = TextFormat::simple(font.clone(), p.aqua);
    let bytes = code.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut line_start = true;

    let push = |job: &mut LayoutJob, start: usize, end: usize, fmt: &TextFormat| {
        if start < end {
            let slice = &code[start..end];
            if let Some(last) = job.sections.last_mut() {
                if last.format == *fmt && last.byte_range.end.0 == job.text.len() {
                    job.text.push_str(slice);
                    last.byte_range.end.0 = job.text.len();
                    return;
                }
            }
            job.append(slice, 0.0, fmt.clone());
        }
    };

    while i < len {
        let b = bytes[i];

        // Track start-of-line for YAML/TOML keys and sections.
        if b == b'\n' {
            push(&mut job, i, i + 1, &plain);
            i += 1;
            line_start = true;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' {
            let start = i;
            while i < len && matches!(bytes[i], b' ' | b'\t' | b'\r') {
                i += 1;
            }
            push(&mut job, start, i, &plain);
            continue;
        }

        // HTML/XML comments: <!-- ... -->
        if lang == Lang::Html && code[i..].starts_with("<!--") {
            let start = i;
            i = code[i + 4..].find("-->").map_or(len, |off| i + 4 + off + 3);
            push(&mut job, start, i, &comment);
            line_start = false;
            continue;
        }

        // Block comments: /* ... */
        if matches!(lang, Lang::Rust | Lang::Js | Lang::Json | Lang::Sql | Lang::Css | Lang::Go | Lang::C | Lang::Java)
            && code[i..].starts_with("/*")
        {
            let start = i;
            i = code[i + 2..].find("*/").map_or(len, |off| i + 2 + off + 2);
            push(&mut job, start, i, &comment);
            line_start = false;
            continue;
        }

        // Line comments: //, --, #
        let is_slash_comment = matches!(lang, Lang::Rust | Lang::Js | Lang::Json | Lang::Go | Lang::C | Lang::Java | Lang::Css)
            && code[i..].starts_with("//");
        let is_sql_comment = lang == Lang::Sql && code[i..].starts_with("--");
        let is_hash_comment = matches!(lang, Lang::Python | Lang::Shell | Lang::Yaml | Lang::Toml) && b == b'#';
        if is_slash_comment || is_sql_comment || is_hash_comment {
            let start = i;
            i = code[i..].find('\n').map_or(len, |off| i + off);
            push(&mut job, start, i, &comment);
            line_start = false;
            continue;
        }

        // Rust attributes (#[...]) / C preprocessor (#include...)
        if (lang == Lang::Rust && code[i..].starts_with("#[")) || (lang == Lang::Rust && code[i..].starts_with("#![")) {
            let start = i;
            let mut depth = 0usize;
            while i < len {
                if bytes[i] == b'[' {
                    depth += 1;
                } else if bytes[i] == b']' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                } else if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            push(&mut job, start, i, &attr);
            line_start = false;
            continue;
        }
        if lang == Lang::C && line_start && b == b'#' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            push(&mut job, start, i, &attr);
            line_start = false;
            continue;
        }

        // TOML [section] headers
        if lang == Lang::Toml && line_start && b == b'[' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                let ch = bytes[i];
                i += 1;
                if ch == b']' && (i >= len || bytes[i] != b']') {
                    break;
                }
            }
            push(&mut job, start, i, &func);
            line_start = false;
            continue;
        }

        // Decorators / annotations: @ident
        if matches!(lang, Lang::Python | Lang::Js | Lang::Java | Lang::Css) && b == b'@' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'.' | b'-')) {
                i += 1;
            }
            push(&mut job, start, i, &attr);
            line_start = false;
            continue;
        }

        // HTML/XML tag names: <tag or </tag
        if lang == Lang::Html && b == b'<' {
            let start = i;
            i += 1;
            if i < len && matches!(bytes[i], b'/' | b'!' | b'?') {
                i += 1;
            }
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':')) {
                i += 1;
            }
            push(&mut job, start, i, &attr);
            line_start = false;
            continue;
        }

        // Strings: "...", '...', `...`
        let is_quote = match lang {
            Lang::Rust => matches!(b, b'"'),
            Lang::Json => b == b'"',
            Lang::Js | Lang::Shell => matches!(b, b'"' | b'\'' | b'`'),
            Lang::Python | Lang::Yaml | Lang::Toml | Lang::Sql | Lang::Html | Lang::Css | Lang::Go | Lang::C | Lang::Java => {
                matches!(b, b'"' | b'\'')
            }
        };
        if is_quote {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                let ch = bytes[i];
                if ch == b'\\' && i + 1 < len {
                    // Advance past escape safely (next byte might start UTF-8 char).
                    i += 1;
                    let step = code[i..].chars().next().map_or(1, char::len_utf8);
                    i += step;
                    continue;
                }
                i += 1;
                if ch == quote {
                    break;
                }
                if ch == b'\n' && matches!(lang, Lang::Json | Lang::Toml | Lang::Yaml) {
                    break;
                }
            }
            // JSON keys ("key":) get blue instead of green.
            let fmt = if lang == Lang::Json && next_non_ws(bytes, i) == Some(b':') { &func } else { &string };
            push(&mut job, start, i, fmt);
            line_start = false;
            continue;
        }

        // Numbers: 0x..., 123, 3.14
        if b.is_ascii_digit() {
            let start = i;
            if b == b'0' && i + 1 < len && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
                i += 2;
                while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < len && (bytes[i].is_ascii_digit() || matches!(bytes[i], b'.' | b'_')) {
                    i += 1;
                }
                if i < len && matches!(bytes[i], b'e' | b'E') {
                    i += 1;
                    if i < len && matches!(bytes[i], b'+' | b'-') {
                        i += 1;
                    }
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            push(&mut job, start, i, &number);
            line_start = false;
            continue;
        }

        // Identifiers, keywords, keys, function calls
        if b.is_ascii_alphabetic() || b == b'_' || (lang == Lang::Shell && b == b'$') {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (matches!(lang, Lang::Yaml | Lang::Toml | Lang::Css) && bytes[i] == b'-'))
            {
                i += 1;
            }
            let word = &code[start..i];
            let next_nw = next_non_ws(bytes, i);
            let fmt = if matches!(lang, Lang::Yaml | Lang::Toml) && line_start && matches!(next_nw, Some(b':' | b'=')) {
                &func
            } else if lang == Lang::Shell && b == b'$' {
                &attr
            } else if is_constant(lang, word) {
                &ty
            } else if is_keyword(lang, word) {
                &keyword
            } else if next_nw == Some(b'(') && !matches!(lang, Lang::Json | Lang::Yaml | Lang::Toml | Lang::Html) {
                &func
            } else if word.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
                && matches!(lang, Lang::Rust | Lang::Js | Lang::Python | Lang::Go | Lang::C | Lang::Java)
            {
                &ty
            } else {
                &plain
            };
            push(&mut job, start, i, fmt);
            line_start = false;
            continue;
        }

        // Single character fallback (UTF-8 safe).
        let step = code[i..].chars().next().map_or(1, char::len_utf8);
        push(&mut job, i, i + step, &plain);
        i += step;
        line_start = false;
    }

    job
}

fn next_non_ws(bytes: &[u8], mut i: usize) -> Option<u8> {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    bytes.get(i).copied()
}

fn is_constant(lang: Lang, word: &str) -> bool {
    let common = ["true", "false", "null", "True", "False", "None", "nil", "undefined", "NaN"];
    if common.contains(&word) {
        return true;
    }
    match lang {
        Lang::Rust => matches!(
            word,
            "self" | "Self" | "Some" | "Ok" | "Err" | "String" | "Vec" | "Option" | "Result" | "Box" | "Arc" | "Rc"
                | "bool" | "char" | "str" | "usize" | "isize" | "i8" | "i16" | "i32" | "i64" | "i128" | "u8" | "u16"
                | "u32" | "u64" | "u128" | "f32" | "f64"
        ),
        Lang::Sql => {
            let w = word.to_ascii_uppercase();
            matches!(w.as_str(), "NULL" | "TRUE" | "FALSE" | "INT" | "INTEGER" | "TEXT" | "VARCHAR" | "BOOLEAN" | "DATE" | "TIMESTAMP")
        }
        _ => false,
    }
}

fn is_keyword(lang: Lang, word: &str) -> bool {
    match lang {
        Lang::Rust => matches!(
            word,
            "fn" | "let" | "mut" | "const" | "static" | "pub" | "struct" | "enum" | "impl" | "trait" | "type"
                | "where" | "for" | "in" | "while" | "loop" | "if" | "else" | "match" | "return" | "break"
                | "continue" | "use" | "mod" | "crate" | "super" | "as" | "ref" | "move" | "async" | "await"
                | "unsafe" | "extern" | "dyn"
        ),
        Lang::Js => matches!(
            word,
            "function" | "const" | "let" | "var" | "return" | "if" | "else" | "for" | "while" | "do" | "switch"
                | "case" | "break" | "continue" | "default" | "new" | "class" | "extends" | "import" | "export"
                | "from" | "as" | "async" | "await" | "try" | "catch" | "finally" | "throw" | "typeof" | "instanceof"
                | "interface" | "type" | "enum" | "implements" | "public" | "private" | "protected" | "readonly"
                | "this" | "super" | "of" | "in"
        ),
        Lang::Python => matches!(
            word,
            "def" | "class" | "return" | "if" | "elif" | "else" | "for" | "while" | "break" | "continue" | "pass"
                | "import" | "from" | "as" | "try" | "except" | "finally" | "raise" | "with" | "lambda" | "yield"
                | "async" | "await" | "and" | "or" | "not" | "in" | "is" | "global" | "nonlocal" | "assert"
        ),
        Lang::Shell => matches!(
            word,
            "if" | "then" | "else" | "elif" | "fi" | "for" | "while" | "do" | "done" | "case" | "esac" | "in"
                | "function" | "return" | "export" | "local" | "readonly" | "exit" | "echo" | "cd" | "sudo"
        ),
        Lang::Sql => {
            let w = word.to_ascii_uppercase();
            matches!(
                w.as_str(),
                "SELECT" | "FROM" | "WHERE" | "INSERT" | "INTO" | "VALUES" | "UPDATE" | "SET" | "DELETE"
                    | "CREATE" | "TABLE" | "ALTER" | "DROP" | "INDEX" | "JOIN" | "LEFT" | "RIGHT" | "INNER"
                    | "OUTER" | "ON" | "GROUP" | "BY" | "ORDER" | "ASC" | "DESC" | "LIMIT" | "OFFSET" | "AND"
                    | "OR" | "NOT" | "AS" | "DISTINCT" | "HAVING" | "UNION" | "PRIMARY" | "KEY" | "FOREIGN"
                    | "REFERENCES" | "EXISTS" | "CASE" | "WHEN" | "THEN" | "ELSE" | "END" | "IS" | "IN" | "LIKE"
                    | "BEGIN" | "COMMIT" | "ROLLBACK"
            )
        }
        Lang::Go => matches!(
            word,
            "package" | "import" | "func" | "var" | "const" | "type" | "struct" | "interface" | "map" | "chan"
                | "go" | "defer" | "select" | "case" | "default" | "switch" | "if" | "else" | "for" | "range"
                | "return" | "break" | "continue" | "fallthrough" | "make" | "len"
        ),
        Lang::C => matches!(
            word,
            "int" | "char" | "float" | "double" | "void" | "long" | "short" | "unsigned" | "signed" | "const"
                | "static" | "extern" | "struct" | "union" | "enum" | "typedef" | "sizeof" | "if" | "else" | "for"
                | "while" | "do" | "switch" | "case" | "default" | "break" | "continue" | "return" | "class"
                | "public" | "private" | "protected" | "virtual" | "template" | "typename" | "namespace" | "using"
                | "auto" | "new" | "delete" | "bool"
        ),
        Lang::Java => matches!(
            word,
            "class" | "interface" | "enum" | "extends" | "implements" | "public" | "private" | "protected"
                | "static" | "final" | "abstract" | "void" | "return" | "if" | "else" | "for" | "while" | "do"
                | "switch" | "case" | "break" | "continue" | "try" | "catch" | "finally" | "throw" | "throws"
                | "new" | "this" | "super" | "import" | "package" | "fun" | "val" | "var" | "func" | "let"
                | "guard" | "override" | "when" | "data" | "object" | "struct"
        ),
        Lang::Css => matches!(
            word,
            "important" | "media" | "keyframes" | "from" | "to" | "auto" | "none" | "block" | "flex" | "grid"
        ),
        Lang::Json | Lang::Yaml | Lang::Toml | Lang::Html => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeName;

    #[test]
    fn preserves_every_byte_and_highlights_tokens() {
        let p = ThemeName::Gruvbox.palette(true);
        let font = FontId::monospace(13.0);

        let rust = "// comentario con acento ó\n#[derive(Debug)]\npub fn hola() -> Result<i32, String> {\n    let x = \"texto ñ\";\n    Ok(42)\n}";
        let job = highlight_code(rust, "rust", font.clone(), &p);
        assert_eq!(job.text, rust);
        assert!(job.sections.iter().any(|s| s.format.color == p.red)); // pub, fn, let
        assert!(job.sections.iter().any(|s| s.format.color == p.green)); // string
        assert!(job.sections.iter().any(|s| s.format.color == p.purple)); // 42
        assert!(job.sections.iter().any(|s| s.format.color == p.faint)); // comment
        assert!(job.sections.iter().any(|s| s.format.color == p.aqua)); // #[derive(Debug)]

        let json = "{\n  \"name\": \"scrap\",\n  \"count\": 3,\n  \"ok\": true\n}";
        let job = highlight_code(json, "json", font.clone(), &p);
        assert_eq!(job.text, json);
        assert!(job.sections.iter().any(|s| s.format.color == p.blue)); // "name"
        assert!(job.sections.iter().any(|s| s.format.color == p.green)); // "scrap"

        let sql = "-- consulta\nSELECT id FROM notas WHERE activo = true LIMIT 10;";
        let job = highlight_code(sql, "sql", font.clone(), &p);
        assert_eq!(job.text, sql);
        assert!(job.sections.iter().any(|s| s.format.color == p.red));

        let unknown = "plain text ñ";
        let job = highlight_code(unknown, "plaintext", font, &p);
        assert_eq!(job.text, unknown);
        assert_eq!(job.sections.len(), 1);
    }

    #[test]
    fn coalesces_adjacent_sections_with_same_format() {
        let p = ThemeName::Gruvbox.palette(true);
        let font = FontId::monospace(13.0);
        let code = "a + b - c * d / e = f;\n// line with   spaces   and :: punctuation\n";
        let job = highlight_code(code, "rust", font, &p);
        assert_eq!(job.text, code);
        // Plain spans separated by operators/whitespace should merge into single sections.
        assert!(job.sections.len() <= 3, "expected coalesced sections, got {}", job.sections.len());
    }
}
