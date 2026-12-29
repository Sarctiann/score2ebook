//! Auditable text-layer repair for book-mode prose blocks.
//!
//! Only `page.text` blocks of prose-like kinds are inspected. Every change is
//! recorded on the page with the original string and the rules that fired; the
//! source PDF is never modified.

use anyhow::Result;

use crate::model::{BlockKind, Page, PageTextRepair, RepairedText, TextBlock, TextRepairRule};

/// Repairs every eligible block on the page and records the changes.
///
/// Running this again is idempotent: blocks already present in the audit record
/// are left alone so a recorded `original`/`repaired` pair is never overwritten.
pub fn repair_page(page: &mut Page) {
    let mut record = page.text_repair.take().unwrap_or(PageTextRepair {
        version: 1,
        blocks: Vec::new(),
    });
    repair_blocks_into(&mut page.text, &mut record);
    page.text_repair = if record.blocks.is_empty() {
        None
    } else {
        Some(record)
    };
}

/// Repairs a fresh block list and returns the audit record when anything
/// changed. Used by the book pipeline before heading classification.
pub(crate) fn repair_blocks(blocks: &mut [TextBlock]) -> Option<PageTextRepair> {
    let mut record = PageTextRepair {
        version: 1,
        blocks: Vec::new(),
    };
    repair_blocks_into(blocks, &mut record);
    if record.blocks.is_empty() {
        None
    } else {
        Some(record)
    }
}

/// Restores the recorded original text of one block. The audit record stays in
/// place.
pub fn restore_original(page: &mut Page, block_id: u32) -> Result<()> {
    let original = {
        let Some(record) = page.text_repair.as_ref() else {
            anyhow::bail!("page has no text repair record");
        };
        let Some(entry) = record.blocks.iter().find(|entry| entry.block == block_id) else {
            anyhow::bail!("no text repair record for block {block_id}");
        };
        entry.original.clone()
    };
    let Some(block) = page.text.iter_mut().find(|block| block.id == block_id) else {
        anyhow::bail!("block {block_id} is not on the page");
    };
    block.text = original;
    Ok(())
}

fn repair_blocks_into(blocks: &mut [TextBlock], record: &mut PageTextRepair) {
    for block in blocks {
        if !is_repairable(block.kind) {
            continue;
        }
        if record.blocks.iter().any(|entry| entry.block == block.id) {
            continue;
        }
        let original = block.text.clone();
        let repair = repair_text(&original);
        if repair.text == original {
            continue;
        }
        block.text = repair.text.clone();
        record.blocks.push(RepairedText {
            block: block.id,
            original,
            repaired: repair.text,
            rules: repair.rules,
        });
    }
}

fn is_repairable(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Prose
            | BlockKind::Heading
            | BlockKind::Subheading
            | BlockKind::ListItem
            | BlockKind::Note
            | BlockKind::Footnote
            | BlockKind::Caption
    )
}

struct Repair {
    text: String,
    rules: Vec<TextRepairRule>,
}

fn repair_text(input: &str) -> Repair {
    let mut rules = Vec::new();
    let (decoded, ligature_changed) = replace_ligatures(input);
    if ligature_changed {
        rules.push(TextRepairRule::Ligature);
    }
    let (spaced, space_changed) = insert_missing_spaces(&decoded);
    if space_changed {
        rules.push(TextRepairRule::MissingSpace);
    }
    Repair {
        text: spaced,
        rules,
    }
}

