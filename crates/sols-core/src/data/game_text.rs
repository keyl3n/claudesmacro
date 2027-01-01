//! What OCR makes of the game's font, the same way every time.

/// "Lucl<y" is "Lucky": the k comes out as two characters.
pub fn fix_k(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '<' && out.ends_with(['l', 'I', '1', '|']) {
            out.pop();
            out.push('k');
        } else {
            out.push(c);
        }
    }
    out
}

/// The digit that a character stands for where only a number makes sense ("IO" is 10, "aoo" is 300).
pub fn digit(c: char) -> Option<char> {
    Some(match c {
        '0'..='9' => c,
        'o' | 'O' => '0',
        'l' | 'I' | 'i' | 'T' => '1',
        'a' => '3',
        's' | 'S' => '5',
        'B' | 'ø' | 'Ø' => '8',
        'g' => '9',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_back_the_k() {
        assert_eq!(fix_k("LucI<y Lucl<y Luc1<y Luc|<y"), "Lucky Lucky Lucky Lucky");
        assert_eq!(fix_k("Breol<through"), "Breokthrough");
        assert_eq!(fix_k("a < b, Lucky <3"), "a < b, Lucky <3");
    }
}
