use super::*;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn the_body_is_read_in_the_external_format() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/markdown/doc-1"))
        .and(query_param("target", "external"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": "# Plan"})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let client = LexicalClient::new("test-key".to_owned(), server.uri());

    assert_eq!(client.external_markdown("doc-1").await.unwrap(), "# Plan");
}

#[tokio::test]
async fn an_image_past_the_size_limit_is_refused() {
    let file_id = Uuid::from_u128(7);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/file/{file_id}")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0_u8; 64]))
        .expect(2)
        .mount(&server)
        .await;
    let client = StaticFileServiceClient::new("test-key".to_owned(), server.uri());

    assert_eq!(client.read_image(file_id, 64).await.unwrap().len(), 64);
    assert!(client.read_image(file_id, 63).await.is_err());
}
