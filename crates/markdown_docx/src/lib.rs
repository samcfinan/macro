//! Converts Markdown, as Macro's `external` export writes it, to a Word
//! (`.docx`) document.
//!
//! The converter does no I/O: the host resolves image destinations to bytes
//! (see [`image_destinations`]) and passes them in through [`DocxOptions`].
//! Images the host does not resolve stay as their alt text, linked when the
//! destination is a web address.

#![deny(missing_docs)]

mod html;
mod images;
mod macro_tags;
mod styles;

#[cfg(test)]
mod test;

use docx_rs::*;
use pulldown_cmark::{Alignment, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;
use std::io::Cursor;

use styles::*;

/// Resolves an image destination to its bytes. Returning `None` keeps the
/// image as its alt text (and link).
pub type ImageResolver<'a> = dyn Fn(&str) -> Option<Vec<u8>> + 'a;

/// What a conversion needs from its host besides the Markdown.
pub struct DocxOptions<'a> {
    /// The web app's origin (`https://macro.com`, no trailing slash): document
    /// mentions link to the document's page under it.
    pub app_origin: &'a str,
    /// Image bytes for the image destinations the host allows.
    pub images: &'a ImageResolver<'a>,
}

/// Why a document could not be written.
#[derive(Debug, thiserror::Error)]
pub enum DocxError {
    /// Packing the document's parts into the `.docx` ZIP failed.
    #[error("packing the document failed: {0}")]
    Internal(rootcause::Report),
}

/// Width between the page margins, in twips.
const TEXT_WIDTH: usize = 8_500;

const MARKDOWN_OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_MATH);

/// Every image destination in `markdown`, in document order and with
/// repeats, so a host can fetch the images before converting.
pub fn image_destinations(markdown: &str) -> Vec<String> {
    Parser::new_ext(markdown, MARKDOWN_OPTIONS)
        .filter_map(|event| match event {
            Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.into_string()),
            _ => None,
        })
        .collect()
}

/// Converts `markdown` to the bytes of a `.docx` file.
pub fn markdown_to_docx(markdown: &str, options: &DocxOptions<'_>) -> Result<Vec<u8>, DocxError> {
    let mut converter = Converter::new(options);
    // Source offset up to which a Macro tag has already been written.
    let mut consumed = 0;
    // For each open element, whether its start was handled. An end carries
    // the whole element's range, so it is matched to its start, not checked
    // against `consumed`: an element around a tag must still close.
    let mut opened: Vec<bool> = Vec::new();
    for (event, range) in Parser::new_ext(markdown, MARKDOWN_OPTIONS).into_offset_iter() {
        let hidden = range.start < consumed;
        match &event {
            Event::Start(_) => {
                opened.push(!hidden);
                if hidden {
                    continue;
                }
            }
            Event::End(_) => {
                if opened.pop() == Some(false) {
                    continue;
                }
            }
            _ if hidden => continue,
            _ => {}
        }
        if matches!(event, Event::InlineHtml(_))
            && let Some(tag) = macro_tags::parse(&markdown[range.start..], options.app_origin)
        {
            consumed = range.start + tag.length;
            converter.macro_tag(tag);
            continue;
        }
        converter.event(event);
    }
    converter.finish()
}

enum Inline {
    Run(Box<Run>),
    Link(Box<Hyperlink>),
}

enum Block {
    Paragraph(Box<Paragraph>),
    Table(Box<Table>),
}

#[derive(Default)]
struct Format {
    bold: usize,
    italic: usize,
    strike: usize,
    underline: usize,
    highlight: usize,
    superscript: usize,
}

struct List {
    numbering: usize,
}

struct Link {
    url: Option<String>,
    runs: Vec<Run>,
}

struct Image {
    url: String,
    alt: String,
}

struct TableState {
    alignments: Vec<Alignment>,
    rows: Vec<TableRow>,
    cells: Vec<TableCell>,
    header: bool,
}

