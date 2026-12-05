//! Macro's own `<m-name>{json}</m-name>` tags. The `external` export still
//! carries some (document mentions among them); their JSON must never be
//! written into the document as text.

use nom::{
    IResult, Parser,
    bytes::complete::{tag, take_until, take_while1},
    character::complete::not_line_ending,
    sequence::delimited,
};

/// One tag found at the start of a slice of the source.
pub struct MacroTag {
    pub name: String,
    /// Bytes of source the whole tag covers.
    pub length: usize,
    /// Label and URL, for tags that point at a Macro document.
    pub link: Option<(String, String)>,
}

impl MacroTag {
    /// The text a tag shows when it cannot be a link.
    pub fn label(&self) -> String {
        match &self.link {
            Some((label, _)) => label.clone(),
            None => format!("[unsupported: {}]", self.name),
        }
    }
}

/// The tag at the start of `source`, with document links under `app_origin`.
/// The export writes each tag on one line, so the closing tag is looked for
/// only on the line the tag opens on.
pub fn parse(source: &str, app_origin: &str) -> Option<MacroTag> {
    let (rest, name) = opening(source).ok()?;
    let (_, line) = not_line_ending::<&str, nom::error::Error<&str>>(rest).ok()?;
    let close = format!("</m-{name}>");
    let (after, payload) = body(line, &close).ok()?;
    let length = source.len() - rest.len() + line.len() - after.len();
    let link = matches!(name, "document-mention" | "document-card")
        .then(|| document_link(payload, app_origin))
        .flatten();
    Some(MacroTag {
        name: name.to_string(),
        length,
        link,
    })
}

/// `<m-name>`, giving the name.
fn opening(input: &str) -> IResult<&str, &str> {
    let name = take_while1(|c: char| c.is_ascii_lowercase() || c == '-');
    delimited(tag("<m-"), name, tag(">")).parse(input)
}

/// The payload up to `close`, consuming the closing tag too.
fn body<'a>(input: &'a str, close: &str) -> IResult<&'a str, &'a str> {
    let (rest, payload) = take_until(close).parse(input)?;
    let (rest, _) = tag(close).parse(rest)?;
    Ok((rest, payload))
}

/// The label and page URL of a mentioned document, built as the editor's
/// external export builds them (`E_DOCUMENT_MENTION` in lexical-core).
fn document_link(payload: &str, app_origin: &str) -> Option<(String, String)> {
    let value: serde_json::Value = serde_json::from_str(payload).ok()?;
    let field = |key: &str| value.get(key)?.as_str().filter(|text| !text.is_empty());
    let plain = |text: &&str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };

    let id = field("documentId").filter(plain)?;
    let block = field("blockName").filter(plain)?;
    let path = match block {
        "routine" | "automation" => "routines",
        other => other,
    };
    let label = field("documentName")?.to_string();
    Some((label, format!("{app_origin}/app/{path}/{id}")))
}
