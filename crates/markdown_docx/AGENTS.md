# markdown_docx

Markdown (the lexical service's `external` export) to `.docx`, with docx-rs.
Pure: the host fetches images (`image_destinations`) and passes bytes in.
Check: `cargo test -p markdown_docx`.

## Gotchas

- docx-rs writes PNG pictures only and `Pic::new` panics on bad bytes: images
  go through `images::picture` (bounded decode, PNG re-encode) or not at all.
- `set_border` on a paragraph with no borders boxes every side; start from
  `ParagraphBorders::with_empty()`.
- docx-rs marks no default paragraph style, so body text names `Normal`;
  numbering id 1 is docx-rs's own, so lists start at 10.
- `<m-*>` tags still reach the external export (document mentions): never
  write their JSON as text. Mention links mirror `E_DOCUMENT_MENTION` in
  `packages/lexical-core/transformers/mentions.ts`.
