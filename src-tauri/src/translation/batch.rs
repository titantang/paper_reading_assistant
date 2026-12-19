//! Deterministic translation batch planning.
//!
//! Target: 8–20 short blocks or roughly 2–4k estimated input tokens per
//! Provider request (AC-TRN-05). When a trailing batch would fall below the
//! minimum block count, blocks are rebalanced from the previous batch so short
//! blocks are not sent one-by-one. Oversized blocks are always sent alone.

pub const MIN_BATCH_BLOCKS: usize = 8;
pub const MAX_BATCH_BLOCKS: usize = 20;
pub const MAX_BATCH_INPUT_TOKENS: usize = 4_000;

/// Rough deterministic token estimate (ASCII ~4 chars/token, non-ASCII ~1/token).
pub fn estimate_tokens(text: &str) -> usize {
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    let estimate = ascii.div_ceil(4) + non_ascii;
    if text.trim().is_empty() {
        0
    } else {
        estimate.max(1)
    }
}

#[derive(Debug, Clone, Copy)]
struct BatchCandidate {
    tokens: usize,
}

fn range_tokens(blocks: &[BatchCandidate], start: usize, end: usize) -> usize {
    blocks[start..end].iter().map(|b| b.tokens).sum()
}

/// Plan batches as index ranges into `texts` (in reading order).
pub fn plan_batches(texts: &[&str]) -> Vec<(usize, usize)> {
    plan_batches_for_tokens(&texts.iter().map(|t| estimate_tokens(t)).collect::<Vec<_>>())
}

fn plan_batches_for_tokens(token_counts: &[usize]) -> Vec<(usize, usize)> {
    let count = token_counts.len();
    if count == 0 {
        return Vec::new();
    }
    let blocks: Vec<BatchCandidate> = token_counts
        .iter()
        .map(|tokens| BatchCandidate { tokens: *tokens })
        .collect();

    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut start = 0usize;
    while start < count {
        let mut end = start;
        let mut tokens = 0usize;
        while end < count && end - start < MAX_BATCH_BLOCKS {
            let next = blocks[end].tokens;
            if end > start && tokens + next > MAX_BATCH_INPUT_TOKENS {
                break;
            }
            tokens += next;
            end += 1;
            if tokens >= MAX_BATCH_INPUT_TOKENS {
                break;
            }
        }
        if end == start {
            end = start + 1;
        }
        ranges.push((start, end));
        start = end;
    }

    // Rebalance a small trailing batch against its predecessor when the total
    // block count could satisfy the minimum batch size.
    if count >= MIN_BATCH_BLOCKS {
        while let Some(&(last_start, last_end)) = ranges.last() {
            let last_len = last_end - last_start;
            if last_len >= MIN_BATCH_BLOCKS || ranges.len() < 2 {
                break;
            }
            let prev_index = ranges.len() - 2;
            let (prev_start, prev_end) = ranges[prev_index];
            let prev_len = prev_end - prev_start;
            let combined_tokens =
                range_tokens(&blocks, prev_start, last_end);
            let prev_is_oversized = prev_len == 1 && blocks[prev_start].tokens > MAX_BATCH_INPUT_TOKENS;
            if prev_is_oversized {
                break;
            }
            if prev_len + last_len <= MAX_BATCH_BLOCKS
                && combined_tokens <= MAX_BATCH_INPUT_TOKENS
            {
                ranges.pop();
                ranges[prev_index] = (prev_start, last_end);
                continue;
            }
            let needed = MIN_BATCH_BLOCKS - last_len;
            if prev_len <= MIN_BATCH_BLOCKS {
                break;
            }
            let movable = (prev_len - MIN_BATCH_BLOCKS).min(needed);
            if movable == 0 {
                break;
            }
            let new_prev_end = prev_end - movable;
            let last_tokens = range_tokens(&blocks, last_start, last_end);
            let moved_tokens = range_tokens(&blocks, new_prev_end, prev_end);
            if last_tokens + moved_tokens > MAX_BATCH_INPUT_TOKENS {
                break;
            }
            ranges[prev_index] = (prev_start, new_prev_end);
            let last_index = ranges.len() - 1;
            ranges[last_index] = (new_prev_end, last_end);
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_eight_to_twenty_short_blocks() {
        let short = "short block";
        let texts8 = vec![short; 8];
        assert_eq!(plan_batches(&texts8), vec![(0, 8)]);

        let texts20 = vec![short; 20];
        assert_eq!(plan_batches(&texts20), vec![(0, 20)]);

        let texts45 = vec![short; 45];
        let batches = plan_batches(&texts45);
        assert!(batches.len() >= 3);
        for (start, end) in &batches {
            let len = end - start;
            assert!(
                (MIN_BATCH_BLOCKS..=MAX_BATCH_BLOCKS).contains(&len),
                "{batches:?}"
            );
        }
        assert_eq!(batches.first().unwrap().0, 0);
        assert_eq!(batches.last().unwrap().1, 45);
        for pair in batches.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
    }

    #[test]
    fn rebalances_twenty_one_and_splits_on_token_budget() {
        let texts21 = vec!["a"; 21];
        let batches = plan_batches(&texts21);
        assert_eq!(batches.len(), 2);
        assert!(batches.iter().all(|(s, e)| {
            let len = e - s;
            (MIN_BATCH_BLOCKS..=MAX_BATCH_BLOCKS).contains(&len)
        }));

        let long_text: String = "word ".repeat(900); // roughly 1125 tokens
        let texts10: Vec<&str> = vec![long_text.as_str(); 10];
        let batches = plan_batches(&texts10);
        assert!(batches.len() >= 3);
        for (start, end) in &batches {
            let tokens: usize = texts10[*start..*end]
                .iter()
                .map(|t| estimate_tokens(t))
                .sum();
            let len = end - start;
            assert!(len <= MAX_BATCH_BLOCKS);
            if len > 1 {
                assert!(tokens <= MAX_BATCH_INPUT_TOKENS, "tokens {tokens}");
            }
        }
    }

    #[test]
    fn oversized_single_block_is_sent_alone() {
        let huge = "word ".repeat(20_000);
        let texts = vec!["short", huge.as_str(), "short"];
        let batches = plan_batches(&texts);
        assert_eq!(batches, vec![(0, 1), (1, 2), (2, 3)]);
    }
}
