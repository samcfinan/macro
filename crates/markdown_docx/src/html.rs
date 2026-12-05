//! The little raw HTML Markdown exports carry. Not a sanitizer: markup is only
//! ever dropped, and what is left is written as Word text.

use crate::macro_tags;
use nom::{
    IResult, Parser,
    bytes::complete::{tag, take_until},
    character::complete::{alphanumeric1, char},
    combinator::{opt, recognize},
    sequence::preceded,
};

/// A tag's lowercase name and whether it is a closing tag.
pub fn tag_name(tag: &str) -> Option<(String, bool)> {
    let parsed: IResult<&str, (Option<char>, &str)> =
        (preceded(char('<'), opt(char('/'))), alphanumeric1).parse(tag);
    let (_, (closing, name)) = parsed.ok()?;
    Some((name.to_ascii_lowercase(), closing.is_some()))
}

/// The visible text of an HTML block, split where block elements end. A
/// Macro tag shows its label, never its JSON.
pub fn text_lines(html: &str) -> Vec<String> {
    let mut text = String::new();
    let mut rest = html;
    while let Ok((after, (before, tag))) = text_then_tag(rest) {
        text.push_str(before);
        let at_tag = rest.get(before.len()..).unwrap_or_default();
        if let Some(macro_tag) = macro_tags::parse(at_tag, "")
            && let Some(remaining) = at_tag.get(macro_tag.length..)
        {
            text.push_str(&macro_tag.label());
            rest = remaining;
            continue;
        }
        match tag_name(tag).as_ref().map(|(name, _)| name.as_str()) {
            Some("br" | "p" | "div" | "li" | "tr" | "summary" | "details" | "blockquote") => {
                text.push('\n')
            }
            Some("td" | "th") => text.push(' '),
            _ => {}
        }
        rest = after;
    }
    text.push_str(rest);
    text.lines()
        .map(|line| decode(line.trim()))
        .filter(|line| !line.is_empty())
        .collect()
}

/// The text before the next tag, and that tag with its brackets.
fn text_then_tag(input: &str) -> IResult<&str, (&str, &str)> {
    (take_until("<"), recognize((take_until(">"), tag(">")))).parse(input)
}

fn decode(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}
