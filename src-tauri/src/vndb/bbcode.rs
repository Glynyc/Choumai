//! VNDB BBCode → safe HTML.
//!
//! Everything is escaped; the only markup emitted is the fixed set below, so
//! descriptions can go straight into `{@html}`. Links are limited to http(s)
//! (VNDB-relative ones like `/v17` become `https://vndb.org/v17`) and are marked
//! `data-ext` so the frontend opens them in the system browser.
//!
//! Supported: [b] [i] [u] [s] [url=…]…[/url] [spoiler] [quote] [code] [raw]

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' => out.push_str("<br>"),
            '\r' => {}
            c => out.push(c),
        }
    }
}

/// Only http(s) and VNDB-relative links; anything else (javascript:, data:, …) is dropped.
fn safe_url(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.starts_with('/') && !u.starts_with("//") {
        return Some(format!("https://vndb.org{u}"));
    }
    let lower = u.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")).then(|| u.to_string())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tag {
    B,
    I,
    U,
    S,
    Url(bool), // true if a real <a> was opened
    Spoiler,
    Quote,
    Code,
}

impl Tag {
    fn name(self) -> &'static str {
        match self {
            Tag::B => "b",
            Tag::I => "i",
            Tag::U => "u",
            Tag::S => "s",
            Tag::Url(_) => "url",
            Tag::Spoiler => "spoiler",
            Tag::Quote => "quote",
            Tag::Code => "code",
        }
    }
    fn close_html(self) -> &'static str {
        match self {
            Tag::B => "</strong>",
            Tag::I => "</em>",
            Tag::U => "</u>",
            Tag::S => "</s>",
            Tag::Url(true) => "</a>",
            Tag::Url(false) => "",
            Tag::Spoiler => "</span>",
            Tag::Quote => "</blockquote>",
            Tag::Code => "</code>",
        }
    }
}

pub fn to_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + 32);
    let mut stack: Vec<Tag> = vec![];
    let mut rest = src;

    while !rest.is_empty() {
        let Some(open) = rest.find('[') else {
            escape(rest, &mut out);
            break;
        };
        escape(&rest[..open], &mut out);
        rest = &rest[open..];
        let Some(close) = rest.find(']') else {
            escape(rest, &mut out);
            break;
        };
        let inner = &rest[1..close];
        let after = &rest[close + 1..];

        // [raw]…[/raw]: verbatim (escaped) text, no tag processing.
        if inner.eq_ignore_ascii_case("raw") {
            let end = find_ci(after, "[/raw]");
            escape(&after[..end.unwrap_or(after.len())], &mut out);
            rest = end.map(|e| &after[e + 6..]).unwrap_or("");
            continue;
        }

        if let Some(name) = inner.strip_prefix('/') {
            // Closing tag: only if it matches something open; close anything nested inside it.
            if let Some(pos) = stack.iter().rposition(|t| t.name().eq_ignore_ascii_case(name)) {
                while stack.len() > pos {
                    out.push_str(stack.pop().unwrap().close_html());
                }
                rest = after;
                continue;
            }
        } else if let Some(tag) = open_tag(inner, &mut out) {
            stack.push(tag);
            rest = after;
            continue;
        }
        // Not a tag we know: keep the bracket as text.
        out.push('[');
        rest = &rest[1..];
    }
    while let Some(t) = stack.pop() {
        out.push_str(t.close_html());
    }
    out
}

/// Emits the opening HTML for a known tag.
fn open_tag(inner: &str, out: &mut String) -> Option<Tag> {
    let (name, arg) = match inner.split_once('=') {
        Some((n, a)) => (n, Some(a)),
        None => (inner, None),
    };
    let tag = match (name.to_ascii_lowercase().as_str(), arg) {
        ("b", None) => Tag::B,
        ("i", None) => Tag::I,
        ("u", None) => Tag::U,
        ("s", None) => Tag::S,
        ("spoiler", None) => Tag::Spoiler,
        ("quote", None) => Tag::Quote,
        ("code", None) => Tag::Code,
        ("url", Some(a)) => {
            return Some(match safe_url(a) {
                Some(u) => {
                    out.push_str("<a data-ext href=\"");
                    escape(&u, out);
                    out.push_str("\">");
                    Tag::Url(true)
                }
                None => Tag::Url(false),
            })
        }
        _ => return None,
    };
    out.push_str(match tag {
        Tag::B => "<strong>",
        Tag::I => "<em>",
        Tag::U => "<u>",
        Tag::S => "<s>",
        Tag::Spoiler => "<span class=\"spoiler\">",
        Tag::Quote => "<blockquote>",
        Tag::Code => "<code>",
        Tag::Url(_) => unreachable!(),
    });
    Some(tag)
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.to_ascii_lowercase().find(needle)
}

#[cfg(test)]
mod tests {
    use super::to_html;

    #[test]
    fn formats_known_tags() {
        assert_eq!(to_html("[b]Bold[/b] and [i]it[/i]"), "<strong>Bold</strong> and <em>it</em>");
        assert_eq!(to_html("a\nb"), "a<br>b");
        assert_eq!(to_html("[spoiler]x[/spoiler]"), "<span class=\"spoiler\">x</span>");
        assert_eq!(
            to_html("[url=/c123]Hana[/url]"),
            "<a data-ext href=\"https://vndb.org/c123\">Hana</a>"
        );
    }

    #[test]
    fn escapes_html_and_drops_unsafe_links() {
        assert_eq!(to_html("<script>alert(1)</script>"), "&lt;script&gt;alert(1)&lt;/script&gt;");
        assert_eq!(to_html("[url=javascript:alert(1)]x[/url]"), "x");
        assert_eq!(to_html("[url=//evil.example]x[/url]"), "x");
        assert_eq!(
            to_html("[url=https://a.example/?q=\"><img>]x[/url]"),
            "<a data-ext href=\"https://a.example/?q=&quot;&gt;&lt;img&gt;\">x</a>"
        );
    }

    #[test]
    fn unknown_unbalanced_and_raw() {
        assert_eq!(to_html("[From the back cover]"), "[From the back cover]");
        assert_eq!(to_html("[b]open"), "<strong>open</strong>");
        assert_eq!(to_html("stray [/b] close"), "stray [/b] close");
        assert_eq!(to_html("[b][i]x[/b]"), "<strong><em>x</em></strong>");
        assert_eq!(to_html("[raw][b]<x>[/raw][b]y[/b]"), "[b]&lt;x&gt;<strong>y</strong>");
        assert_eq!(to_html("a [ b"), "a [ b");
    }
}
