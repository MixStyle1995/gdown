use regex::Regex;
use std::sync::LazyLock;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid built-in pattern")
}

fn capture<'a>(pattern: &Regex, text: &'a str) -> Option<&'a str> {
    pattern
        .captures(text)
        .and_then(|found| found.get(1))
        .map(|group| group.as_str())
}

pub fn extract_file_id(url_or_id: &str) -> Option<String> {
    static PATTERNS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        [
            regex(r"/file/d/([a-zA-Z0-9_-]+)"),
            regex(r"[?&]id=([a-zA-Z0-9_-]+)"),
            regex(r"^([a-zA-Z0-9_-]{25,})$"),
        ]
    });
    PATTERNS
        .iter()
        .find_map(|pattern| capture(pattern, url_or_id))
        .map(str::to_owned)
}

fn unescape_html(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

pub(crate) fn input_value(html: &str, name: &str) -> String {
    let patterns = [
        format!(r#"<input[^>]+name="{name}"[^>]+value="([^"]+)""#),
        format!(r#"<input[^>]+value="([^"]+)"[^>]+name="{name}""#),
    ];
    patterns
        .iter()
        .find_map(|pattern| capture(&regex(pattern), html).map(unescape_html))
        .unwrap_or_default()
}

pub(crate) fn form_action(html: &str) -> String {
    static ACTION: LazyLock<Regex> = LazyLock::new(|| regex(r#"action="([^"]+)""#));
    capture(&ACTION, html)
        .map(unescape_html)
        .unwrap_or_default()
}

pub(crate) fn filename_from_html(html: &str) -> Option<String> {
    static PATTERNS: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [
            regex(r#"<a href="/open\?id=[^"]+">([^<]+)</a>"#),
            regex(r#"class="uc-name-size">\s*<a[^>]*>([^<]+)</a>"#),
        ]
    });
    PATTERNS
        .iter()
        .find_map(|pattern| capture(pattern, html))
        .map(unescape_html)
}

fn percent_decode(text: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        let hex = text
            .get(index + 1..index + 3)
            .filter(|_| text[index] == b'%')
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match hex {
            Some(byte) => {
                decoded.push(byte);
                index += 3;
            }
            None => {
                decoded.push(text[index]);
                index += 1;
            }
        }
    }
    decoded
}

pub(crate) fn filename_from_disposition(header: &[u8]) -> Option<String> {
    static ENCODED: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)filename\*=UTF-8''([^;\r\n]+)"));
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| regex(r#"filename="([^"]+)""#));

    let text = String::from_utf8_lossy(header);
    if let Some(encoded) = capture(&ENCODED, &text) {
        return Some(String::from_utf8_lossy(&percent_decode(encoded.as_bytes())).into_owned());
    }
    capture(&QUOTED, &text).map(str::to_owned)
}

pub(crate) fn sanitize_filename(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return None;
    }

    let stem = cleaned.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));

    Some(if reserved {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    })
}
