//! The named styles and list definitions every converted document carries.

use docx_rs::*;

pub const NORMAL: &str = "Normal";
pub const QUOTE: &str = "Quote";
pub const CODE: &str = "CodeBlock";
pub const INLINE_CODE: &str = "InlineCode";
pub const LINK: &str = "Hyperlink";

/// Abstract list definitions. docx-rs reserves id 1 for its own default.
pub const BULLETS: usize = 10;
pub const NUMBERS: usize = 11;
/// The one list instance all bullet lists share.
pub const BULLET_LIST: usize = 10;
/// Ordered lists each get their own instance, from here up, so they restart.
pub const FIRST_ORDERED_LIST: usize = 11;

pub const MAX_LEVEL: usize = 8;
pub const INDENT_STEP: i32 = 720;

fn mono() -> RunFonts {
    RunFonts::new()
        .ascii("Courier New")
        .hi_ansi("Courier New")
        .cs("Courier New")
}

fn abstract_list(id: usize, ordered: bool) -> AbstractNumbering {
    (0..=MAX_LEVEL).fold(AbstractNumbering::new(id), |list, level| {
        let (format, text) = if ordered {
            let format = ["decimal", "lowerLetter", "lowerRoman"][level % 3];
            (format, format!("%{}.", level + 1))
        } else {
            (
                "bullet",
                ["\u{2022}", "\u{25E6}", "\u{25AA}"][level % 3].to_string(),
            )
        };
        list.add_level(
            Level::new(
                level,
                Start::new(1),
                NumberFormat::new(format),
                LevelText::new(text),
                LevelJc::new("left"),
            )
            .indent(
                Some(INDENT_STEP * (level as i32 + 1)),
                Some(SpecialIndentType::Hanging(360)),
                None,
                None,
            ),
        )
    })
}

pub fn new_document() -> Docx {
    let mut docx = Docx::new()
        .default_size(22)
        .default_fonts(RunFonts::new().ascii("Calibri").hi_ansi("Calibri"))
        .add_style(
            Style::new("Normal", StyleType::Paragraph)
                .name("Normal")
                .line_spacing(LineSpacing::new().after(120)),
        )
        .add_style(
            Style::new(QUOTE, StyleType::Paragraph)
                .name("Quote")
                .based_on("Normal")
                .italic()
                .color("555555")
                .indent(Some(INDENT_STEP), None, None, None),
        )
        .add_style(
            Style::new(CODE, StyleType::Paragraph)
                .name("Code Block")
                .based_on("Normal")
                .size(19)
                .fonts(mono()),
        )
        .add_style(
            Style::new(INLINE_CODE, StyleType::Character)
                .name("Inline Code")
                .size(20)
                .fonts(mono()),
        )
        .add_style(
            Style::new(LINK, StyleType::Character)
                .name("Hyperlink")
                .color("0563C1")
                .underline("single"),
        )
        .add_abstract_numbering(abstract_list(BULLETS, false))
        .add_abstract_numbering(abstract_list(NUMBERS, true))
        .add_numbering(Numbering::new(BULLET_LIST, BULLETS));
    for (level, size) in [32, 28, 26, 24, 22, 22].into_iter().enumerate() {
        docx = docx.add_style(
            Style::new(format!("Heading{}", level + 1), StyleType::Paragraph)
                .name(format!("heading {}", level + 1))
                .based_on("Normal")
                .next("Normal")
                .size(size)
                .bold()
                .line_spacing(LineSpacing::new().before(240).after(120))
                .outline_lvl(level),
        );
    }
    docx
}
