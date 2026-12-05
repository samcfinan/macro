//! What a Word export reads: the body from the lexical service and uploaded
//! images from the static file service.

use crate::domain::markdown_docx::{ExternalMarkdownReader, StaticImageReader};
use lexical_client::LexicalClient;
use lexical_client::parse_markdown::MarkdownTarget;
use static_file_service_client::StaticFileServiceClient;
use uuid::Uuid;

#[cfg(test)]
mod test;

impl ExternalMarkdownReader for LexicalClient {
    async fn external_markdown(&self, document_id: &str) -> anyhow::Result<String> {
        self.get_markdown(document_id, MarkdownTarget::External)
            .await
    }
}

impl StaticImageReader for StaticFileServiceClient {
    async fn read_image(&self, file_id: Uuid, max_bytes: usize) -> anyhow::Result<Vec<u8>> {
        let bytes = self
            .read_file_bounded(&file_id.to_string(), max_bytes)
            .await?;
        Ok(bytes.to_vec())
    }
}
