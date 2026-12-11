//! HTML read as text: tags dropped, blocks on their own lines, links as `text (address)`. No script runs and nothing is
//! fetched: it is a reader of markup, never an engine.

use url::Url;

/// Tags whose content is not the page's words.
const SKIPPED: [&str; 6] = ["script", "style", "noscript", "template", "svg", "iframe"];

/// Tags that start a new line.
const BLOCKS: [&str; 33] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "main",
    "aside",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "tr",
    "table",
    "pre",
    "blockquote",
    "hr",
    "form",
    "figure",
    "figcaption",
    "dt",
    "dd",
    "dl",
    "details",
    "summary",
    "br",
    "body",
];

/// The text a reader would read, built with whitespace collapsed and blocks on their own lines.
struct Out {
    text: String,
    /// The most bytes of text to build: the reader stops there, so a page cannot make the text bigger than this plus one link.
    cap: usize,
    /// The cap was reached: what is left of the page was not read.
    full: bool,
    /// A space is owed before the next word.
    space: bool,
    /// Newlines owed before the next word (0, 1 or 2).
    lines: u8,
}

impl Out {
    fn word(&mut self, word: &str) {
        if word.is_empty() {
            return;
        }
        if self.text.len() >= self.cap {
            self.full = true;
            return;
        }
        if !self.text.is_empty() {
            if self.lines > 0 {
                for _ in 0..self.lines {
                    self.text.push('\n');
                }
            } else if self.space {
                self.text.push(' ');
            }
        }
        self.lines = 0;
        self.space = false;
        self.text.push_str(word);
    }

    fn chars(&mut self, raw: &str) {
        let mut word = String::new();
        for c in raw.chars() {
            if c.is_whitespace() {
                self.word(&word);
                word.clear();
                self.space = true;
            } else {
                word.push(c);
            }
        }
        self.word(&word);
    }

    fn block(&mut self, lines: u8) {
        self.lines = self.lines.max(lines);
    }
}

/// The title and the readable text of `html`, with links as `text (address)` resolved against
/// `base`.
pub(crate) fn html_to_text(
    html: &str,
    base: &Url,
    cap: usize,
    max_links: usize,
) -> (Option<String>, String, bool) {
    let lower = html.to_ascii_lowercase();
    let mut out = Out {
        text: String::new(),
        cap,
        full: false,
        space: false,
        lines: 0,
    };
    let mut links = 0;
    let mut title: Option<String> = None;
    // The address of the link being read, and how much text there was when it opened.
    let mut link: Option<(String, usize)> = None;
    let mut at = 0;
    while at < html.len() && !out.full {
        let Some(open) = html[at..].find('<').map(|n| n + at) else {
            out.chars(&decode_entities(&html[at..]));
            break;
        };
        out.chars(&decode_entities(&html[at..open]));
        let rest = &html[open..];
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(html.len(), |n| open + n + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            at = rest.find('>').map_or(html.len(), |n| open + n + 1);
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = open + if closing { 2 } else { 1 };
        let name: String = lower[name_start..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if name.is_empty() {
            // A "<" that is not a tag: it is a letter of the text.
            out.chars("<");
            at = open + 1;
            continue;
        }
        let end = tag_end(html, open);
        let tag = &html[open..end];
        at = end;
        if closing {
            if name == "a"
                && let Some((href, from)) = link.take()
                && out.text.len() > from
                && links < max_links
            {
                links += 1;
                out.space = true;
                out.chars(&format!("({href})"));
            }
            if BLOCKS.contains(&name.as_str()) {
                out.block(if name.starts_with('h') || name == "p" {
                    2
                } else {
                    1
                });
            }
            continue;
        }
        if name == "title" {
            let stop = lower[at..].find("</title").map_or(html.len(), |n| at + n);
            let mut one = Out {
                text: String::new(),
                cap: 400,
                full: false,
                space: false,
                lines: 0,
            };
            one.chars(&decode_entities(&html[at..stop]));
            if title.is_none() && !one.text.is_empty() {
                title = Some(one.text.chars().take(200).collect());
            }
            at = stop;
            continue;
        }
        if SKIPPED.contains(&name.as_str()) && !tag.ends_with("/>") {
            let needle = format!("</{name}");
            at = lower[at..].find(&needle).map_or(html.len(), |n| {
                let from = at + n;
                tag_end(html, from)
            });
            continue;
        }
        if name == "a" {
            link = attribute(tag, "href")
                .and_then(|href| base.join(decode_entities(&href).trim()).ok())
                .filter(|url| matches!(url.scheme(), "http" | "https"))
                .map(|mut url| {
                    url.set_fragment(None);
                    (url.to_string(), out.text.len())
                });
        }
        if name == "li" {
            out.block(1);
            out.word("-");
            out.space = true;
        } else if BLOCKS.contains(&name.as_str()) {
            out.block(if name.starts_with('h') || name == "p" {
                2
            } else {
                1
            });
        }
    }
    (title, out.text, out.full)
}

/// The index after the `>` that closes the tag at `open`, skipping quoted values.
fn tag_end(html: &str, open: usize) -> usize {
    let mut quote: Option<char> = None;
    for (i, c) in html[open..].char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return open + i + 1,
            _ => {}
        }
    }
    html.len()
}

/// The value of `name` in `tag`, when it has one.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let start = from + found;
        from = start + name.len();
        let before_ok = lower[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let after = tag[from..].trim_start();
        if !before_ok || !after.starts_with('=') {
            continue;
        }
        let value = after[1..].trim_start();
        return Some(match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split(q).next()?.to_owned(),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()?
                .to_owned(),
        });
    }
    None
}

/// `text` with the character references it holds read: the common named ones and every number.
pub(crate) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|n| *n <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let read = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "mdash" => Some('\u{2014}'),
            "ndash" => Some('\u{2013}'),
            "hellip" => Some('\u{2026}'),
            "copy" => Some('\u{a9}'),
            "reg" => Some('\u{ae}'),
            "rsquo" => Some('\u{2019}'),
            "lsquo" => Some('\u{2018}'),
            "rdquo" => Some('\u{201d}'),
            "ldquo" => Some('\u{201c}'),
            "laquo" => Some('\u{ab}'),
            "raquo" => Some('\u{bb}'),
            "euro" => Some('\u{20ac}'),
            "middot" => Some('\u{b7}'),
            "bull" => Some('\u{2022}'),
            _ => name.strip_prefix('#').and_then(|number| {
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code).filter(|c| *c != '\0')
            }),
        };
        if let Some(c) = read {
            out.push(c);
            rest = &rest[semi + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}
