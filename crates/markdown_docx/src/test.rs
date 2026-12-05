use super::*;
use std::io::Read;

fn part(docx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

const APP_ORIGIN: &str = "https://app.example.test";

fn convert_with(markdown: &str, images: &ImageResolver<'_>) -> Vec<u8> {
    let options = DocxOptions {
        app_origin: APP_ORIGIN,
        images,
    };
    markdown_to_docx(markdown, &options).unwrap()
}

fn convert(markdown: &str) -> Vec<u8> {
    convert_with(markdown, &|_| None)
}

fn body(markdown: &str) -> String {
    part(&convert(markdown), "word/document.xml")
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

#[test]
fn headings_use_named_styles() {
    let xml = body("# One\n\n### Three");
    assert!(xml.contains(r#"<w:pStyle w:val="Heading1" />"#), "{xml}");
    assert!(xml.contains(r#"<w:pStyle w:val="Heading3" />"#));
}

#[test]
fn inline_formatting_reaches_runs() {
    let xml = body("**b** *i* ~~s~~ `c` <u>u</u>");
    for mark in ["<w:b />", "<w:i />", "<w:strike />", "InlineCode", "<w:u "] {
        assert!(xml.contains(mark), "missing {mark}: {xml}");
    }
}

#[test]
fn separate_ordered_lists_restart() {
    let docx = convert("1. a\n2. b\n\ntext\n\n5. c");
    let xml = part(&docx, "word/document.xml");
    assert_eq!(count(&xml, r#"<w:numId w:val="11" />"#), 2, "{xml}");
    assert_eq!(count(&xml, r#"<w:numId w:val="12" />"#), 1);
    let numbering = part(&docx, "word/numbering.xml");
    assert!(
        numbering.contains(r#"<w:startOverride w:val="5" />"#),
        "{numbering}"
    );
}

#[test]
fn tight_nested_lists_keep_every_item() {
    let xml = body("- a\n  - b\n- c");
    assert_eq!(count(&xml, "<w:numPr>"), 3, "{xml}");
    assert!(xml.contains(r#"<w:ilvl w:val="1" />"#));
}

#[test]
fn task_items_show_checkboxes() {
    let xml = body("- [x] done\n- [ ] open");
    assert!(
        xml.contains('\u{2612}') && xml.contains('\u{2610}'),
        "{xml}"
    );
    assert!(!xml.contains("<w:numPr>"));
}

#[test]
fn tables_keep_cells_and_breaks() {
    let xml = body("| a | b |\n|:-:|--:|\n| 1<br>2 |   |");
    assert_eq!(count(&xml, "<w:tr>"), 2, "{xml}");
    assert_eq!(count(&xml, "</w:tc>"), 4);
    assert!(xml.contains("<w:br "));
}

#[test]
fn only_safe_schemes_become_links() {
    let docx = convert("[ok](https://example.com) [no](javascript:alert(1))");
    let rels = part(&docx, "word/_rels/document.xml.rels");
    assert!(rels.contains("https://example.com"), "{rels}");
    assert!(!rels.contains("javascript"));
    assert!(part(&docx, "word/document.xml").contains(">no<"));
}

#[test]
fn unreadable_images_fall_back_to_alt_text() {
    for resolver in [None, Some(b"not an image".to_vec())] {
        let docx = convert_with("![chart](x.png)", &|_| resolver.clone());
        assert!(part(&docx, "word/document.xml").contains("[chart]"));
    }
}

#[test]
fn xml_special_characters_are_escaped() {
    let xml = body("a < b & \"c\"\u{1}\n\n```\n</w:t>\n```");
    assert!(xml.contains("&lt;/w:t&gt;"), "{xml}");
    assert!(xml.contains("&amp;"));
    assert!(!xml.contains('\u{1}'));
}

#[test]
fn html_blocks_keep_their_text() {
    let xml = body("<details><summary>More</summary>\n<p>Hidden &amp; kept</p>\n</details>");
    assert!(
        xml.contains(">More<") && xml.contains("Hidden &amp; kept"),
        "{xml}"
    );
}

#[test]
fn empty_input_is_a_document() {
    assert!(part(&convert(""), "word/document.xml").contains("<w:body>"));
}

#[test]
fn document_mentions_become_links() {
    let docx = convert(
        r#"see <m-document-mention>{"documentId":"doc-123","blockName":"md","documentName":"Launch_*plan*"}</m-document-mention>."#,
    );
    let xml = part(&docx, "word/document.xml");
    assert!(xml.contains("Launch_*plan*"), "{xml}");
    assert!(!xml.contains("documentId"));
    let rels = part(&docx, "word/_rels/document.xml.rels");
    assert!(
        rels.contains("https://app.example.test/app/md/doc-123"),
        "{rels}"
    );
}

#[test]
fn unknown_macro_tags_never_leak_their_payload() {
    let xml = body(r#"a <m-await>{"secret":"x"}</m-await> b"#);
    assert!(xml.contains("[unsupported: await]"), "{xml}");
    assert!(!xml.contains("secret"));
}

#[test]
fn macro_tags_in_code_stay_literal() {
    let xml = body("`<m-await>{}</m-await>`");
    assert!(xml.contains("&lt;m-await&gt;"), "{xml}");
}

#[test]
fn a_rule_draws_only_a_bottom_border() {
    let xml = body("a\n\n---\n\nb");
    assert!(xml.contains("<w:bottom "), "{xml}");
    assert!(
        !xml.contains("<w:top ") && !xml.contains("<w:left "),
        "{xml}"
    );
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbImage::new(width, height)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[test]
fn resolved_images_are_embedded_within_the_text_width() {
    let wide = png(4000, 1000);
    let docx = convert_with("![wide](a.png)", &|url| {
        (url == "a.png").then(|| wide.clone())
    });
    let zip = zip::ZipArchive::new(Cursor::new(&docx)).unwrap();
    assert!(
        zip.file_names()
            .any(|name| name.unwrap().starts_with("word/media/")),
        "no picture part"
    );
    let xml = part(&docx, "word/document.xml");
    assert!(!xml.contains("[wide]"), "{xml}");
    let width = format!(r#"cx="{}""#, TEXT_WIDTH * 635);
    assert!(xml.contains(&width), "{xml}");
}

#[test]
fn image_destinations_lists_every_image_in_order() {
    let markdown = "![a](one.png) text ![b](two.png)\n\n| x |\n|---|\n| ![c](one.png) |";
    assert_eq!(
        image_destinations(markdown),
        vec!["one.png", "two.png", "one.png"]
    );
}

#[test]
fn external_image_links_stay_links_when_not_embedded() {
    let docx = convert("![photo](https://example.com/p.png)");
    let rels = part(&docx, "word/_rels/document.xml.rels");
    assert!(rels.contains("https://example.com/p.png"), "{rels}");
    assert!(part(&docx, "word/document.xml").contains("[photo]"));
}

const MENTION: &str = r#"<m-document-mention>{"documentId":"doc-1","blockName":"md","documentName":"Plan"}</m-document-mention>"#;

#[test]
fn a_mention_closes_the_elements_around_it() {
    let table = body(&format!(
        "| a | b |\n|---|---|\n| {MENTION} | x |\n\nafter table"
    ));
    assert!(table.contains("<w:tbl>"), "{table}");
    assert!(table.contains("after table"), "{table}");

    let list = body(&format!("- {MENTION}\n\nafter list"));
    assert_eq!(count(&list, "<w:numPr>"), 1, "{list}");
    assert!(list.contains("after list"), "{list}");

    let heading = body(&format!("# {MENTION}\n\nafter heading"));
    assert_eq!(count(&heading, "Heading1"), 1, "{heading}");

    let paragraphs = body(&format!("see {MENTION}\n\nnext"));
    assert_eq!(count(&paragraphs, "<w:p "), 2, "{paragraphs}");

    let bold = body(&format!("**{MENTION}** plain"));
    assert_eq!(count(&bold, "<w:b />"), 1, "{bold}");
}

#[test]
fn a_tag_closes_only_on_its_own_line() {
    let xml = body("a <m-x> b\n\n```\n</m-x>\n```\n\nafter");
    assert!(xml.contains("after"), "{xml}");
    assert!(xml.contains("&lt;/m-x&gt;"), "{xml}");
}

#[test]
fn html_blocks_show_mention_labels_not_json() {
    let xml = body(&format!(
        "<details>\n<summary>{MENTION} notes</summary>\n\nbody\n</details>"
    ));
    assert!(xml.contains("Plan notes"), "{xml}");
    assert!(!xml.contains("documentId"), "{xml}");
}

#[test]
fn line_breaks_inside_a_block_are_kept() {
    let xml = body("one\ntwo");
    assert!(xml.contains(r#"<w:br w:type="textWrapping" />"#), "{xml}");
}

#[test]
fn a_repeated_image_is_decoded_once() {
    let calls = std::cell::Cell::new(0);
    let image = png(10, 10);
    let markdown = "![a](a.png) ".repeat(50);
    let docx = convert_with(&markdown, &|_| {
        calls.set(calls.get() + 1);
        Some(image.clone())
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(count(&part(&docx, "word/document.xml"), "<pic:pic"), 50);
}
