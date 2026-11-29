/// The text of an HTML fragment: tags removed, the usual entities decoded, runs of white space made one space.
///
/// It is for snippets a search engine marks up (`<b>match</b>`), not a parser: a `<` that opens no tag is kept.
#[must_use]
pub fn strip_html(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut rest = fragment;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let starts_tag = after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match (starts_tag, after.find('>')) {
            (true, Some(close)) => {
                out.push(' ');
                rest = &after[close + 1..];
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let decoded = decode_entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&i| i <= 8) {
            let name = &after[..semi];
            let decoded = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" | "#x27" => Some('\''),
                "nbsp" => Some(' '),
                _ => name
                    .strip_prefix('#')
                    .and_then(|n| {
                        n.strip_prefix(['x', 'X']).map_or_else(
                            || n.parse::<u32>().ok(),
                            |h| u32::from_str_radix(h, 16).ok(),
                        )
                    })
                    .and_then(char::from_u32),
            };
            if let Some(c) = decoded {
                out.push(c);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::strip_html;

    #[test]
    fn tags_go_and_entities_decode() {
        assert_eq!(
            strip_html(
                "The <span class=\"searchmatch\">Rust</span> &amp; C&#39;s &quot;book&quot;"
            ),
            "The Rust & C's \"book\""
        );
        assert_eq!(strip_html("a<br/>b"), "a b");
    }

    #[test]
    fn a_lone_angle_bracket_and_an_unknown_entity_stay() {
        assert_eq!(strip_html("1 < 2 &foo; x"), "1 < 2 &foo; x");
        assert_eq!(strip_html("&#x41;&#66;"), "AB");
    }

    #[test]
    fn white_space_is_one_space() {
        assert_eq!(strip_html("  a \n\t b  "), "a b");
    }
}
