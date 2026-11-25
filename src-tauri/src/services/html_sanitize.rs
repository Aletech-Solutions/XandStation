//! Tiny purpose-built HTML sanitizer for provider descriptions.
//!
//! Steam's `about_the_game` field returns HTML with embedded images/GIFs and
//! formatting that we want to render directly in the details page. The
//! content comes from a trusted vendor but we still strip out anything that
//! could execute or escape the webview (scripts, iframes, inline styles, on*
//! handlers, javascript: URLs).
//!
//! This is intentionally regex-free and DOM-free: a single linear pass over
//! the input that lowercases tag/attribute names while filtering against
//! allowlists. It's not a fully spec-compliant sanitizer, but it's enough
//! for our use case and has no extra dependencies.

const ALLOWED_TAGS: &[&str] = &[
    "p", "br", "hr", "div", "span", "section", "article",
    "h1", "h2", "h3", "h4", "h5", "h6",
    "b", "strong", "i", "em", "u", "s", "small", "sub", "sup", "code", "pre",
    "ul", "ol", "li",
    "blockquote", "q",
    "a", "img",
    "table", "thead", "tbody", "tr", "td", "th",
];

const VOID_TAGS: &[&str] = &["br", "hr", "img"];

const ALLOWED_ATTRS_GLOBAL: &[&str] = &["title", "lang", "dir"];
const ALLOWED_ATTRS_A: &[&str] = &["href", "target", "rel"];
const ALLOWED_ATTRS_IMG: &[&str] = &["src", "alt", "width", "height"];

/// Sanitize an HTML fragment from an external metadata provider.
/// Returns a string safe to render via `dangerouslySetInnerHTML`.
pub fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let c = bytes[i] as char;

        if c == '<' {
            // Comment: <!-- ... -->
            if bytes[i..].starts_with(b"<!--") {
                if let Some(end) = find_subslice(&bytes[i + 4..], b"-->") {
                    i += 4 + end + 3;
                } else {
                    i = bytes.len();
                }
                continue;
            }

            // Find end of tag
            let tag_end = match find_subslice(&bytes[i..], b">") {
                Some(end) => i + end,
                None => {
                    out.push_str(&escape_text(&input[i..]));
                    break;
                }
            };

            let raw_tag = &input[i..=tag_end];
            i = tag_end + 1;

            let parsed = match parse_tag(raw_tag) {
                Some(p) => p,
                None => continue, // malformed → drop
            };

            // Strip element content for dangerous tags entirely (script/style/iframe).
            // We intentionally do not include them in ALLOWED_TAGS, but we
            // also don't want their inner text leaking out.
            let danger = matches!(
                parsed.name.as_str(),
                "script" | "style" | "iframe" | "object" | "embed" | "noscript"
            );
            if danger {
                if !parsed.is_closing && !parsed.is_self_closing {
                    let close_marker = format!("</{}", parsed.name);
                    if let Some(close_idx) =
                        find_subslice_ci(&bytes[i..], close_marker.as_bytes())
                    {
                        // skip until end of corresponding closing tag
                        if let Some(close_end) =
                            find_subslice(&bytes[i + close_idx..], b">")
                        {
                            i += close_idx + close_end + 1;
                        }
                    }
                }
                continue;
            }

            if !ALLOWED_TAGS.contains(&parsed.name.as_str()) {
                continue;
            }

            if parsed.is_closing {
                out.push_str("</");
                out.push_str(&parsed.name);
                out.push('>');
                continue;
            }

            // Build the cleaned opening tag
            out.push('<');
            out.push_str(&parsed.name);
            for (key, value) in &parsed.attrs {
                if !is_attr_allowed(&parsed.name, key) {
                    continue;
                }
                if !is_value_safe(key, value) {
                    continue;
                }
                out.push(' ');
                out.push_str(key);
                out.push('=');
                out.push('"');
                out.push_str(&escape_attr(value));
                out.push('"');
            }
            // Force safe defaults on outbound links
            if parsed.name == "a" {
                if !parsed.attrs.iter().any(|(k, _)| k == "rel") {
                    out.push_str(r#" rel="noopener noreferrer""#);
                }
                if !parsed.attrs.iter().any(|(k, _)| k == "target") {
                    out.push_str(r#" target="_blank""#);
                }
            }

            if parsed.is_self_closing || VOID_TAGS.contains(&parsed.name.as_str()) {
                out.push_str(" />");
            } else {
                out.push('>');
            }
        } else {
            // Plain text run: emit until the next '<'
            let next = bytes[i..]
                .iter()
                .position(|b| *b == b'<')
                .map(|n| i + n)
                .unwrap_or(bytes.len());
            out.push_str(&escape_text(&input[i..next]));
            i = next;
        }
    }

    out
}

