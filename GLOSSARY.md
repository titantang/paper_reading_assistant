# Paper Reading Assistant

A local macOS tool for reading academic PDFs with immersive translation, highlights, AI explanations, and Obsidian notes.

## Language

**Paper**:
An imported PDF document with a stable identity, metadata, and reading state in the local **Library**.
_Avoid_: Document, file

**Library**:
The app-managed local collection of imported **Papers** and their copied PDF files.
_Avoid_: Vault, folder

**Reading Progress**:
The saved reading position and view state of a **Paper**.
_Avoid_: Bookmark, scroll position

**Text Block**:
A paragraph-level, reading-order unit extracted from one PDF page, with a stable identity, kind, position, and confidence; it is the unit of translation, Reading Flow rendering, and annotation anchoring.
_Avoid_: Paragraph, segment, chunk

**Selection**:
An arbitrary range of text chosen by the user for immediate translation, highlighting, or AI explanation; distinct from a **Text Block**.
_Avoid_: Quote, highlight

**Translation Entry**:
A stored target-language rendering of one **Text Block** for a specific target language, provider, model, and prompt version; source and derived text are kept separate.
_Avoid_: Translation, result

**Translation Mode**:
A rendering view of a **Paper** — Original, Bilingual, or Translated — that only changes presentation and never triggers translation by itself.
_Avoid_: Language mode

**Reading Flow（阅读流）**:
The single-column, centered, variable-height reflowed HTML reading surface used by Bilingual and Translated **Translation Modes**, built from one PDF page's **Text Blocks** in reading order; distinct from Original mode's fixed PDF.js page canvas and from **Translation Mode** itself.
_Avoid_: Overlay, 页内覆盖, mask, translation sidebar

**Provider**:
A configured model endpoint (OpenAI-compatible API, Anthropic, or local Ollama) used for translation or AI explanation.
_Avoid_: Model (when referring to the configured service), engine

**Highlight**:
A user-created annotation anchored to source PDF text, optionally carrying a color, Highlight Note, or AI Excerpts.
_Avoid_: Marker, bookmark

**Highlight Note**:
The user's own Markdown note attached to a single **Highlight**; at most one per **Highlight**.
_Avoid_: Comment, annotation note

**Orphaned Highlight**:
A **Highlight** whose anchor can no longer be matched to source text after its **Paper**'s PDF file is replaced.
_Avoid_: Broken highlight, deleted highlight

**AI Excerpt**:
A saved AI explanation explicitly attached to a **Highlight**, **Selection**, **Text Block**, page, or **Paper**, recording its question, answer, provider/model, and time; distinct from chat history.
_Avoid_: AI note, explanation

**AI Thread**:
A persisted conversation within one **Paper**, anchored to a single **Highlight**, **Selection**, **Text Block**, page, or the **Paper** itself, containing questions and AI answers; separate from any **AI Excerpts** saved from it.
_Avoid_: Chat, session, conversation history

**Paper Note**:
The single Markdown note in the user's Obsidian vault that represents one **Paper**, containing its metadata, highlights, notes, and saved AI excerpts.
_Avoid_: Literature note, export file
