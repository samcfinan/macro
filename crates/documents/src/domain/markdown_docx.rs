//! Export a markdown document as a Word (`.docx`) file.
//!
//! The body is read as external Markdown and converted by the
//! `markdown_docx` crate. Only images stored as Macro static files are
//! embedded: their URLs name a static file id, which is read through the
//! static file service. Every other image destination stays a link, so an
//! export never fetches an address a document's author chose.

use super::ai_edit::ensure_markdown;
use super::models::DocumentError;
use anyhow::Context;
use entity_access::domain::models::{EntityAccessReceipt, ViewAccessLevel};
use futures::{StreamExt, stream};
use model::document::DocumentBasic;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use tracing::Instrument;
use url::Url;
use uuid::Uuid;

#[cfg(test)]
mod test;

/// The most distinct images one export reads.
pub const MAX_IMAGES: usize = 30;
/// The largest image file read; larger ones stay links.
pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// The most image bytes one export reads in all.
pub const MAX_TOTAL_IMAGE_BYTES: usize = 40 * 1024 * 1024;
/// Images read at a time.
const IMAGE_READS_IN_FLIGHT: usize = 4;

/// The `.docx` media type.
pub const DOCX_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// Reads a document's body as external Markdown.
pub trait ExternalMarkdownReader: Send + Sync {
    /// Why a body could not be read.
    type Err: std::error::Error + Send + Sync + 'static;

    /// The current body as GitHub-flavored Markdown, as it is exported for
    /// use outside Macro.
    fn external_markdown(
        &self,
        document_id: &str,
    ) -> impl Future<Output = Result<String, Self::Err>> + Send;
}

/// Reads images stored as Macro static files.
pub trait StaticImageReader: Send + Sync {
    /// Why an image could not be read.
    type Err: std::error::Error + Send + Sync + 'static;

    /// The bytes of static file `file_id`, failing for one larger than
    /// `max_bytes` before reading more than that.
    fn read_image(
        &self,
        file_id: Uuid,
        max_bytes: usize,
    ) -> impl Future<Output = Result<Vec<u8>, Self::Err>> + Send;
}

/// The origins an export links to and recognizes.
#[derive(Debug, Clone)]
pub struct DocxOrigins {
    /// The web app's origin, which document mentions link under.
    pub app: Url,
    /// The browser-facing static file base that uploaded images' URLs start
    /// with (`{base}/file/{id}`).
    pub static_files: Url,
}

/// A converted document.
#[derive(Debug)]
pub struct MarkdownDocx {
    /// The file name to save it as: the document's name with `.docx`.
    pub file_name: String,
    /// The `.docx` file.
    pub bytes: Vec<u8>,
}

/// Why an export did not complete.
#[derive(Debug, thiserror::Error)]
pub enum MarkdownDocxError {
    /// Access, file type, or a failed conversion.
    #[error(transparent)]
    Document(#[from] DocumentError),
    /// The body could not be read.
    #[error("markdown read failed: {0}")]
    ReadFailed(rootcause::Report),
}

/// Exports markdown documents as Word files.
pub struct MarkdownDocxExporter<M, I> {
    markdown: M,
    images: I,
    origins: DocxOrigins,
}

impl<M: ExternalMarkdownReader, I: StaticImageReader> MarkdownDocxExporter<M, I> {
    /// An exporter reading bodies from `markdown` and images from `images`.
    pub fn new(markdown: M, images: I, origins: DocxOrigins) -> Self {
        Self {
            markdown,
            images,
            origins,
        }
    }

