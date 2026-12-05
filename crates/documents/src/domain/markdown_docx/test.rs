use super::*;
use base64::Engine;
use entity_access::domain::models::EntityType;
use macro_user_id::user_id::MacroUserIdStr;
use model_owner::Owner;
use std::sync::Mutex;

const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const FILE_A: &str = "0190f3a2-6c1d-7c4e-9a43-1b2c3d4e5f60";
const FILE_B: &str = "0190f3a2-6c1d-7c4e-9a43-1b2c3d4e5f61";

struct Markdown(Option<String>);

impl ExternalMarkdownReader for Markdown {
    type Err = std::io::Error;

    async fn external_markdown(&self, _document_id: &str) -> Result<String, Self::Err> {
        self.0
            .clone()
            .ok_or_else(|| std::io::Error::other("lexical service unavailable"))
    }
}

#[derive(Default)]
struct Images {
    reads: Mutex<Vec<Uuid>>,
    failing: Option<Uuid>,
}

impl StaticImageReader for Images {
    type Err = std::io::Error;

    async fn read_image(&self, file_id: Uuid, _max_bytes: usize) -> Result<Vec<u8>, Self::Err> {
        self.reads.lock().unwrap().push(file_id);
        if self.failing == Some(file_id) {
            return Err(std::io::Error::other("file not found"));
        }
        Ok(base64::engine::general_purpose::STANDARD
            .decode(PNG_1X1)
            .unwrap())
    }
}

fn origins() -> DocxOrigins {
    DocxOrigins {
        app: Url::parse("https://app.example.test").unwrap(),
        static_files: Url::parse("https://files.example.test").unwrap(),
    }
}

fn document(file_type: &str) -> DocumentBasic {
    DocumentBasic {
        document_id: "doc-1".into(),
        document_name: "Plan".into(),
        owner: Owner::from_principal_str("macro|reader@macro.local").unwrap(),
        file_type: Some(file_type.into()),
        sub_type: None,
        branched_from_id: None,
        branched_from_version_id: None,
        document_family_id: None,
        project_id: None,
        deleted_at: None,
    }
}

fn access(id: &str) -> EntityAccessReceipt<ViewAccessLevel> {
    EntityAccessReceipt::dangerously_assert_authenticated_user(
        MacroUserIdStr::parse_from_str("macro|reader@macro.local").unwrap(),
        id,
        EntityType::Document,
    )
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[tokio::test]
async fn only_static_file_images_are_read_and_embedded() {
    let markdown = format!(
        "# Plan\n\n![chart](https://files.example.test/file/{FILE_A})\n\n\
         ![elsewhere](https://attacker.example.test/file/{FILE_B})\n\n\
         ![internal](http://169.254.169.254/latest)"
    );
    let exporter =
        MarkdownDocxExporter::new(Markdown(Some(markdown)), Images::default(), origins());

    let docx = exporter
        .export(access("doc-1"), &document("md"))
        .await
        .unwrap();

    assert_eq!(docx.file_name, "Plan.docx");
    assert_eq!(
        *exporter.images.reads.lock().unwrap(),
        vec![Uuid::parse_str(FILE_A).unwrap()]
    );
    assert!(contains(&docx.bytes, "word/media/"));
}

#[tokio::test]
async fn an_image_that_fails_to_read_does_not_fail_the_export() {
    let markdown = format!("![chart](https://files.example.test/file/{FILE_A})");
    let exporter = MarkdownDocxExporter::new(
        Markdown(Some(markdown)),
        Images {
            failing: Some(Uuid::parse_str(FILE_A).unwrap()),
            ..Images::default()
        },
        origins(),
    );

    let docx = exporter
        .export(access("doc-1"), &document("md"))
        .await
        .unwrap();

    assert!(!contains(&docx.bytes, "word/media/"));
}

#[tokio::test]
async fn at_most_max_images_distinct_files_are_read() {
    let markdown: String = (0..MAX_IMAGES + 5)
        .map(|index| {
            let id = Uuid::from_u128(index as u128 + 1);
            format!("![i](https://files.example.test/file/{id})\n\n![again](https://files.example.test/file/{id})\n\n")
        })
        .collect();
    let exporter =
        MarkdownDocxExporter::new(Markdown(Some(markdown)), Images::default(), origins());

    exporter
        .export(access("doc-1"), &document("md"))
        .await
        .unwrap();

    assert_eq!(exporter.images.reads.lock().unwrap().len(), MAX_IMAGES);
}

#[tokio::test]
async fn another_document_or_file_type_is_refused_before_reading() {
    let exporter = MarkdownDocxExporter::new(Markdown(None), Images::default(), origins());

    let other = exporter.export(access("doc-2"), &document("md")).await;
    assert!(matches!(
        other,
        Err(MarkdownDocxError::Document(DocumentError::Unauthorized))
    ));

    let pdf = exporter.export(access("doc-1"), &document("pdf")).await;
    assert!(matches!(
        pdf,
        Err(MarkdownDocxError::Document(DocumentError::BadRequest(_)))
    ));
}

#[tokio::test]
async fn an_unreadable_body_is_a_read_failure() {
    let exporter = MarkdownDocxExporter::new(Markdown(None), Images::default(), origins());

    let result = exporter.export(access("doc-1"), &document("md")).await;

    assert!(matches!(result, Err(MarkdownDocxError::ReadFailed(_))));
}

#[test]
fn static_file_ids_come_only_from_the_static_file_base() {
    let base = Url::parse("https://files.example.test").unwrap();
    let id = Uuid::parse_str(FILE_A).unwrap();
    assert_eq!(
        static_file_id(&format!("https://files.example.test/file/{FILE_A}"), &base),
        Some(id)
    );
    for destination in [
        format!("http://files.example.test/file/{FILE_A}"),
        format!("https://files.example.test:8443/file/{FILE_A}"),
        format!("https://files.example.test/file/{FILE_A}?x=1"),
        format!("https://files.example.test/file/{FILE_A}/more"),
        format!("https://files.example.test/other/{FILE_A}"),
        "https://files.example.test/file/not-a-uuid".to_string(),
        format!("files.example.test/file/{FILE_A}"),
    ] {
        assert_eq!(static_file_id(&destination, &base), None, "{destination}");
    }

    let proxied = Url::parse("https://proxy.example.test/static-file").unwrap();
    assert_eq!(
        static_file_id(
            &format!("https://proxy.example.test/static-file/file/{FILE_A}"),
            &proxied
        ),
        Some(id)
    );
}
