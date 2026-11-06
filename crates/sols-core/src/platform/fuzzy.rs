//! Fuzzy text matching for OCR output.

/// Lowercase and collapse whitespace.
pub fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Normalized Levenshtein similarity (0..1) of the normalized strings.
pub fn ratio(a: &str, b: &str) -> f64 {
    strsim::normalized_levenshtein(&normalize(a), &normalize(b))
}

/// Best similarity of `target` against any window of the same length inside `text`.
pub fn partial_ratio(text: &str, target: &str) -> f64 {
    let t: Vec<char> = normalize(text).chars().collect();
    let g: Vec<char> = normalize(target).chars().collect();
    if g.is_empty() {
        return 0.0;
    }
    if t.len() <= g.len() {
        return ratio(text, target);
    }
    let gs: String = g.iter().collect();
    let mut best: f64 = 0.0;
    for i in 0..=(t.len() - g.len()) {
        let w: String = t[i..i + g.len()].iter().collect();
        best = best.max(strsim::normalized_levenshtein(&w, &gs));
        if best >= 0.999 {
            break;
        }
    }
    best
}

/// Best score of `target` against 1..=`max_join` consecutive OCR lines (OCR splits lines oddly).
pub fn best_line_score(text: &str, target: &str, max_join: usize) -> f64 {
    let lines: Vec<String> = text.lines().map(normalize).filter(|l| !l.is_empty()).collect();
    let target_c = compact(target);
    let mut best: f64 = 0.0;
    for start in 0..lines.len() {
        for len in 1..=max_join.max(1) {
            if start + len > lines.len() {
                break;
            }
            let joined = lines[start..start + len].join(" ");
            if !target_c.is_empty() && compact(&joined).contains(&target_c) {
                return 1.0;
            }
            best = best.max(partial_ratio(&joined, target));
        }
    }
    best
}

pub fn contains_fuzzy(text: &str, needle: &str, threshold: f64) -> bool {
    best_line_score(text, needle, 4) >= threshold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        let text = "[Server]: someone rolled X\n[Merchant]: Jester has arrived\non the island!!";
        assert!(contains_fuzzy(text, "[Merchant]: Jester has arrived on the island!!", 0.8));
        assert!(!contains_fuzzy(text, "[Merchant]: Mari has arrived on the island...", 0.95));
        assert!(contains_fuzzy("Portable Crack", "portable crack", 0.9));
        assert!(contains_fuzzy("Portab1e Crack", "portable crack", 0.8));
        assert!(ratio("abc", "abc") > 0.99);
    }
}