    /// Export a markdown document the caller can view as a `.docx` file.
    /// Images that cannot be read within the limits stay links.
    #[tracing::instrument(
        name = "documents.export_markdown_docx",
        skip_all,
        fields(
            document_id = %document.document_id,
            markdown_len = tracing::field::Empty,
            image_count = tracing::field::Empty,
            images_read = tracing::field::Empty,
            docx_len = tracing::field::Empty,
        ),
        err
    )]
    pub async fn export(
        &self,
        access: EntityAccessReceipt<ViewAccessLevel>,
        document: &DocumentBasic,
    ) -> Result<MarkdownDocx, MarkdownDocxError> {
        ensure_markdown(&access, document)?;
        let markdown = self
            .markdown
            .external_markdown(&document.document_id)
            .await
            .map_err(|error| {
                MarkdownDocxError::ReadFailed(rootcause::Report::new(error).into_dynamic())
            })?;
        let span = tracing::Span::current();
        span.record("markdown_len", markdown.len());

        let destinations = markdown_docx::image_destinations(&markdown);
        span.record("image_count", destinations.len());
        let images = self
            .read_images(&destinations)
            .instrument(tracing::info_span!("documents.markdown_docx.read_images"))
            .await;
        span.record("images_read", images.len());

        let app_origin = self.origins.app.origin().ascii_serialization();
        let convert_span = tracing::info_span!("documents.markdown_docx.convert");
        let bytes = tokio::task::spawn_blocking(move || {
            convert_span.in_scope(|| {
                let resolve = |url: &str| images.get(url).cloned();
                let options = markdown_docx::DocxOptions {
                    app_origin: &app_origin,
                    images: &resolve,
                };
                markdown_docx::markdown_to_docx(&markdown, &options)
            })
        })
        .await
        .context("converting to docx")
        .map_err(DocumentError::Internal)?
        .map_err(|error| DocumentError::Internal(error.into()))?;
        span.record("docx_len", bytes.len());

        Ok(MarkdownDocx {
            file_name: format!("{}.docx", document.document_name),
            bytes,
        })
    }

    /// The bytes of each static-file image among `destinations`, keyed by
    /// destination. One that fails to read, or would pass a limit, is left
    /// out and stays a link.
    async fn read_images(&self, destinations: &[String]) -> HashMap<String, Vec<u8>> {
        let mut seen = HashSet::new();
        let mut files: Vec<(String, Uuid)> = Vec::new();
        let mut skipped = 0_usize;
        for destination in destinations {
            if !seen.insert(destination.as_str()) {
                continue;
            }
            let Some(file_id) = static_file_id(destination, &self.origins.static_files) else {
                continue;
            };
            if files.len() < MAX_IMAGES {
                files.push((destination.clone(), file_id));
            } else {
                skipped += 1;
            }
        }
        if skipped > 0 {
            tracing::info!(skipped, "image count limit reached");
        }

        let images = &self.images;
        let mut reads = stream::iter(files)
            .map(|(destination, file_id)| async move {
                let read = images.read_image(file_id, MAX_IMAGE_BYTES).await;
                (destination, file_id, read)
            })
            .buffered(IMAGE_READS_IN_FLIGHT);

        // Kept in document order until the total budget runs out; reading
        // stops there, so at most the budget is held.
        let mut total = 0;
        let mut embedded = HashMap::new();
        while let Some((destination, file_id, read)) = reads.next().await {
            let bytes = match read {
                Ok(bytes) => bytes,
                Err(error) => {
                    tracing::warn!(error = ?error, %file_id, "image read failed; kept as a link");
                    continue;
                }
            };
            if total + bytes.len() > MAX_TOTAL_IMAGE_BYTES {
                tracing::info!(%file_id, "image byte budget reached; later images kept as links");
                break;
            }
            total += bytes.len();
            embedded.insert(destination, bytes);
        }
        embedded
    }
}

/// The static file an image destination names: `{static_files}/file/{uuid}`
/// with nothing after it. Anything else is not a Macro static file.
pub fn static_file_id(destination: &str, static_files: &Url) -> Option<Uuid> {
    let url = Url::parse(destination).ok()?;
    if url.origin() != static_files.origin() || url.query().is_some() || url.fragment().is_some() {
        return None;
    }

    let base: Vec<&str> = static_files
        .path_segments()?
        .filter(|segment| !segment.is_empty())
        .collect();
    let segments: Vec<&str> = url.path_segments()?.collect();
    match segments.split_at_checked(base.len())? {
        (prefix, [file, id]) if prefix == base.as_slice() && *file == "file" => {
            Uuid::parse_str(id).ok()
        }
        _ => None,
    }
}
