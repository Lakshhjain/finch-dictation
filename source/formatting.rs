//! Optional English dictation commands. Process only the final transcript, never
//! tentative words or individual audio chunks. Commands only produce text.

fn token(s: &str) -> String {
    s.trim_matches(['.', ',', '?', '!', ':', ';'])
        .to_ascii_lowercase()
}

pub(super) fn spoken(text: &str) -> String {
    let mut words = text.split_whitespace().peekable();
    let mut out = String::with_capacity(text.len());
    let mut capitalize = false;
    let mut changed = false;
    while let Some(word) = words.next() {
        let first = token(word);
        let next = words.peek().map(|w| token(w)).unwrap_or_default();
        let command = match (first.as_str(), next.as_str()) {
            ("comma", _) => Some(","),
            ("full", "stop") => Some("."),
            ("question", "mark") => Some("?"),
            ("exclamation", "mark" | "point") => Some("!"),
            ("new", "line") => Some("\r\n"),
            ("new", "paragraph") => Some("\r\n\r\n"),
            _ => None,
        };
        if let Some(mark) = command {
            if first != "comma" {
                words.next();
            }
            changed = true;
            if mark.starts_with('\r') {
                // Keep the sentence ending, drop a comma added at a breath.
                if out.ends_with(',') {
                    out.pop();
                }
            } else if out.ends_with(['.', ',', '!', '?', ';', ':']) {
                out.pop();
            }
            out.push_str(mark);
            capitalize = mark != ",";
        } else {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            let start = out.len();
            out.push_str(word);
            if capitalize {
                if let Some(c) = out.get_mut(start..start + 1) {
                    c.make_ascii_uppercase();
                }
                capitalize = false;
            }
        }
    }
    if changed && !out.trim().is_empty() {
        out
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_replace_automatic_punctuation() {
        assert_eq!(
            spoken("Hi, comma everyone full stop. are we set question mark?"),
            "Hi, everyone. Are we set?"
        );
        assert_eq!(
            spoken("Ready exclamation point, go exclamation mark."),
            "Ready! Go!"
        );
        assert_eq!(
            spoken("One, new line two. NEW paragraph, café."),
            "One\r\nTwo.\r\n\r\nCafé."
        );
    }
    #[test]
    fn leave_unrelated_words_alone() {
        assert_eq!(
            spoken("A new linearly ordered command."),
            "A new linearly ordered command."
        );
        assert_eq!(
            spoken("A   new paragraphing rule."),
            "A   new paragraphing rule."
        );
        assert_eq!(spoken("new line"), "new line");
        assert_eq!(spoken("Go full stop 日本語"), "Go. 日本語");
    }
}