struct Converter<'a> {
    options: &'a DocxOptions<'a>,
    /// PNG bytes embedded so far, against [`images::MAX_EMBEDDED_BYTES`].
    embedded_bytes: usize,
    /// Each image destination's picture and PNG size, once decoded.
    pictures: HashMap<String, Option<(Pic, usize)>>,
    blocks: Vec<Block>,
    inline: Vec<Inline>,
    format: Format,
    heading: Option<usize>,
    quote_depth: usize,
    lists: Vec<List>,
    ordered: Vec<(usize, usize, u64)>,
    /// The open list item has not emitted its numbered paragraph yet.
    marker_pending: bool,
    task: Option<bool>,
    link: Option<Link>,
    image: Option<Image>,
    code: Option<String>,
    html: Option<String>,
    table: Option<TableState>,
}

impl<'a> Converter<'a> {
    fn new(options: &'a DocxOptions<'a>) -> Self {
        Self {
            options,
            embedded_bytes: 0,
            pictures: HashMap::new(),
            blocks: Vec::new(),
            inline: Vec::new(),
            format: Format::default(),
            heading: None,
            quote_depth: 0,
            lists: Vec::new(),
            ordered: Vec::new(),
            marker_pending: false,
            task: None,
            link: None,
            image: None,
            code: None,
            html: None,
            table: None,
        }
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.push_str(&text);
                } else if let Some(image) = &mut self.image {
                    image.alt.push_str(&text);
                } else {
                    self.text(&text);
                }
            }
            Event::Code(text) => self.code_run(&text),
            // Word equations need OMML; the prototype keeps the LaTeX source.
            Event::InlineMath(tex) => self.code_run(&format!("${tex}$")),
            Event::DisplayMath(tex) => self.code_run(&format!("$${tex}$$")),
            // The external export writes a line break inside a block as a
            // bare newline.
            Event::SoftBreak => self.line_break(),
            Event::HardBreak => self.line_break(),
            Event::Rule => {
                self.flush();
                let rule = ParagraphBorder::new(ParagraphBorderPosition::Bottom)
                    .val(BorderType::Single)
                    .size(6)
                    .color("999999");
                let mut paragraph = Paragraph::new();
                // `set_border` alone would box the paragraph: start from no borders.
                paragraph.property = paragraph
                    .property
                    .set_borders(ParagraphBorders::with_empty().set(rule));
                self.blocks.push(Block::Paragraph(Box::new(paragraph)));
            }
            Event::TaskListMarker(done) => self.task = Some(done),
            Event::InlineHtml(tag) => self.inline_html(&tag),
            Event::Html(chunk) => match &mut self.html {
                Some(html) => html.push_str(&chunk),
                None => self.html_block(&chunk),
            },
            // Footnotes are not enabled.
            Event::FootnoteReference(_) => {}
        }
    }

    fn macro_tag(&mut self, tag: macro_tags::MacroTag) {
        match tag.link {
            Some((label, url)) if self.link.is_none() => {
                let run = add_text(self.styled().style(LINK), &label);
                let hyperlink = Hyperlink::new(url, HyperlinkType::External).add_run(run);
                self.inline.push(Inline::Link(Box::new(hyperlink)));
            }
            _ => self.text(&tag.label()),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => {
                self.flush();
                self.heading = Some(heading_number(level));
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote_depth += 1;
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.code = Some(String::new());
            }
            Tag::HtmlBlock => {
                self.flush();
                self.html = Some(String::new());
            }
            Tag::List(start) => {
                self.flush();
                let numbering = match start {
                    None => BULLET_LIST,
                    Some(start) => {
                        let id = FIRST_ORDERED_LIST + self.ordered.len();
                        let level = self.lists.len().min(MAX_LEVEL);
                        self.ordered.push((id, level, start));
                        id
                    }
                };
                self.lists.push(List { numbering });
            }
            Tag::Item => {
                self.flush();
                self.marker_pending = true;
                self.task = None;
            }
            Tag::Table(alignments) => {
                self.flush();
                self.table = Some(TableState {
                    alignments,
                    rows: Vec::new(),
                    cells: Vec::new(),
                    header: false,
                });
            }
            Tag::TableHead => {
                if let Some(table) = &mut self.table {
                    table.header = true;
                }
                self.format.bold += 1;
            }
            Tag::Emphasis => self.format.italic += 1,
            Tag::Strong => self.format.bold += 1,
            Tag::Strikethrough => self.format.strike += 1,
            Tag::Link { dest_url, .. } => {
                let url = is_external(&dest_url).then(|| dest_url.to_string());
                self.link = Some(Link {
                    url,
                    runs: Vec::new(),
                });
            }
            Tag::Image { dest_url, .. } => {
                self.image = Some(Image {
                    url: dest_url.to_string(),
                    alt: String::new(),
                });
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(_) => {
                self.flush();
                self.heading = None;
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::CodeBlock => self.end_code_block(),
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    self.html_block(&html);
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                // An empty item still shows its bullet or number.
                if self.marker_pending {
                    self.push_paragraph(Vec::new());
                }
            }
            TagEnd::TableCell => self.end_cell(),
            TagEnd::TableHead => {
                self.format.bold = self.format.bold.saturating_sub(1);
                self.end_row();
                if let Some(table) = &mut self.table {
                    table.header = false;
                }
            }
            TagEnd::TableRow => self.end_row(),
            TagEnd::Table => self.end_table(),
            TagEnd::Emphasis => self.format.italic = self.format.italic.saturating_sub(1),
            TagEnd::Strong => self.format.bold = self.format.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.format.strike = self.format.strike.saturating_sub(1),
            TagEnd::Link => self.end_link(),
            TagEnd::Image => self.end_image(),
            _ => {}
        }
    }

    fn styled(&self) -> Run {
        let mut run = Run::new();
        if self.format.bold > 0 {
            run = run.bold();
        }
        if self.format.italic > 0 {
            run = run.italic();
        }
        if self.format.strike > 0 {
            run = run.strike();
        }
        if self.format.underline > 0 {
            run = run.underline("single");
        }
        if self.format.highlight > 0 {
            run = run.highlight("yellow");
        }
        if self.format.superscript > 0 {
            run.run_property = run.run_property.vert_align(VertAlignType::SuperScript);
        }
        if self.link.as_ref().is_some_and(|link| link.url.is_some()) {
            run = run.style(LINK);
        }
        run
    }

    fn push_run(&mut self, run: Run) {
        match &mut self.link {
            Some(link) => link.runs.push(run),
            None => self.inline.push(Inline::Run(Box::new(run))),
        }
    }

    fn text(&mut self, text: &str) {
        let run = add_text(self.styled(), text);
        self.push_run(run);
    }

    fn code_run(&mut self, text: &str) {
        if let Some(image) = &mut self.image {
            image.alt.push_str(text);
            return;
        }
        let run = add_text(self.styled().style(INLINE_CODE), text);
        self.push_run(run);
    }

    fn line_break(&mut self) {
        self.push_run(Run::new().add_break(BreakType::TextWrapping));
    }

    fn inline_html(&mut self, tag: &str) {
        let Some((name, closing)) = html::tag_name(tag) else {
            return;
        };
        let depth = match name.as_str() {
            "br" => return self.line_break(),
            "u" | "ins" => &mut self.format.underline,
            "mark" => &mut self.format.highlight,
            "sup" => &mut self.format.superscript,
            "b" | "strong" => &mut self.format.bold,
            "i" | "em" => &mut self.format.italic,
            "s" | "del" => &mut self.format.strike,
            _ => return,
        };
        *depth = if closing {
            depth.saturating_sub(1)
        } else {
            *depth + 1
        };
    }

    /// Raw HTML blocks keep their text, one paragraph a line; markup is dropped.
    fn html_block(&mut self, chunk: &str) {
        for line in html::text_lines(chunk) {
            self.text(&line);
            self.flush();
        }
    }

    fn end_link(&mut self) {
        let Some(link) = self.link.take() else { return };
        match link.url {
            Some(url) => {
                let hyperlink = link.runs.into_iter().fold(
                    Hyperlink::new(url, HyperlinkType::External),
                    Hyperlink::add_run,
                );
                self.inline.push(Inline::Link(Box::new(hyperlink)));
            }
            None => self
                .inline
                .extend(link.runs.into_iter().map(|run| Inline::Run(Box::new(run)))),
        }
    }

    fn end_image(&mut self) {
        let Some(image) = self.image.take() else {
            return;
        };
        let budget = images::MAX_EMBEDDED_BYTES.saturating_sub(self.embedded_bytes);
        if budget > 0 {
            // Each destination is decoded once however often it repeats.
            let resolve = self.options.images;
            let picture = self
                .pictures
                .entry(image.url.clone())
                .or_insert_with(|| {
                    resolve(&image.url).and_then(|bytes| {
                        images::picture(&bytes, TEXT_WIDTH, images::MAX_EMBEDDED_BYTES)
                    })
                })
                .as_ref()
                .filter(|(_, size)| *size <= budget)
                .cloned();
            if let Some((picture, size)) = picture {
                self.embedded_bytes += size;
                self.push_run(Run::new().add_image(picture));
                return;
            }
        }
        let label = if image.alt.is_empty() {
            "image"
        } else {
            &image.alt
        };
        let text = format!("[{label}]");
        if self.link.is_none() && is_external(&image.url) {
            let run = add_text(Run::new().style(LINK), &text);
            let hyperlink = Hyperlink::new(image.url, HyperlinkType::External).add_run(run);
            self.inline.push(Inline::Link(Box::new(hyperlink)));
        } else {
            self.text(&text);
        }
    }

    fn end_code_block(&mut self) {
        let Some(code) = self.code.take() else { return };
        let mut run = Run::new();
        for (index, line) in code
            .strip_suffix('\n')
            .unwrap_or(&code)
            .split('\n')
            .enumerate()
        {
            if index > 0 {
                run = run.add_break(BreakType::TextWrapping);
            }
            run = add_text(run, line);
        }
        self.inline.push(Inline::Run(Box::new(run)));
        self.emit(Some(CODE));
    }

    /// Emits the pending inline content as a paragraph. Inside a table cell the
    /// content stays pending until the cell ends.
    fn flush(&mut self) {
        if !self.inline.is_empty() && self.table.is_none() {
            self.emit(None);
        }
    }

    fn emit(&mut self, style: Option<&str>) {
        let inline = std::mem::take(&mut self.inline);
        let style = style.map(str::to_string);
        self.push_styled(inline, style);
    }

    fn push_paragraph(&mut self, inline: Vec<Inline>) {
        self.push_styled(inline, None);
    }

    fn push_styled(&mut self, inline: Vec<Inline>, style: Option<String>) {
        let style = style
            .or_else(|| self.heading.map(|level| format!("Heading{level}")))
            .or_else(|| (self.quote_depth > 0).then(|| QUOTE.to_string()))
            // docx-rs marks no default style, so body text names Normal.
            .or_else(|| self.lists.is_empty().then(|| NORMAL.to_string()));
        let mut paragraph = Paragraph::new();
        if let Some(style) = &style {
            paragraph = paragraph.style(style);
        }
        let mut inline = inline;
        if let Some(list) = self.lists.last() {
            let level = (self.lists.len() - 1).min(MAX_LEVEL);
            let indent = INDENT_STEP * (level as i32 + 1);
            match (std::mem::take(&mut self.marker_pending), self.task.take()) {
                // A task item shows its checkbox where the bullet would be.
                (true, Some(done)) => {
                    let mark = if done { "\u{2612} " } else { "\u{2610} " };
                    inline.insert(0, Inline::Run(Box::new(add_text(Run::new(), mark))));
                    paragraph = paragraph.indent(
                        Some(indent),
                        Some(SpecialIndentType::Hanging(360)),
                        None,
                        None,
                    );
                }
                (true, None) => {
                    paragraph = paragraph
                        .numbering(NumberingId::new(list.numbering), IndentLevel::new(level));
                }
                (false, _) => paragraph = paragraph.indent(Some(indent), None, None, None),
            }
        }
        let paragraph = inline.into_iter().fold(paragraph, add_inline);
        self.blocks.push(Block::Paragraph(Box::new(paragraph)));
    }

    fn end_cell(&mut self) {
        let inline = std::mem::take(&mut self.inline);
        let Some(table) = &mut self.table else { return };
        let column = table.cells.len();
        let mut paragraph = inline.into_iter().fold(Paragraph::new(), add_inline);
        paragraph = match table.alignments.get(column) {
            Some(Alignment::Center) => paragraph.align(AlignmentType::Center),
            Some(Alignment::Right) => paragraph.align(AlignmentType::Right),
            _ => paragraph,
        };
        let width = TEXT_WIDTH / table.alignments.len().max(1);
        let mut cell = TableCell::new()
            .width(width, WidthType::Dxa)
            .add_paragraph(paragraph);
        if table.header {
            cell = cell.shading(Shading::new().fill("EEEEEE"));
        }
        table.cells.push(cell);
    }

    fn end_row(&mut self) {
        if let Some(table) = &mut self.table
            && !table.cells.is_empty()
        {
            let cells = std::mem::take(&mut table.cells);
            table.rows.push(TableRow::new(cells));
        }
    }

    fn end_table(&mut self) {
        let Some(table) = self.table.take() else {
            return;
        };
        let columns = table.alignments.len().max(1);
        let built = Table::new(table.rows).set_grid(vec![TEXT_WIDTH / columns; columns]);
        self.blocks.push(Block::Table(Box::new(built)));
        // Word merges adjacent tables, and a body or cell cannot end in one.
        self.blocks
            .push(Block::Paragraph(Box::new(Paragraph::new())));
    }

    fn finish(mut self) -> Result<Vec<u8>, DocxError> {
        self.flush();
        let mut docx = new_document();
        for &(id, level, start) in &self.ordered {
            let start = usize::try_from(start).unwrap_or(usize::MAX);
            docx = docx.add_numbering(
                Numbering::new(id, NUMBERS).add_override(LevelOverride::new(level).start(start)),
            );
        }
        for block in self.blocks {
            docx = match block {
                Block::Paragraph(paragraph) => docx.add_paragraph(*paragraph),
                Block::Table(table) => docx.add_table(*table),
            };
        }
        let mut out = Cursor::new(Vec::new());
        docx.build()
            .pack(&mut out)
            .map_err(|error| DocxError::Internal(rootcause::Report::new(error).into_dynamic()))?;
        Ok(out.into_inner())
    }
}

fn add_inline(paragraph: Paragraph, inline: Inline) -> Paragraph {
    match inline {
        Inline::Run(run) => paragraph.add_run(*run),
        Inline::Link(link) => paragraph.add_hyperlink(*link),
    }
}

/// Adds text to a run, keeping tabs and dropping characters XML cannot hold.
fn add_text(mut run: Run, text: &str) -> Run {
    for (index, part) in text.split('\t').enumerate() {
        if index > 0 {
            run = run.add_tab();
        }
        let clean: String = part.chars().filter(|c| !c.is_control()).collect();
        if !clean.is_empty() {
            run = run.add_text(clean);
        }
    }
    run
}

fn is_external(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

fn heading_number(level: HeadingLevel) -> usize {
    level as usize
}
