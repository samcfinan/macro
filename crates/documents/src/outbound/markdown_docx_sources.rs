//! What a Word export reads: the body from the lexical service and uploaded
//! images from the static file service.

use crate::domain::markdown_docx::{ExternalMarkdownReader, StaticImageReader};
use lexical_client::LexicalClient;
use lexical_client::parse_markdown::MarkdownTarget;
use rootcause::prelude::IntoRootcause;
use static_file_service_client::StaticFileServiceClient;
use uuid::Uuid;

#[cfg(test)]
mod test;

/// A read from the lexical or static file service failed.
#[derive(Debug, thiserror::Error)]
pub enum ExportSourceError {
    /// The service could not be reached, refused, or answered past a limit.
    #[error("export source read failed: {0}")]
    Internal(rootcause::Report),
}

impl ExternalMarkdownReader for LexicalClient {
    type Err = ExportSourceError;

    async fn external_markdown(&self, document_id: &str) -> Result<String, Self::Err> {
        self.get_markdown(document_id, MarkdownTarget::External)
            .await
            .map_err(|error| ExportSourceError::Internal(error.into_rootcause()))
    }
}

impl StaticImageReader for StaticFileServiceClient {
    type Err = ExportSourceError;

    async fn read_image(&self, file_id: Uuid, max_bytes: usize) -> Result<Vec<u8>, Self::Err> {
        self.read_file_bounded(&file_id.to_string(), max_bytes)
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| ExportSourceError::Internal(error.into_rootcause()))
    }
}
