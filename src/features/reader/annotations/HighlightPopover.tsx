import { useEffect, useRef, useState } from "react";
import type { AppErrorEnvelope } from "../../../lib/errors";
import {
  HIGHLIGHT_COLOR_KEYS,
  HIGHLIGHT_COLOR_LABELS,
  type Highlight,
  type HighlightColorKey,
} from "./types";

export const NOTE_SAVE_DEBOUNCE_MS = 400;

export interface HighlightPopoverProps {
  highlight: Highlight;
  busy?: boolean;
  error?: AppErrorEnvelope | null;
  statusMessage?: string | null;
  autoFocusNote?: boolean;
  onClose: () => void;
  onColorChange: (highlightId: string, colorKey: HighlightColorKey) => void;
  onNoteChange: (highlightId: string, bodyMarkdown: string) => void;
  onDelete: (highlightId: string) => void;
  onCopyPageLink: (highlight: Highlight) => void;
  onAskAi?: (highlight: Highlight) => void;
}

/**
 * Highlight popover: source quote, optional Translation Entry snapshot, single
 * Highlight Note with debounced autosave, recolor, copy page link, and delete.
 */
export function HighlightPopover({
  highlight,
  busy = false,
  error = null,
  statusMessage = null,
  autoFocusNote = false,
  onClose,
  onColorChange,
  onNoteChange,
  onDelete,
  onCopyPageLink,
  onAskAi,
}: HighlightPopoverProps) {
  const initialNote = highlight.note?.bodyMarkdown ?? "";
  const [draft, setDraft] = useState(initialNote);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const lastSavedRef = useRef(initialNote);
  const highlightIdRef = useRef(highlight.id);
  const draftRef = useRef(draft);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onNoteChangeRef = useRef(onNoteChange);
  draftRef.current = draft;
  onNoteChangeRef.current = onNoteChange;

  // Reset the draft when switching to another Highlight or when an undo/redo
  // changes the persisted note.
  useEffect(() => {
    const next = highlight.note?.bodyMarkdown ?? "";
    if (highlightIdRef.current !== highlight.id || next !== lastSavedRef.current) {
      highlightIdRef.current = highlight.id;
      lastSavedRef.current = next;
      setDraft(next);
      draftRef.current = next;
    }
  }, [highlight.id, highlight.note?.bodyMarkdown]);

  useEffect(() => {
    if (autoFocusNote) {
      textareaRef.current?.focus();
    }
  }, [autoFocusNote, highlight.id]);

  const flushNote = (id = highlightIdRef.current) => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    const value = draftRef.current;
    if (value === lastSavedRef.current) {
      return;
    }
    lastSavedRef.current = value;
    onNoteChangeRef.current(id, value);
  };

  // Debounced autosave; empty content is sent as "" so the Rust service deletes
  // the Highlight Note row.
  useEffect(() => {
    if (draft === lastSavedRef.current) {
      return;
    }
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
    }
    const highlightId = highlight.id;
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      const value = draftRef.current;
      if (value === lastSavedRef.current) {
        return;
      }
      lastSavedRef.current = value;
      onNoteChangeRef.current(highlightId, value);
    }, NOTE_SAVE_DEBOUNCE_MS);
    return () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [draft, highlight.id]);

  // Flush pending note edits when the popover unmounts (switch highlight,
  // close, delete, or reader teardown).
  useEffect(() => {
    return () => {
      flushNote(highlightIdRef.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleContainerKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      flushNote();
      onClose();
    }
  };

  return (
    <section
      className="highlight-popover"
      role="dialog"
      aria-label="高亮"
      onKeyDown={handleContainerKeyDown}
    >
      <header className="highlight-popover-header">
        <h2>高亮</h2>
        <button
          type="button"
          aria-label="关闭高亮"
          onClick={() => {
            flushNote();
            onClose();
          }}
        >
          关闭
        </button>
      </header>
      {highlight.anchorStatus === "orphaned" ? (
        <p className="orphan-warning" role="alert">
          孤立高亮（Orphaned
          Highlight）：替换 PDF 后无法在新文本中定位此高亮。它不会被自动删除，你可以在此手动删除。
        </p>
      ) : null}
      <blockquote className="highlight-popover-quote">
        {highlight.quoteExact}
      </blockquote>
      {highlight.translationSnapshot ? (
        <div className="highlight-popover-translation">
          <span className="highlight-popover-label">译文快照</span>
          <p>{highlight.translationSnapshot}</p>
        </div>
      ) : null}
      {highlight.note ? null : (
        <p className="field-hint">可附加一条 Highlight Note；清空内容会删除笔记。</p>
      )}
      <div
        className="highlight-color-row"
        role="group"
        aria-label="高亮颜色"
      >
        {HIGHLIGHT_COLOR_KEYS.map((color) => (
          <button
            key={color}
            type="button"
            className={`color-swatch color-${color}`}
            data-color-key={color}
            aria-label={HIGHLIGHT_COLOR_LABELS[color]}
            aria-pressed={highlight.colorKey === color}
            title={HIGHLIGHT_COLOR_LABELS[color]}
            disabled={busy}
            onClick={() => onColorChange(highlight.id, color)}
          />
        ))}
      </div>
      <label className="highlight-note-field">
        <span>Highlight Note</span>
        <textarea
          ref={textareaRef}
          aria-label="Highlight Note"
          value={draft}
          rows={4}
          placeholder="写一条 Highlight Note…"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={() => flushNote()}
        />
      </label>
      <div className="highlight-popover-actions">
        {onAskAi ? (
          <button
            type="button"
            onClick={() => {
              flushNote();
              onAskAi(highlight);
            }}
          >
            问 AI
          </button>
        ) : null}
        <button
          type="button"
          onClick={() => onCopyPageLink(highlight)}
        >
          复制页链接
        </button>
        <button
          type="button"
          className="danger-button"
          disabled={busy}
          onClick={() => {
            flushNote();
            onDelete(highlight.id);
          }}
        >
          删除
        </button>
      </div>
      {statusMessage ? (
        <p className="highlight-popover-status" role="status" aria-live="polite">
          {statusMessage}
        </p>
      ) : null}
      {error ? (
        <p className="inline-error" role="alert">
          {error.message}
        </p>
      ) : null}
    </section>
  );
}
