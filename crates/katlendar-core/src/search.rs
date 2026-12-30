//! Finding a few words in the names of things: letters match whatever
//! their case and accents, so "le" finds "Ngày lễ".

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization as _};

/// `text` as it is compared: small letters without their accents.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .map(|c| match c {
            // typed with a straight apostrophe, shown with a curly one
            '’' => '\'',
            // letters with a stroke, which are no letter and an accent
            'đ' | 'ð' => 'd',
            'ø' => 'o',
            'ł' => 'l',
            'ħ' => 'h',
            'ı' => 'i',
            c => c,
        })
        .collect()
}

/// The words of a query.
pub fn search_words(q: &str) -> Vec<String> {
    plain(q).split_whitespace().map(String::from).collect()
}

/// Whether every one of [`search_words`] appears somewhere in `texts`.
pub fn search_hit(words: &[String], texts: &[&str]) -> bool {
    let hay = plain(&texts.join(" "));
    words.iter().all(|w| hay.contains(w.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_accents_do_not_matter() {
        let hit = |q: &str, text: &str| search_hit(&search_words(q), &[text]);
        for q in ["ngay le", "NGÀY LỄ", "viet", "o viet nam", "nam  lễ", ""] {
            assert!(hit(q, "Ngày lễ ở Việt Nam"), "{q}");
        }
        assert!(hit("da lat", "Đà Lạt") && hit("Đà", "da nang"));
        assert!(hit("smorrebrod", "Smørrebrød") && hit("lodz", "Łódź"));
        assert!(hit("today's", "Today’s plan"));
        // the same letters written in two ways
        assert!(hit("caf\u{e9}", "Cafe\u{301}"));
        assert!(!hit("ngay tet", "Ngày lễ ở Việt Nam"));
    }

    #[test]
    fn words_may_be_in_different_texts() {
        let words = search_words("family sam");
        assert!(search_hit(&words, &["Family", "sam@example.com"]));
        assert!(!search_hit(&words, &["Family", "kim@example.com"]));
    }
}
