//! A bounded flat-model Antimony codec. Unsupported syntax fails, never disappears.
mod parser;
mod writer;
pub use parser::read;
pub(crate) use writer::effective_law;
pub use writer::write;

#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub text: String,
    pub offset: usize,
    pub quoted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    pub message: String,
}
impl Error {
    pub(crate) fn at(source: &str, offset: usize, message: impl Into<String>) -> Self {
        let before = &source[..offset.min(source.len())];
        Self {
            line: before.bytes().filter(|b| *b == b'\n').count() + 1,
            column: before.rsplit('\n').next().unwrap_or("").chars().count() + 1,
            message: message.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}
impl std::error::Error for Error {}

pub(crate) fn lex(source: &str) -> Result<Vec<Token>, Error> {
    if source.len() > 1_048_576 {
        return Err(Error::at(source, 0, "Antimony input exceeds 1 MiB."));
    }
    let bytes = source.as_bytes();
    let mut pos = 0;
    let mut tokens = Vec::new();
    while pos < bytes.len() {
        let start = pos;
        if matches!(bytes[pos], b' ' | b'\t' | b'\r') {
            pos += 1;
            continue;
        }
        if bytes[pos] == b'#' || source[pos..].starts_with("//") {
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if source[pos..].starts_with("/*") {
            let end = source[pos + 2..]
                .find("*/")
                .ok_or_else(|| Error::at(source, pos, "Unterminated comment."))?;
            // A comment is whitespace, including any statement-separating newlines.
            if source[pos..pos + end + 4].contains('\n') {
                tokens.push(Token {
                    text: "\n".into(),
                    offset: pos,
                    quoted: false,
                });
            }
            pos += end + 4;
            continue;
        }
        if source[pos..].starts_with("```") {
            let end = source[pos + 3..]
                .find("```")
                .ok_or_else(|| Error::at(source, pos, "Unterminated notes block."))?;
            tokens.push(Token {
                text: source[pos + 3..pos + 3 + end].into(),
                offset: pos,
                quoted: true,
            });
            pos += end + 6;
        } else if bytes[pos] == b'"' {
            pos += 1;
            let mut escaped = false;
            while pos < bytes.len() {
                let c = bytes[pos];
                pos += 1;
                if c == b'"' && !escaped {
                    break;
                }
                escaped = c == b'\\' && !escaped;
            }
            let raw = &source[start + 1..pos];
            if !raw.ends_with('"') || escaped || raw[..raw.len() - 1].contains(['\n', '\r']) {
                return Err(Error::at(
                    source,
                    start,
                    "Invalid/unterminated quoted string; use triple backticks for multiline text.",
                ));
            }
            let mut value = String::new();
            let mut chars = raw[..raw.len() - 1].chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    value.push(
                        chars
                            .next()
                            .ok_or_else(|| Error::at(source, start, "Unterminated escape."))?,
                    );
                } else {
                    value.push(c);
                }
            }
            tokens.push(Token {
                text: value,
                offset: start,
                quoted: true,
            });
        } else if bytes[pos].is_ascii_alphabetic() || bytes[pos] == b'_' {
            pos += 1;
            while pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'_') {
                pos += 1;
            }
            tokens.push(Token {
                text: source[start..pos].into(),
                offset: start,
                quoted: false,
            });
        } else if bytes[pos].is_ascii_digit()
            || (bytes[pos] == b'.' && bytes.get(pos + 1).is_some_and(u8::is_ascii_digit))
        {
            pos += 1;
            while pos < bytes.len() && (bytes[pos].is_ascii_digit() || bytes[pos] == b'.') {
                pos += 1;
            }
            if matches!(bytes.get(pos), Some(b'e' | b'E')) {
                pos += 1;
                if matches!(bytes.get(pos), Some(b'+' | b'-')) {
                    pos += 1;
                }
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            tokens.push(Token {
                text: source[start..pos].into(),
                offset: start,
                quoted: false,
            });
        } else {
            let matched = ["<->", "->", "=>", ":=", ">=", "<=", "==", "!=", "&&", "||"]
                .into_iter()
                .find(|s| source[pos..].starts_with(s));
            let text = if let Some(s) = matched {
                pos += s.len();
                s
            } else {
                if !bytes[pos].is_ascii() {
                    return Err(Error::at(
                        source,
                        pos,
                        "Non-ASCII text is only supported inside quoted metadata.",
                    ));
                }
                pos += 1;
                &source[start..pos]
            };
            tokens.push(Token {
                text: text.into(),
                offset: start,
                quoted: false,
            });
        }
        if tokens.len() > 100_000 {
            return Err(Error::at(source, start, "Antimony token limit exceeded."));
        }
    }
    Ok(tokens)
}