struct ParsedTag {
    name: String,
    is_closing: bool,
    is_self_closing: bool,
    attrs: Vec<(String, String)>,
}

fn parse_tag(raw: &str) -> Option<ParsedTag> {
    let inner = raw.trim_start_matches('<').trim_end_matches('>').trim();
    if inner.is_empty() {
        return None;
    }
    let (rest, is_closing) = if let Some(stripped) = inner.strip_prefix('/') {
        (stripped, true)
    } else {
        (inner, false)
    };

    // Self-closing detection: trailing slash like `<br/>` or `<img ... />`.
    let (rest, is_self_closing) = if let Some(stripped) = rest.strip_suffix('/') {
        (stripped.trim_end(), true)
    } else {
        (rest, false)
    };

    let mut chars = rest.char_indices();
    let mut name_end = rest.len();
    for (idx, ch) in chars.by_ref() {
        if ch.is_whitespace() {
            name_end = idx;
            break;
        }
    }
    let name = rest[..name_end].to_ascii_lowercase();
    if name.is_empty() || !name.chars().next().unwrap().is_ascii_alphabetic() {
        return None;
    }
    let attr_str = rest[name_end..].trim();
    let attrs = if attr_str.is_empty() {
        Vec::new()
    } else {
        parse_attrs(attr_str)
    };

    Some(ParsedTag {
        name,
        is_closing,
        is_self_closing,
        attrs,
    })
}

fn parse_attrs(input: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // skip whitespace
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }

        // attr name
        let start = i;
        while i < bytes.len()
            && !(bytes[i] as char).is_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let name = input[start..i].to_ascii_lowercase();
        if name.is_empty() {
            i += 1;
            continue;
        }

        // skip whitespace before '='
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && (bytes[i] as char).is_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                value = input[v_start..i].to_string();
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let v_start = i;
                while i < bytes.len()
                    && !(bytes[i] as char).is_whitespace()
                    && bytes[i] != b'>'
                {
                    i += 1;
                }
                value = input[v_start..i].to_string();
            }
        }
        out.push((name, value));
    }

    out
}

fn is_attr_allowed(tag: &str, attr: &str) -> bool {
    if attr.starts_with("on") {
        return false;
    }
    if attr == "style" {
        return false;
    }
    if ALLOWED_ATTRS_GLOBAL.contains(&attr) {
        return true;
    }
    match tag {
        "a" => ALLOWED_ATTRS_A.contains(&attr),
        "img" => ALLOWED_ATTRS_IMG.contains(&attr),
        _ => false,
    }
}

fn is_value_safe(attr: &str, value: &str) -> bool {
    if attr == "href" || attr == "src" {
        let lower = value.trim().to_ascii_lowercase();
        // Allow http/https/data:image/* and relative URLs. Block javascript:, vbscript:, data: with non-image types.
        if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
            return false;
        }
        if lower.starts_with("data:") && !lower.starts_with("data:image/") {
            return false;
        }
    }
    true
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn find_subslice_ci(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn keeps_basic_formatting() {
        let out = sanitize("<p>Hello <strong>world</strong></p>");
        assert!(out.contains("<p>"));
        assert!(out.contains("<strong>"));
        assert!(out.contains("Hello"));
    }

    #[test]
    fn strips_scripts_and_their_contents() {
        let out = sanitize("<p>safe</p><script>alert(1)</script><p>after</p>");
        assert!(!out.contains("alert"));
        assert!(!out.contains("<script"));
        assert!(out.contains("safe"));
        assert!(out.contains("after"));
    }

    #[test]
    fn strips_event_handlers_and_inline_style() {
        let out = sanitize(r#"<p onclick="hack()" style="color:red">x</p>"#);
        assert!(!out.contains("onclick"));
        assert!(!out.contains("style"));
        assert!(out.contains("<p"));
    }

    #[test]
    fn keeps_images_and_gifs_with_safe_urls() {
        let out = sanitize(r#"<img src="https://cdn.example.com/foo.gif" alt="anim">"#);
        assert!(out.contains(r#"src="https://cdn.example.com/foo.gif""#));
        assert!(out.contains(r#"alt="anim""#));
    }

    #[test]
    fn strips_javascript_urls() {
        let out = sanitize(r#"<a href="javascript:alert(1)">x</a>"#);
        assert!(!out.contains("javascript:"));
    }

    #[test]
    fn forces_safe_link_attributes() {
        let out = sanitize(r#"<a href="https://example.com">x</a>"#);
        assert!(out.contains(r#"rel="noopener noreferrer""#));
        assert!(out.contains(r#"target="_blank""#));
    }

    #[test]
    fn normalizes_void_tags() {
        let out = sanitize("a<br>b<br/>c<br />d");
        assert_eq!(out.matches("<br />").count(), 3);
    }
}
