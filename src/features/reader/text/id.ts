/**
 * Stable Text Block identifiers and ID-keyed LLM response mapping.
 *
 * A Block ID is composed from page index + block index + content hash, so it
 * survives re-rendering and is never based on array position in model output.
 */

const FNV_OFFSET_BASIS = 0xcbf29ce484222325n;
const FNV_PRIME = 0x100000001b3n;
const MASK_64 = (1n << 64n) - 1n;

function utf8Bytes(text: string): number[] {
  if (typeof TextEncoder !== "undefined") {
    return Array.from(new TextEncoder().encode(text));
  }
  const bytes: number[] = [];
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    if (code < 0x80) {
      bytes.push(code);
    } else if (code < 0x800) {
      bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else {
      bytes.push(
        0xe0 | (code >> 12),
        0x80 | ((code >> 6) & 0x3f),
        0x80 | (code & 0x3f),
      );
    }
  }
  return bytes;
}

/** Deterministic 64-bit FNV-1a content hash rendered as 16 lowercase hex chars. */
export function contentHash(text: string): string {
  let hash = FNV_OFFSET_BASIS;
  for (const byte of utf8Bytes(text)) {
    hash ^= BigInt(byte);
    hash = (hash * FNV_PRIME) & MASK_64;
  }
  return hash.toString(16).padStart(16, "0");
}

/** `p<pageIndex>-b<blockIndex>-<contentHash>` */
export function makeBlockId(
  pageIndex: number,
  blockIndex: number,
  content: string,
): string {
  return `p${pageIndex}-b${blockIndex}-${contentHash(content)}`;
}

export interface BlockResponseEntry {
  blockId: string;
  text: string;
}

export interface BlockResponseMapping {
  /** Successfully validated responses keyed by stable Block ID. */
  byBlockId: Record<string, string>;
  missingBlockIds: string[];
  duplicateBlockIds: string[];
  unknownBlockIds: string[];
}

/**
 * Map LLM batch output to Text Blocks strictly by `blockId` (never by array
 * position). Missing, duplicate, and unknown IDs are reported so the caller
 * can retry only the problematic blocks.
 */
export function mapBlockResponsesById(
  blocks: readonly { id: string }[],
  responses: readonly BlockResponseEntry[],
): BlockResponseMapping {
  const expectedIds = new Set(blocks.map((block) => block.id));
  const byBlockId: Record<string, string> = {};
  const duplicateBlockIds: string[] = [];
  const unknownBlockIds: string[] = [];
  const seen = new Set<string>();

  for (const response of responses) {
    if (!expectedIds.has(response.blockId)) {
      if (!unknownBlockIds.includes(response.blockId)) {
        unknownBlockIds.push(response.blockId);
      }
      continue;
    }
    if (seen.has(response.blockId)) {
      if (!duplicateBlockIds.includes(response.blockId)) {
        duplicateBlockIds.push(response.blockId);
      }
      continue;
    }
    seen.add(response.blockId);
    byBlockId[response.blockId] = response.text;
  }

  const missingBlockIds = blocks
    .map((block) => block.id)
    .filter((id) => !seen.has(id));

  return { byBlockId, missingBlockIds, duplicateBlockIds, unknownBlockIds };
}
