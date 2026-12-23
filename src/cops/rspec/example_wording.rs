use crate::prelude::*;

pub const NAME: &str = "RSpec/ExampleWording";
pub static COP: ExampleWording = ExampleWording;
pub struct ExampleWording;

static SHOULD_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Ashould(?:n't|n’t)?\b").unwrap());
static WILL_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\A(?:will|won't|won’t)\b").unwrap());
static IT_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Ait ").unwrap());
static SHOULDNT_BE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Ashould(?:n't|n’t| not)\b be\b").unwrap());
static SHOULDNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Ashould(?:n't|n’t| not)\b").unwrap());
static WILL_NOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Awill not\b").unwrap());
static WONT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\Awo(?:n't|n’t)\b").unwrap());
static ES_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:o|s|x|ch|sh|z)\z").unwrap());
static IES_SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[^aeou]y\z").unwrap());

fn uppercase(word: &str) -> bool {
    word.to_uppercase() == word
}

/// RuboCop::RSpec::Wording#rewrite
/// `ignores`: None when IgnoredWords is not an Array (`ignores.any?` raises once a word is reached).
fn rewrite(text: &str, ignores: Option<&[String]>, replacements: &Map) -> String {
    for (re, replacement) in [(&*SHOULDNT_BE, "is not"), (&*SHOULDNT, "does not"), (&*WILL_NOT, "does not"), (&*WONT, "does not")] {
        if let Some(m) = re.find(text) {
            let r = if uppercase(m.as_str()) { replacement.to_uppercase() } else { replacement.to_string() };
            return format!("{r}{}", &text[m.end()..]);
        }
    }
    // remove_should_and_pluralize
    let mut words: Vec<String> = text.split([' ', '\t', '\n', '\x0b', '\x0c', '\r']).filter(|w| !w.is_empty()).map(String::from).skip(1).collect();
    for word in words.iter_mut() {
        let ignores = ignores.unwrap_or_else(|| panic!("undefined method 'any?' for IgnoredWords"));
        if ignores.iter().any(|i| i.eq_ignore_ascii_case(word)) {
            continue;
        }
        *word = substitute(word, replacements);
        break;
    }
    words.join(" ")
}

fn substitute(word: &str, replacements: &Map) -> String {
    if let Some(v) = replacements.get(word) {
        return v.as_string().unwrap_or_default();
    }
    let append = |w: &str, suffix: &str| {
        let suffix = if uppercase(w) { suffix.to_uppercase() } else { suffix.to_string() };
        format!("{w}{suffix}")
    };
    if ES_SUFFIX.is_match(word) {
        append(word, "es")
    } else if IES_SUFFIX.is_match(word) {
        let mut chars: Vec<char> = word.chars().collect();
        chars.pop();
        append(&chars.into_iter().collect::<String>(), "ies")
    } else {
        append(word, "s")
    }
}

/// Whether remove_should_and_pluralize, which drops the first word of the literal's source and joins
/// the rest with one space, would cut an escape (`\\` before whitespace) or drop one bracket of a pair
/// in a `%(...)` literal: the string could then end early and its text become code.
fn cuts_source(source: &str, open: &str) -> bool {
    let space = |c: char| matches!(c, ' ' | '\t'..='\r');
    let (left, right) = match open.chars().last() {
        Some('(') => ('(', ')'),
        Some('[') => ('[', ']'),
        Some('{') => ('{', '}'),
        Some('<') => ('<', '>'),
        _ => ('\0', '\0'),
    };
    let (mut escaped, mut first_word, mut depth) = (false, true, 0);
    for c in source.chars() {
        if escaped {
            if space(c) {
                return true;
            }
            escaped = false;
            continue;
        }
        escaped = c == '\\';
        first_word &= !space(c);
        if first_word {
            depth += i32::from(c == left) - i32::from(c == right);
        }
    }
    depth != 0
}

/// `preprocess(message)`: strip, squeeze spaces, downcase.
fn preprocess(s: &str) -> String {
    let t = helpers::ruby_string::strip(s);
    let mut out = String::new();
    let mut prev_space = false;
    for c in t.chars() {
        if c == ' ' && prev_space {
            continue;
        }
        prev_space = c == ' ';
        out.push(c);
    }
    out.to_lowercase()
}

impl Cop for ExampleWording {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // (block (send _ :it ${(str $_) (dstr (str $_) ...)} ...) ...)
        let Some(call) = helpers::rspec::plain_block_call(node) else { return };
        if is_csend(&call) || method_name(&call) != "it" {
            return;
        }
        let Some(desc) = send_args(&call).into_iter().next() else { return };
        if !helpers::rspec::is_str(&desc) && !helpers::rspec::is_dstr(&desc) {
            return;
        }
        let Some(message) = helpers::rspec::str_or_dstr_head(&desc) else { return };
        let (ns, ne) = helpers::rspec::node_range(&desc);
        // docstring: between the delimiters of a delimited_string?, else without the outer characters
        let delimiters = match &desc {
            Node::StringNode { .. } => {
                let s = desc.as_string_node().unwrap();
                s.opening_loc().zip(s.closing_loc())
            }
            _ => desc.as_interpolated_string_node().and_then(|i| i.opening_loc().zip(i.closing_loc())),
        };
        let delimited = delimiters.filter(|_| !is_heredoc(&desc)).map(|(o, c)| (o.end_offset(), c.start_offset()));
        let (ds, de) = delimited.unwrap_or((ns + 1, ne - 1));
        let msg = if SHOULD_PREFIX.is_match(&message) {
            "Do not use should when describing your tests."
        } else if WILL_PREFIX.is_match(&message) {
            "Do not use the future tense when describing your tests."
        } else if IT_PREFIX.is_match(&message) {
            "Do not repeat 'it' when describing your tests."
        } else {
            let text = helpers::rspec::dstr_value(&desc);
            let disallowed = match cx.cfg.get("DisallowedExamples") {
                Some(Value::Seq(items)) => items.iter().filter_map(|v| v.as_string()).any(|e| preprocess(&e) == preprocess(&text)),
                None => false,
                // `examples.map!`: a String raises (a cop error).
                Some(_) => panic!("undefined method 'map!' for DisallowedExamples"),
            };
            if disallowed {
                cx.add_with(ds, de, "Your example description is insufficient.", false);
            }
            return;
        };
        if is_heredoc(&desc) {
            cx.add_fix(ds, de, msg, |_| {});
            return;
        }
        let text = match delimited {
            Some((s, e)) => cx.src.slice(s, e).to_string(),
            None => helpers::rspec::dstr_value(&desc),
        };
        let replacement = if SHOULD_PREFIX.is_match(&text) || WILL_PREFIX.is_match(&text) {
            let ignores = matches!(cx.cfg.get("IgnoredWords"), None | Some(Value::Seq(_))).then(|| cx.cfg.strings("IgnoredWords"));
            let custom = cx.cfg.get("CustomTransform").and_then(Value::as_map).cloned().unwrap_or_default();
            rewrite(&text, ignores.as_deref(), &custom)
        } else {
            IT_PREFIX.replace(&text, "").into_owned()
        };
        // Deliberate difference: withheld where the text would not stay inside the literal.
        let inert = match delimited {
            None => helpers::rspec::docstring_inert(&desc),
            Some((s, _)) => {
                let splits = (SHOULD_PREFIX.is_match(&text) || WILL_PREFIX.is_match(&text))
                    && ![&*SHOULDNT_BE, &*SHOULDNT, &*WILL_NOT, &*WONT].iter().any(|re| re.is_match(&text));
                !(splits && cuts_source(&text, cx.src.slice(ns, s)))
            }
        };
        if !inert {
            cx.add_withheld_fix(ds, de, msg);
            return;
        }
        cx.add_fix(ds, de, msg, |c| c.replace(ds, de, &replacement));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cuts_source() {
        for (source, open, cut) in [
            (r"should foo \ ", "\"", true),
            ("should foo \\\n bar", "\"", true),
            ("should \\\"q\\\" x", "\"", false),
            (r"should a\\ b", "\"", false),
            ("should(a b) c", "%(", true),
            ("should(a) b", "%(", false),
            ("should(a b) c", "\"", false),
        ] {
            assert_eq!(super::cuts_source(source, open), cut, "{open}{source}");
        }
    }
}
