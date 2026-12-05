//! Download a markdown document as a Word (`.docx`) file.
use super::DocumentRouterState;
use crate::domain::{
    markdown_docx::{DOCX_CONTENT_TYPE, MarkdownDocxError},
    ports::DocumentService,
};
use axum::{
    Extension, Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use entity_access::{
    domain::{models::ViewAccessLevel, ports::EntityAccessService},
    inbound::axum_extractors::DocumentAccessExtractor,
};
use macro_authorization::MacroAuthorizationService;
use model::document::DocumentBasic;
use model_error_response::ErrorResponse;

impl IntoResponse for MarkdownDocxError {
    fn into_response(self) -> Response {
        match self {
            MarkdownDocxError::Document(error) => error.into_response(),
            MarkdownDocxError::ReadFailed(error) => {
                tracing::error!(error = ?error, "document markdown read for docx failed");
                (
                    StatusCode::BAD_GATEWAY,
                    Json(ErrorResponse {
                        message: "The document could not be read; retry.".into(),
                    }),
                )
                    .into_response()
            }
        }
    }
}

/// Download a markdown document or task as a Word file. Images uploaded to
/// Macro are embedded; other images stay links.
#[utoipa::path(
    get,
    tag = "document",
    path = "/documents/{document_id}/markdown/docx",
    operation_id = "export_document_markdown_docx",
    params(("document_id" = String, Path, description = "Document identity")),
    responses(
        (status = 200, description = "The document as a Word file", content_type = "application/vnd.openxmlformats-officedocument.wordprocessingml.document", body = Vec<u8>),
        (status = 400, description = "Not a markdown document", body = ErrorResponse),
        (status = 401, description = "Authentication required"),
        (status = 403, description = "Document access denied"),
        (status = 404, description = "Document not found"),
        (status = 502, description = "The body could not be read", body = ErrorResponse)
    )
)]
pub async fn export_markdown_docx_handler<
    T: DocumentService,
    Svc: EntityAccessService,
    Auth: MacroAuthorizationService,
>(
    access: DocumentAccessExtractor<ViewAccessLevel, Svc, Auth>,
    State(state): State<DocumentRouterState<T, Svc, Auth>>,
    // Request-local metadata from validate_document_exists_middleware, not a shared service.
    // ast-grep-ignore: rust-no-axum-extension-param
    Extension(document): Extension<DocumentBasic>,
) -> Result<Response, MarkdownDocxError> {
    let docx = state
        .markdown_docx
        .export(access.entity_access_receipt, &document)
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, DOCX_CONTENT_TYPE.to_string()),
            (
                header::CONTENT_DISPOSITION,
                content_disposition(&docx.file_name),
            ),
        ],
        docx.bytes,
    )
        .into_response())
}

/// A plain ASCII `filename` for older clients plus the exact UTF-8 name.
fn content_disposition(file_name: &str) -> String {
    format!(
        "attachment; filename=\"document.docx\"; filename*=UTF-8''{}",
        urlencoding::encode(file_name)
    )
}
