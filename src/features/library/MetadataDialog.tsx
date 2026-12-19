import { useEffect, useState, type FormEvent } from "react";
import type { AppErrorEnvelope, PaperMetadata } from "./types";

interface MetadataDialogProps {
  heading: string;
  confirmLabel: string;
  initialMetadata: PaperMetadata;
  error: AppErrorEnvelope | null;
  submitting: boolean;
  onSubmit: (metadata: PaperMetadata) => void;
  onCancel: () => void;
}

export function MetadataDialog({
  heading,
  confirmLabel,
  initialMetadata,
  error,
  submitting,
  onSubmit,
  onCancel,
}: MetadataDialogProps) {
  const [title, setTitle] = useState(initialMetadata.title);
  const [authorsText, setAuthorsText] = useState(
    initialMetadata.authors.join("\n"),
  );
  const [yearText, setYearText] = useState(
    initialMetadata.year === null ? "" : String(initialMetadata.year),
  );
  const [venue, setVenue] = useState(initialMetadata.venue ?? "");
  const [doi, setDoi] = useState(initialMetadata.doi ?? "");
  const [arxiv, setArxiv] = useState(initialMetadata.arxiv ?? "");
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onCancel();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onCancel]);

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setLocalError(null);

    const trimmedTitle = title.trim();
    if (!trimmedTitle) {
      setLocalError("标题不能为空");
      return;
    }

    let year: number | null = null;
    const trimmedYear = yearText.trim();
    if (trimmedYear !== "") {
      if (!/^\d{1,4}$/.test(trimmedYear)) {
        setLocalError("年份必须是数字（1–9999）");
        return;
      }
      const parsed = Number(trimmedYear);
      if (!Number.isInteger(parsed) || parsed < 1 || parsed > 9999) {
        setLocalError("年份必须在 1 到 9999 之间");
        return;
      }
      year = parsed;
    }

    const nullable = (value: string) => {
      const trimmed = value.trim();
      return trimmed === "" ? null : trimmed;
    };

    onSubmit({
      title: trimmedTitle,
      authors: authorsText
        .split(/[\n;]+/)
        .map((author) => author.trim())
        .filter(Boolean),
      year,
      venue: nullable(venue),
      doi: nullable(doi),
      arxiv: nullable(arxiv),
    });
  };

  const errorMessage = localError ?? error?.message ?? null;

  return (
    <div className="dialog-backdrop">
      <div
        className="metadata-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="metadata-dialog-title"
      >
        <h2 id="metadata-dialog-title">{heading}</h2>
        <form onSubmit={handleSubmit}>
          <div className="form-field">
            <label htmlFor="metadata-title">标题</label>
            <input
              id="metadata-title"
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              autoFocus
              disabled={submitting}
            />
          </div>
          <div className="form-field">
            <label htmlFor="metadata-authors">作者</label>
            <textarea
              id="metadata-authors"
              value={authorsText}
              onChange={(event) => setAuthorsText(event.target.value)}
              rows={3}
              aria-describedby="metadata-authors-hint"
              disabled={submitting}
            />
            <p id="metadata-authors-hint" className="field-hint">
              每行一位作者，或用分号分隔
            </p>
          </div>
          <div className="form-row">
            <div className="form-field">
              <label htmlFor="metadata-year">年份</label>
              <input
                id="metadata-year"
                value={yearText}
                onChange={(event) => setYearText(event.target.value)}
                inputMode="numeric"
                disabled={submitting}
              />
            </div>
            <div className="form-field">
              <label htmlFor="metadata-venue">Venue</label>
              <input
                id="metadata-venue"
                value={venue}
                onChange={(event) => setVenue(event.target.value)}
                disabled={submitting}
              />
            </div>
          </div>
          <div className="form-row">
            <div className="form-field">
              <label htmlFor="metadata-doi">DOI</label>
              <input
                id="metadata-doi"
                value={doi}
                onChange={(event) => setDoi(event.target.value)}
                disabled={submitting}
              />
            </div>
            <div className="form-field">
              <label htmlFor="metadata-arxiv">arXiv</label>
              <input
                id="metadata-arxiv"
                value={arxiv}
                onChange={(event) => setArxiv(event.target.value)}
                disabled={submitting}
              />
            </div>
          </div>
          {errorMessage ? (
            <p className="form-error" role="alert">
              {errorMessage}
            </p>
          ) : null}
          <div className="dialog-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={onCancel}
              disabled={submitting}
            >
              取消
            </button>
            <button type="submit" className="primary-button" disabled={submitting}>
              {submitting ? "保存中…" : confirmLabel}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