fn replace_ligatures(input: &str) -> (String, bool) {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut changed = false;
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if let Some(expansion) = ligature_expansion(ch) {
            out.push_str(expansion);
            changed = true;
            index += 1;
            continue;
        }
        // UTF-8-as-CP1252 mojibake of a ligature: `ï¬` plus the third byte of
        // the ligature's UTF-8 sequence. Anything that does not decode back to
        // a ligature code point is left untouched.
        if ch == 'ï' && chars.get(index + 1) == Some(&'¬') {
            if let Some(&third) = chars.get(index + 2) {
                if let Some(byte) = cp1252_byte(third) {
                    let bytes = [0xEF, 0xAC, byte];
                    if let Ok(decoded) = std::str::from_utf8(&bytes) {
                        let mut decoded_chars = decoded.chars();
                        if let (Some(decoded_char), None) =
                            (decoded_chars.next(), decoded_chars.next())
                        {
                            if let Some(expansion) = ligature_expansion(decoded_char) {
                                out.push_str(expansion);
                                changed = true;
                                index += 3;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        out.push(ch);
        index += 1;
    }
    (out, changed)
}

fn ligature_expansion(ch: char) -> Option<&'static str> {
    match ch {
        '\u{FB00}' => Some("ff"),
        '\u{FB01}' => Some("fi"),
        '\u{FB02}' => Some("fl"),
        '\u{FB03}' => Some("ffi"),
        '\u{FB04}' => Some("ffl"),
        '\u{FB05}' => Some("st"),
        '\u{FB06}' => Some("st"),
        _ => None,
    }
}

fn cp1252_byte(ch: char) -> Option<u8> {
    let code = ch as u32;
    if code <= 0xFF {
        return Some(code as u8);
    }
    Some(match ch {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        _ => return None,
    })
}

fn insert_missing_spaces(input: &str) -> (String, bool) {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 8);
    let mut changed = false;
    for (index, &ch) in chars.iter().enumerate() {
        out.push(ch);
        let after_punctuation = if matches!(ch, '.' | '!' | '?' | ',' | ';' | ':') {
            match (
                chars.get(index + 1),
                index.checked_sub(1).and_then(|prev| chars.get(prev)),
            ) {
                (Some(&next), Some(&prev))
                    if next.is_alphabetic()
                        && !prev.is_whitespace()
                        && !matches!(prev, '.' | ',' | ';' | ':' | '!' | '?') =>
                {
                    should_insert_space(&chars, index, ch, prev, next)
                }
                _ => false,
            }
        } else {
            false
        };
        let after_dotted_number = !after_punctuation
            && chars
                .get(index + 1)
                .is_some_and(|next| next.is_uppercase() && next.is_alphabetic())
            && ends_with_dotted_number(&chars, index)
            && !token_is_protected(&chars, index);
        if after_punctuation || after_dotted_number {
            out.push(' ');
            changed = true;
        }
    }
    (out, changed)
}

/// True when `chars[..=index]` ends a dotted section number such as `1.7.4`.
fn ends_with_dotted_number(chars: &[char], index: usize) -> bool {
    if !chars[index].is_ascii_digit() {
        return false;
    }
    let mut start = index + 1;
    while start > 0 && (chars[start - 1].is_ascii_digit() || chars[start - 1] == '.') {
        start -= 1;
    }
    if start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '.') {
        return false;
    }
    let prefix: String = chars[start..=index].iter().collect();
    let groups: Vec<&str> = prefix.split('.').collect();
    groups.len() >= 3
        && groups
            .iter()
            .all(|group| !group.is_empty() && group.chars().all(|ch| ch.is_ascii_digit()))
}

fn should_insert_space(chars: &[char], index: usize, ch: char, prev: char, next: char) -> bool {
    if token_is_protected(chars, index) {
        return false;
    }
    match ch {
        '.' => {
            // Lowercase right after a dot is usually a domain, file name or
            // identifier; keep it intact and only repair clear sentence breaks.
            if next.is_ascii_lowercase() {
                return false;
            }
            let (word, word_start) = preceding_word(chars, index);
            let single_letter = word.chars().count() == 1
                && word.chars().all(|c| c.is_alphabetic())
                && (word_start == 0
                    || chars[word_start - 1].is_whitespace()
                    || matches!(chars[word_start - 1], '(' | '[' | '"' | '¿' | '¡'));
            if single_letter || is_abbreviation(&word) {
                return false;
            }
            true
        }
        ',' | ';' | ':' => {
            // Time, ratio, decimal and code-like joins do not take a space.
            if prev.is_ascii_digit() && next.is_ascii_digit() {
                return false;
            }
            if ch == ':' && index > 0 && chars[index - 1] == ':' {
                return false;
            }
            if ch == ':' && is_compound_colon(chars, index) {
                return false;
            }
            true
        }
        _ => true,
    }
}

fn preceding_word(chars: &[char], dot_index: usize) -> (String, usize) {
    let mut start = dot_index;
    while start > 0 && chars[start - 1].is_alphanumeric() {
        start -= 1;
    }
    (chars[start..dot_index].iter().collect(), start)
}

fn following_word(chars: &[char], from: usize) -> String {
    let mut end = from;
    while end < chars.len() && chars[end].is_alphanumeric() {
        end += 1;
    }
    chars[from..end].iter().collect()
}

/// `CS:APP` and `chap:top` join two words of the same case class: that is a
/// compound name or notation, never a sentence break that lost its space.
fn is_compound_colon(chars: &[char], index: usize) -> bool {
    let (before, _) = preceding_word(chars, index);
    let after = following_word(chars, index + 1);
    if before.is_empty() || after.is_empty() {
        return false;
    }
    let all_upper = !before.chars().any(|c| c.is_ascii_lowercase())
        && !after.chars().any(|c| c.is_ascii_lowercase());
    let all_lower = before
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && after
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    all_upper || all_lower
}

fn is_abbreviation(word: &str) -> bool {
    let folded = word.to_ascii_lowercase();
    matches!(
        folded.as_str(),
        "fig"
            | "no"
            | "vol"
            | "ch"
            | "sec"
            | "eq"
            | "cf"
            | "al"
            | "etc"
            | "vs"
            | "mr"
            | "mrs"
            | "ms"
            | "dr"
            | "st"
            | "pp"
            | "p"
    )
}

fn token_is_protected(chars: &[char], index: usize) -> bool {
    let mut start = index;
    while start > 0 && !chars[start - 1].is_whitespace() {
        start -= 1;
    }
    let mut end = index + 1;
    while end < chars.len() && !chars[end].is_whitespace() {
        end += 1;
    }
    let token: String = chars[start..end].iter().collect();
    let lower = token.to_ascii_lowercase();
    lower.contains("://")
        || token.contains('@')
        || lower.starts_with("www.")
        || token.contains('/')
        || token.contains('\\')
        || token.contains("::")
        || token.contains('_')
        || token.contains('=')
}
