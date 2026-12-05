import { startUiOperation } from '@app/observability/ui-operation';
import {
  editorStateAsMarkdown,
  getSaveState,
} from '@core/component/LexicalMarkdown/utils';
import { toast } from '@core/component/Toast/Toast';
import { fireAndForget } from '@core/util/fireAndForget';
import { downloadFile } from '@filesystem/download';
import { createCallback } from '@solid-primitives/rootless';
import { useMarkdownDocument } from '../context/markdown-document-context';
import { loadMarkdownDocx } from '../queries/markdown-document-operations';

const DOCX_TYPE =
  'application/vnd.openxmlformats-officedocument.wordprocessingml.document';

export function useDownloadDocumentAsMarkdownText() {
  const { persistedName, fallbackName, state } = useMarkdownDocument();
  const fileName = () => persistedName() || fallbackName();

  return createCallback(() => {
    const editor = state.editor.md.editor;
    if (editor === undefined) return;

    const fileNameWithExtension = `${fileName()}.md`;
    const markdownString = editorStateAsMarkdown(editor, 'external');

    const blob = new Blob([markdownString], { type: 'text/markdown' });
    fireAndForget(
      downloadFile(blob, fileNameWithExtension),
      'markdown-download'
    );
  });
}

/**
 * Downloads the document as a Word file. The storage service converts its
 * saved content, so the last few keystrokes may not be in it yet.
 */
export function useDownloadDocumentAsWord() {
  const { documentId, persistedName, fallbackName } = useMarkdownDocument();
  const fileName = () => persistedName() || fallbackName();

  return createCallback(async () => {
    const operation = startUiOperation('markdown.download_docx', {
      attributes: { 'document.id': documentId() },
    });
    try {
      const result = await operation.run(() =>
        loadMarkdownDocx(documentId(), operation.span)
      );
      if (result.isErr()) {
        operation.finish('error');
        toast.failure('Failed to download as Word');
        return;
      }
      const blob = new Blob([result.value], { type: DOCX_TYPE });
      const { saved } = await downloadFile(blob, `${fileName()}.docx`);
      operation.finish(saved ? 'success' : 'cancelled');
    } catch (error) {
      operation.finish('error');
      throw error;
    }
  });
}

/** Copies the document as Markdown, with no success toast; failures toast. */
export function useCopyDocumentAsMarkdown() {
  const { state } = useMarkdownDocument();

  return createCallback(async () => {
    const editor = state.editor.md.editor;
    if (!editor) return false;

    try {
      await navigator.clipboard.writeText(
        editorStateAsMarkdown(editor, 'external')
      );
      return true;
    } catch (error) {
      console.error('Failed to copy markdown', error);
      toast.failure('Failed to copy markdown');
      return false;
    }
  });
}

export function useDownloadDocumentAsJson() {
  const { persistedName, fallbackName, state } = useMarkdownDocument();
  const fileName = () => persistedName() || fallbackName();

  return createCallback(() => {
    const editor = state.editor.md.editor;
    if (!editor) {
      return;
    }
    const fileNameWithExtension = `${fileName()}.json`;
    const json = getSaveState(editor.getEditorState());
    const blob = new Blob([JSON.stringify(json, null, 2)], {
      type: 'application/json',
    });
    fireAndForget(
      downloadFile(blob, fileNameWithExtension),
      'markdown-download'
    );
  });
}
