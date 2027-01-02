use crate::directives::DIRECTIVE;
use crate::prelude::*;
use helpers::line_length_help::{find_excessive_range, last_match, last_uri, uri_regex};

pub const NAME: &str = "Layout/LineLength";
pub static COP: LineLength = LineLength;
pub struct LineLength;

static QUALIFIED_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:[A-Z][A-Za-z0-9_]*::)+[A-Za-z_][A-Za-z0-9_]*\b").unwrap());
static RBS_ANNOTATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:#:|#\[.+\]|#\|)").unwrap());
/// `ESCAPE_SEQUENCE_TAIL`, its look-behind written as a consumed character.
static ESCAPE_SEQUENCE_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^\\])(?:\\\\)*(\\(?:(?:[MC]-|c)\\)*(?:u\{[0-9a-f ]*|u[0-9a-f]{0,4}|x[0-9a-f]{0,2}|[0-7]{0,3}|[MC]-?|c)?)$")
        .unwrap()
});

struct Settings {
    /// `cop_config['Max']`, an Integer or a Float: compared with lengths and columns as it is.
    max: Num,
    tab_width: usize,
    /// Lengths are bytes (`Source::binary`).
    binary: bool,
}

impl Settings {
    fn indentation_difference(&self, line: &str) -> usize {
        if self.tab_width == 0 {
            return 0;
        }
        // `line.index(/[^\t]/) || 0`: a line made only of tabs is not widened.
        line.bytes().position(|b| b != b'\t').unwrap_or(0) * (self.tab_width - 1)
    }

    fn line_length(&self, line: &str) -> usize {
        crate::source::char_len(self.binary, line) + self.indentation_difference(line)
    }

    /// LineLengthHelp#find_excessive_range, in character columns.
    fn excessive_range(&self, line: &str, last: Option<(usize, usize)>) -> Option<(usize, usize)> {
        find_excessive_range(self.binary, line, last, self.max.f64(), self.indentation_difference(line))
    }

    /// `highlight_start`: `[max - indentation_difference(line), 0].max`. With a Float `Max` that
    /// is a Float, and `source_range` over a Float range raises (`Range#size`: can't iterate from
    /// Float), a cop error for the file.
    fn highlight_start(&self, line: &str) -> usize {
        let diff = self.indentation_difference(line);
        match self.max {
            Num::Int(m) => (m - diff as i64).max(0) as usize,
            Num::Float(m) if m - diff as f64 >= 0.0 => panic!("can't iterate from Float"),
            Num::Float(_) => 0,
        }
    }

    /// `format(MSG, length:, max:)`: `%d` truncates a Float `Max`.
    fn message(&self, len: usize) -> String {
        format!("Line is too long. [{len}/{}]", self.max.to_i())
    }
}

/// Per-file state: where each line could be broken (CheckLineBreakable), and endless methods.
#[derive(Default)]
struct Breakable {
    init: bool,
    /// 0-based line index to the break range (the line break is inserted before it).
    by_line: std::collections::HashMap<usize, (usize, usize)>,
    /// 0-based line index to the string broken there (`SplitStrings`).
    strings: std::collections::HashMap<usize, SplitString>,
    /// 0-based line index of an endless method definition to its multiline rewrite (range, replacement), if correctable.
    endless: std::collections::HashMap<usize, Option<(usize, usize, String)>>,
    /// `heredoc_openers`: (line, offset) of every heredoc opener in the file.
    openers: Vec<(usize, usize)>,
    /// any_long_line, once computed.
    long: Option<bool>,
}

/// `breakable_string_delimiters` and `breakable_strings`.
struct SplitString {
    delimiter: char,
    /// The end of a literal with its own closing quote: what is left of it after the break is
    /// broken again until it fits.
    end: Option<usize>,
}

/// `after_heredoc_opener?` (1.92.2): a break at `pos` follows a heredoc opener on its line, so
/// breaking there would move code into the heredoc body.
fn after_heredoc_opener(cx: &mut Cx, pos: usize) -> bool {
    let line = cx.src.line_of(pos);
    cx.state::<Breakable>().openers.iter().any(|&(l, o)| l == line && o < pos)
}

fn max_of(cx: &Cx) -> Num {
    cx.cfg.limit("Max").unwrap_or(Num::Int(120))
}

fn settings(cx: &Cx) -> Settings {
    let indentation_width = cx.config.for_cop("Layout/IndentationStyle").num("IndentationWidth");
    let width = indentation_width.or_else(|| cx.config.for_cop("Layout/IndentationWidth").num("Width"));
    Settings { max: max_of(cx), tab_width: width.map_or(2, |w| w.to_i().max(0) as usize), binary: cx.src.binary }
}

/// Whether some line is longer than `Max` as on_file measures it. When none is, on_file reads
/// none of the break points, so on_node and the token pass in `init` are skipped. A `Max` or tab
/// width that is no number (it raises where it is first used) keeps the full path.
fn any_long_line(cx: &mut Cx) -> bool {
    if let Some(long) = cx.state::<Breakable>().long {
        return long;
    }
    let number = |v: Option<&Value>| matches!(v, None | Some(Value::Int(_) | Value::Float(_)));
    let long = !matches!(cx.cfg.get("Max"), Some(Value::Int(_) | Value::Float(_)))
        || !number(cx.config.for_cop("Layout/IndentationStyle").get("IndentationWidth").filter(|v| **v != Value::Null))
        || !number(cx.config.for_cop("Layout/IndentationWidth").get("Width"))
        || {
        let s = settings(cx);
        let max = s.max.f64();
        // bytes >= chars: most lines pass the cheap test.
        cx.src.lines.iter().any(|l| (l.len() + s.indentation_difference(l)) as f64 > max && s.line_length(l) as f64 > max)
    };
    cx.state::<Breakable>().long = Some(long);
    long
}

/// LineLength#on_new_investigation: break points after semicolons, earliest per line wins.
fn init(cx: &mut Cx) {
    if cx.state::<Breakable>().init {
        return;
    }
    let src = cx.src;
    let openers: Vec<(usize, usize)> = src
        .tokens()
        .iter()
        .filter(|t| t.kind == crate::token_kind::PM_TOKEN_HEREDOC_START)
        .map(|t| (src.line_of(t.start), t.start))
        .collect();
    let after_opener = |pos: usize| openers.iter().any(|&(l, o)| l == src.line_of(pos) && o < pos);
    let mut found = Vec::new();
    if src.text.contains(';') {
        for t in src.tokens().iter().rev().filter(|t| t.kind == crate::token_kind::PM_TOKEN_SEMICOLON) {
            // breakable_range_after_semicolon: the next character, if it is on the same line and
            // neither a line break nor another semicolon.
            match src.text[t.end..].chars().next() {
                Some(c) if c != '\n' && c != '\r' && c != ';' && !after_opener(t.end) => {
                    found.push((src.line_of(t.end) - 1, (t.end, t.end + c.len_utf8())))
                }
                _ => {}
            }
        }
    }
    let st = cx.state::<Breakable>();
    st.init = true;
    st.openers = openers;
    for (line, pos) in found {
        st.by_line.insert(line, pos);
    }
}

struct Element {
    start: usize,
    end: usize,
}

fn element(n: &Node) -> Element {
    let loc = n.location();
    Element { start: loc.start_offset(), end: loc.end_offset() }
}

/// CheckLineBreakable#process_args: an unbraced trailing hash contributes its pairs.
fn call_elements(call: &ruby_prism::CallNode) -> Vec<Element> {
    let args = send_args(call);
    let mut out: Vec<Element> = args.iter().map(element).collect();
    if let Some(last) = args.last().filter(|n| kind::of(n) == kind::KEYWORD_HASH_NODE) {
        out.pop();
        out.extend(last.as_keyword_hash_node().unwrap().elements().iter().map(|e| element(&e)));
    }
    out
}

/// Elements of a parser-shaped ancestor if it is a hash/array/call: Some((elements, starts_with_bracket)).
fn collection_elements(n: &Node) -> Option<(Vec<Element>, bool)> {
    match kind::of(n) {
        kind::ARRAY_NODE => Some((n.as_array_node().unwrap().elements().iter().map(|e| element(&e)).collect(), true)),
        kind::HASH_NODE => Some((n.as_hash_node().unwrap().elements().iter().map(|e| element(&e)).collect(), true)),
        kind::KEYWORD_HASH_NODE => {
            Some((n.as_keyword_hash_node().unwrap().elements().iter().map(|e| element(&e)).collect(), false))
        }
        kind::CALL_NODE => Some((call_elements(&n.as_call_node().unwrap()), true)),
        _ => None,
    }
}

fn breakable_collection(elements: &[Element], starts_with_bracket: bool) -> bool {
    starts_with_bracket && elements.len() >= 2
}

/// CheckLineBreakable#children_could_be_broken_up?
fn children_could_be_broken_up(cx: &Cx, children: &[Element]) -> bool {
    let line = |o: usize| cx.src.line_of(o);
    if children.is_empty() || line(children[0].start) == line(children.last().unwrap().end) {
        return false;
    }
    let mut last_seen = 0usize;
    for (i, c) in children.iter().enumerate() {
        if i > 0 && last_seen >= line(c.start) {
            return true;
        }
        last_seen = line(c.end);
    }
    false
}

/// CheckLineBreakable#extract_breakable_node_from_elements; `range` is the node's parser range.
fn breakable_element(
    cx: &Cx,
    range: (usize, usize),
    elements: &[Element],
    movable: bool,
    def_last_line: Option<usize>,
    heredoc_pos: Option<usize>,
) -> Option<(usize, usize)> {
    let max = max_of(cx).f64();
    let src = cx.src;
    let first_line = src.line_of(range.0);
    if src.lines.get(first_line - 1).is_none_or(|l| src.char_len(l) as f64 <= max) {
        return None;
    }
    if src.comments.iter().any(|c| src.line_of(c.start) == first_line) {
        return None;
    }
    // safe_to_ignore?
    let multiline = match def_last_line {
        Some(last) => first_line != last,
        None => first_line != src.line_of(range.1.saturating_sub(1).max(range.0)),
    };
    if multiline {
        return None;
    }
    let anc = parser_ancestor_ranges(cx.ancestors);
    for &(i, start, _) in &anc {
        if src.line_of(start) != first_line {
            break;
        }
        if let Some((els, bracket)) = collection_elements(&cx.ancestors[i])
            && breakable_collection(&els, bracket)
        {
            return None;
        }
    }
    for &(i, _, _) in &anc {
        if let Some((els, bracket)) = collection_elements(&cx.ancestors[i])
            && breakable_collection(&els, bracket)
        {
            if children_could_be_broken_up(cx, &els) {
                return None;
            }
            break;
        }
    }
    // extract_first_element_over_column_limit
    let mut elements: Vec<&Element> = elements.iter().collect();
    if !movable {
        elements.remove(0);
    }
    let within = |e: &&Element| src.column(e.start) as f64 <= max && src.line_of(e.start) == first_line;
    let mut i = 0;
    while elements.get(i).is_some_and(within) {
        i += 1;
    }
    // shift_elements_for_heredoc_arg: calls, arrays and hashes (`heredoc_pos` is None for others):
    // never break after the first heredoc, wherever it sits inside the elements.
    if let Some(pos) = heredoc_pos {
        let last_safe = elements.iter().rposition(|e| e.start <= pos)?;
        if last_safe == 0 && elements[0].end > pos {
            return None;
        }
        i = i.min(last_safe + 1);
    }
    let chosen = if i == 0 { elements.first()? } else { elements[i - 1] };
    Some((chosen.start, chosen.end))
}

/// LineLength endless-method corrections, as (range, replacement): EndlessMethodRewriter#correct_to_multiline,
/// or under Style/EndlessMethod `require_always` correct_endless_method_block_to_multiline, which
/// only applies to a single-line braces block body.
fn endless_rewrite(cx: &Cx, def: &ruby_prism::DefNode, openers: &[(usize, usize)]) -> Option<(usize, usize, String)> {
    let style = cx.config.for_cop("Style/EndlessMethod");
    let require_always =
        style.truthy("Enabled") && style.str("EnforcedStyle") == Some("require_always");
    let src = cx.src;
    let loc = def.location();
    let column = src.column(loc.start_offset());
    let indent = |offset: usize| " ".repeat(column + offset);
    let body = def.body()?;
    if !require_always {
        // heredoc_body_after_method?: the correction would separate a heredoc opened before the
        // body, or on the last line, from its body.
        let (first_line, last_line) = (src.line_of(loc.start_offset()), src.line_of(loc.end_offset()));
        let body_start = crate::ast::body_range(&body).0;
        let heredoc = openers.iter().any(|&(l, o)| {
            (l == first_line && o < body_start) || (l == last_line && o < loc.end_offset())
        });
        if heredoc {
            return None;
        }
        let receiver = helpers::endless_method_body_help::receiver_source(src, def);
        let args = match (def.parameters(), def.lparen_loc(), def.rparen_loc()) {
            (Some(_), Some(l), Some(r)) => src.slice(l.start_offset(), r.end_offset()),
            _ => "",
        };
        // configured_indentation_width
        let width = cx.cfg.int("IndentationWidth").or_else(|| cx.config.for_cop("Layout/IndentationWidth").int("Width"));
        let width = width.unwrap_or(2).max(0) as usize;
        let name = String::from_utf8_lossy(def.name().as_slice());
        let replacement =
            format!("def {receiver}{name}{args}\n{}{}\n{}end", indent(width), node_text(&body), indent(0));
        return Some((loc.start_offset(), loc.end_offset(), replacement));
    }
    // correctable_endless_method_block?: body is a single-line `{ }` block with a body.
    let body = body.as_statements_node().and_then(|s| s.body().iter().next()).unwrap_or(body);
    let call = body.as_call_node()?;
    let block = call.block().and_then(|b| b.as_block_node())?;
    let cloc = call.location();
    let ok = block.opening_loc().as_slice() == b"{"
        && src.line_of(cloc.start_offset()) == src.line_of(cloc.end_offset().saturating_sub(1))
        && block.body().is_some()
        && !call.receiver().is_some_and(|r| contains_heredoc(&r));
    if !ok {
        return None;
    }
    let (send_start, send_end) = send_range(&call);
    let args = block
        .parameters()
        .and_then(|p| p.as_block_parameters_node())
        .filter(|p| p.parameters().is_some() || p.locals().iter().next().is_some())
        .map(|p| format!(" {}", node_text(&p.as_node())))
        .unwrap_or_default();
    let replacement = format!(
        "{} do{args}\n{}{}\n{}end",
        src.slice(send_start, send_end),
        indent(2),
        node_text(&block.body()?),
        indent(0)
    );
    Some((cloc.start_offset(), cloc.end_offset(), replacement))
}

fn record_node_break(cx: &mut Cx, pos: (usize, usize)) {
    let line = cx.src.line_of(pos.0) - 1;
    if cx.state::<Breakable>().by_line.contains_key(&line) || after_heredoc_opener(cx, pos.0) {
        return;
    }
    cx.state::<Breakable>().by_line.insert(line, pos);
}

/// LineLength#check_for_breakable_block (on_block): overwrites any earlier break point on the line.
fn check_block(cx: &mut Cx, start: usize, block: &Node, lambda: bool) {
    let src = cx.src;
    let (opening, closing, params) = match kind::of(block) {
        kind::BLOCK_NODE => {
            let b = block.as_block_node().unwrap();
            (b.opening_loc(), b.closing_loc(), b.parameters())
        }
        _ => {
            let l = block.as_lambda_node().unwrap();
            (l.opening_loc(), l.closing_loc(), l.parameters())
        }
    };
    // BlockNode#single_line? compares the `{`/`do` line with the `}`/`end` line; the break is
    // recorded on the line where the block expression (receiver included) starts.
    if src.line_of(opening.start_offset()) != src.line_of(closing.start_offset()) {
        return;
    }
    let arguments_end = params.as_ref().and_then(|p| p.as_block_parameters_node()).and_then(|p| {
        let has_args = p.parameters().is_some() || p.locals().iter().next().is_some();
        if has_args { p.closing_loc().map(|c| c.start_offset()) } else { None }
    });
    let range_begin = match arguments_end {
        Some(pipe) if !lambda => pipe,
        _ if opening.as_slice() == b"{" => opening.start_offset(),
        _ => opening.start_offset() + 1,
    };
    let pos = range_begin + 1;
    if after_heredoc_opener(cx, pos) {
        return;
    }
    let line = src.line_of(start) - 1;
    if cx.state::<Breakable>().strings.contains_key(&line) {
        return;
    }
    cx.state::<Breakable>().by_line.insert(line, (pos, pos + src.text[pos..].chars().next().map_or(0, char::len_utf8)));
}

/// The string delimiter in an opening token, if it is a quote.
fn quote(opening: Option<ruby_prism::Location>) -> Option<char> {
    match opening?.as_slice() {
        b"'" => Some('\''),
        b"\"" => Some('"'),
        _ => None,
    }
}

/// The offset `n` characters after `from`, never inside one (`Source::advance` can be, in a binary source).
fn skip_chars(src: &crate::source::Source, from: usize, n: usize) -> usize {
    from + src.text[from..].chars().take(n).map(char::len_utf8).sum::<usize>()
}

/// `escape_sequence_start`, in characters.
fn escape_start(text: &[char]) -> Option<usize> {
    let text: String = text.iter().collect();
    ESCAPE_SEQUENCE_TAIL.captures(&text).map(|c| text[..c.get(1).unwrap().start()].chars().count())
}

fn blank(text: &[char]) -> bool {
    helpers::ruby_string::strip(&text.iter().collect::<String>()).is_empty()
}

/// `breakable_string_position`: where to break a `str` node that starts at `column`, as a
/// character offset into its source. `content` is the part between the quotes the node has;
/// `blank_left`: only blanks are between the opening quote and an offset.
fn string_break(
    text: &[char],
    column: usize,
    content: (usize, usize),
    blank_left: impl Fn(usize) -> bool,
    max: usize,
) -> Option<usize> {
    let last_column = column + text.len();
    if last_column < max {
        return None;
    }
    // breakable_string_range_at_limit
    let at_limit = || {
        let mut size = (text.len() + max).checked_sub(last_column + 3)?;
        if size > 0 && text.get(size).is_some_and(|&c| helpers::ruby_string::is_space(c)) {
            size = text[..size].iter().rposition(|&c| !helpers::ruby_string::is_space(c)).unwrap_or(size);
        }
        Some(escape_start(&text[..size]).unwrap_or(size))
    };
    // largest_possible_string
    let largest = &text[..max.saturating_sub(3 + column).min(text.len())];
    let space_before_word = |len: usize| {
        (0..len.min(text.len().saturating_sub(1)))
            .rev()
            .find(|&i| helpers::ruby_string::is_space(text[i]) && !helpers::ruby_string::is_space(text[i + 1]))
    };
    // breakable_space_position
    let limit = content.1.saturating_sub(1);
    let space = space_before_word(largest.len()).and_then(|p| if p + 1 > limit { space_before_word(limit) } else { Some(p) });
    let mut pos = match space {
        Some(p) => Some(escape_start(&text[..=p]).unwrap_or(p + 1)),
        None => escape_start(largest).or_else(at_limit),
    };
    if pos.is_some_and(|p| p > content.0 && blank_left(p)) {
        pos = at_limit();
    }
    pos.filter(|&p| p > content.0 && p < content.1 && !blank(&text[p..content.1]))
}

/// `check_for_breakable_str`, for the parser gem's `str` nodes: a literal, or its last line when it
/// spans several (parser splits it into one `str` per line, and only the last has no line break).
fn check_str(cx: &mut Cx, node: &Node) {
    let str = node.as_string_node().unwrap();
    let (mut start, mut end) = (node.location().start_offset(), node.location().end_offset());
    let (src, content) = (cx.src, str.content_loc());
    let mut own_quotes = str.opening_loc().is_some();
    let parent = cx.parent();
    let dstr_quote = parent.and_then(|p| p.as_interpolated_string_node()).and_then(|p| p.opening_loc());
    let after_quote = own_quotes || dstr_quote.as_ref().is_some_and(|q| q.end_offset() == start);
    let Some(delimiter) = quote(if own_quotes { str.opening_loc() } else { dstr_quote }) else { return };
    if src.slice(start, end).contains('\n') {
        if !is_parser_dstr(node) && own_quotes {
            return;
        }
        start = content.start_offset() + text(&content).rfind('\n').map_or(0, |i| i + 1);
        end = content.end_offset();
        // a backslash-newline goes on with the same `str`
        let continued = src.text[..start - 1].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
        if start == end || (continued && delimiter == '"') {
            return;
        }
        own_quotes = false;
    } else if own_quotes
        && parent.is_some_and(|p| {
            matches!(kind::of(p), kind::ASSOC_NODE | kind::OPTIONAL_KEYWORD_PARAMETER_NODE | kind::ARRAY_NODE | kind::RESCUE_NODE)
        })
    {
        return;
    }
    let line = src.line_of(start) - 1;
    if cx.state::<Breakable>().by_line.contains_key(&line) || after_heredoc_opener(cx, start) {
        return;
    }
    let max = max_of(cx).to_i().max(0) as usize;
    let chars: Vec<char> = src.slice(start, end).chars().collect();
    let column = src.char_len(src.slice(src.line_start(line + 1), start));
    let inner = if own_quotes { (1, chars.len() - 1) } else { (0, chars.len()) };
    let after_quote = after_quote && (own_quotes || start == node.location().start_offset());
    let blank_left = |pos| after_quote && blank(&chars[inner.0..pos]);
    let Some(pos) = string_break(&chars, column, inner, blank_left, max) else { return };
    let pos = skip_chars(src, start, pos);
    let st = cx.state::<Breakable>();
    st.by_line.insert(line, (pos, skip_chars(src, pos, 1)));
    st.strings.insert(line, SplitString { delimiter, end: own_quotes.then_some(end) });
}

/// `check_for_breakable_dstr`: a break before the interpolation that crosses `Max`.
fn check_dstr(cx: &mut Cx, node: &Node) {
    let dstr = node.as_interpolated_string_node().unwrap();
    let (start, end) = (node.location().start_offset(), node.location().end_offset());
    let src = cx.src;
    let Some(delimiter) = quote(dstr.opening_loc()) else { return };
    let line = src.line_of(start) - 1;
    if src.slice(start, end).contains('\n')
        || dstr.parts().iter().count() == 1
        || cx.parent().is_some_and(|p| {
            matches!(kind::of(p), kind::ASSOC_NODE | kind::OPTIONAL_KEYWORD_PARAMETER_NODE | kind::ARRAY_NODE | kind::RESCUE_NODE)
        })
        || cx.state::<Breakable>().by_line.contains_key(&line)
        || after_heredoc_opener(cx, start)
    {
        return;
    }
    let max = max_of(cx).to_i().max(0) as usize;
    let line_start = src.line_start(line + 1);
    let column = |pos: usize| src.char_len(src.slice(line_start, pos));
    let opened = start + 1;
    let pos = dstr.parts().iter().filter(|p| p.as_embedded_statements_node().is_some()).map(|p| p.location()).find(|l| {
        column(l.start_offset()) < max
            && column(l.end_offset()) >= max
            && !helpers::ruby_string::strip(src.slice(opened, l.start_offset())).is_empty()
    });
    if let Some(pos) = pos.map(|l| l.start_offset()) {
        let st = cx.state::<Breakable>();
        st.by_line.insert(line, (pos, pos + 1));
        st.strings.insert(line, SplitString { delimiter, end: None });
    }
}

/// `string_break_ranges`: the first break and those in the rest of the string, each part measured
/// as a literal at the start of its line. RuboCop reparses that part but looks for the blanks after
/// its quote in the file itself, at the same offsets.
fn string_breaks(src: &crate::source::Source, first: usize, string: &SplitString, max: usize) -> Vec<usize> {
    let mut breaks = vec![first];
    if let Some(end) = string.end {
        let mut pos = first;
        loop {
            let rest: Vec<char> = std::iter::once(string.delimiter).chain(src.slice(pos, end).chars()).collect();
            let blank_left = |pos| blank(&src.text.chars().take(pos).skip(1).collect::<Vec<_>>());
            let Some(next) = string_break(&rest, 0, (1, rest.len() - 1), blank_left, max) else { break };
            pos = skip_chars(src, pos, next - 1);
            breaks.push(pos);
        }
    }
    breaks
}

fn contains_heredoc(n: &Node) -> bool {
    first_heredoc(std::slice::from_ref(n)).is_some()
}

/// CheckLineBreakable#heredoc_begin_position: where the first heredoc in these nodes (or their
/// descendants) opens.
fn first_heredoc(nodes: &[Node]) -> Option<usize> {
    struct Find(Option<usize>);
    impl Find {
        fn add(&mut self, o: ruby_prism::Location) {
            if o.as_slice().starts_with(b"<<") && self.0.is_none_or(|p| o.start_offset() < p) {
                self.0 = Some(o.start_offset());
            }
        }
    }
    impl<'pr> ruby_prism::Visit<'pr> for Find {
        fn visit_string_node(&mut self, node: &ruby_prism::StringNode<'pr>) {
            if let Some(o) = node.opening_loc() {
                self.add(o);
            }
        }
        fn visit_interpolated_string_node(&mut self, node: &ruby_prism::InterpolatedStringNode<'pr>) {
            if let Some(o) = node.opening_loc() {
                self.add(o);
            }
            ruby_prism::visit_interpolated_string_node(self, node);
        }
        fn visit_x_string_node(&mut self, node: &ruby_prism::XStringNode<'pr>) {
            self.add(node.opening_loc());
        }
        fn visit_interpolated_x_string_node(&mut self, node: &ruby_prism::InterpolatedXStringNode<'pr>) {
            self.add(node.opening_loc());
            ruby_prism::visit_interpolated_x_string_node(self, node);
        }
    }
    let mut f = Find(None);
    for n in nodes {
        ruby_prism::Visit::visit(&mut f, n);
    }
    f.0
}

/// Parameters of a def in source order (parser `args` children).
fn def_params(def: &ruby_prism::DefNode) -> Vec<Element> {
    let Some(p) = def.parameters() else { return Vec::new() };
    let mut nodes: Vec<Node> = Vec::new();
    nodes.extend(p.requireds().iter());
    nodes.extend(p.optionals().iter());
    nodes.extend(crate::ast::parser_rest(p.rest()));
    nodes.extend(p.posts().iter());
    nodes.extend(p.keywords().iter());
    nodes.extend(p.keyword_rest());
    if let Some(b) = p.block() {
        nodes.push(b);
    }
    let mut els: Vec<Element> = nodes.iter().map(element).collect();
    els.sort_by_key(|e| e.start);
    els
}

impl Cop for LineLength {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[
            kind::CALL_NODE,
            kind::SUPER_NODE,
            kind::FORWARDING_SUPER_NODE,
            kind::DEF_NODE,
            kind::ARRAY_NODE,
            kind::HASH_NODE,
            kind::LAMBDA_NODE,
            kind::RESCUE_NODE,
            kind::STRING_NODE,
            kind::INTERPOLATED_STRING_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if !any_long_line(cx) {
            return;
        }
        init(cx);
        match kind::of(node) {
            kind::CALL_NODE => {
                let call = node.as_call_node().unwrap();
                // on_block runs before on_send for the block's own call.
                if let Some(block) = call.block().filter(|b| kind::of(b) == kind::BLOCK_NODE) {
                    let loc = node.location();
                    let lambda = method_name(&call) == "lambda";
                    check_block(cx, loc.start_offset(), &block, lambda);
                }
                let mut recv = call.receiver();
                while let Some(r) = recv {
                    if is_heredoc(&r) {
                        return;
                    }
                    recv = r.as_call_node().and_then(|c| c.receiver());
                }
                let elements = call_elements(&call);
                if !breakable_collection(&elements, true) {
                    return;
                }
                let first_is_heredoc = call_args(&call).first().is_some_and(is_heredoc);
                let range = send_range(&call);
                // `parenthesized?`: parser gives `a[x, y]` no `loc.begin`.
                let parenthesized = call.opening_loc().is_some_and(|l| l.as_slice() == b"(");
                let heredoc_pos = first_heredoc(&call_args(&call));
                if let Some(pos) = breakable_element(cx, range, &elements, parenthesized || first_is_heredoc, None, heredoc_pos) {
                    record_node_break(cx, pos);
                }
            }
            // on_block for the block of `super(...)`/zsuper (no receiver, not a lambda); RuboCop's
            // on_send does not run for `super`.
            kind::SUPER_NODE | kind::FORWARDING_SUPER_NODE => {
                if let Some(block) = helpers::node_types::literal_block(node) {
                    check_block(cx, node.location().start_offset(), &block.as_node(), false);
                }
            }
            kind::RESCUE_NODE => {
                // Parser wraps `rescue A, B` in an unbracketed `array`, which on_array checks.
                // ponytail: that array is not a parser ancestor of calls inside the list.
                let elements: Vec<Element> = helpers::resbody::exceptions(node).iter().map(element).collect();
                if !breakable_collection(&elements, true) {
                    return;
                }
                let range = (elements[0].start, elements.last().unwrap().end);
                // a raise (a String `Max`) is a cop error at that array
                let (cop, src) = (cx.cop, cx.src);
                crate::runner::own_callback(cop, src, Some(range.0), || {
                    let heredoc_pos = first_heredoc(&helpers::resbody::exceptions(node));
                    if let Some(pos) = breakable_element(cx, range, &elements, true, None, heredoc_pos) {
                        record_node_break(cx, pos);
                    }
                });
            }
            kind::STRING_NODE | kind::INTERPOLATED_STRING_NODE => {
                if cx.cfg.bool("SplitStrings").unwrap_or(false) {
                    if kind::of(node) == kind::STRING_NODE { check_str(cx, node) } else { check_dstr(cx, node) }
                }
            }
            kind::LAMBDA_NODE => {
                let loc = node.location();
                check_block(cx, loc.start_offset(), node, true);
            }
            kind::DEF_NODE => {
                let def = node.as_def_node().unwrap();
                if def.equal_loc().is_some() && def.end_keyword_loc().is_none() {
                    // Endless method: tracked per line, last one wins.
                    let line = cx.src.line_of(node.location().start_offset()) - 1;
                    let openers = std::mem::take(&mut cx.state::<Breakable>().openers);
                    let rewrite = endless_rewrite(cx, &def, &openers);
                    let st = cx.state::<Breakable>();
                    st.openers = openers;
                    st.endless.insert(line, rewrite);
                    return;
                }
                let params = def_params(&def);
                if params.len() < 2 {
                    return;
                }
                let last_line = cx.src.line_of(params.last().unwrap().end.saturating_sub(1));
                let loc = node.location();
                // first_element_movable?: only with parenthesized parameters.
                let movable = def.lparen_loc().is_some();
                if let Some(pos) = breakable_element(cx, (loc.start_offset(), loc.end_offset()), &params, movable, Some(last_line), None) {
                    record_node_break(cx, pos);
                }
            }
            _ => {
                let (elements, bracket) = collection_elements(node).unwrap();
                if !breakable_collection(&elements, bracket) {
                    return;
                }
                let loc = node.location();
                let children: Vec<Node> = match node.as_array_node() {
                    Some(a) => a.elements().iter().collect(),
                    None => node.as_hash_node().unwrap().elements().iter().collect(),
                };
                let heredoc_pos = first_heredoc(&children);
                if let Some(pos) = breakable_element(cx, (loc.start_offset(), loc.end_offset()), &elements, true, None, heredoc_pos) {
                    // compact_nested_array_break?: a nested array opening a bracketed array stays
                    // put under Layout/SpaceInsideArrayLiteralBrackets `compact`.
                    let compact = node.as_array_node().is_some_and(|a| a.opening_loc().is_some_and(|o| o.as_slice() == b"["))
                        && elements.first().is_some_and(|f| (f.start, f.end) == pos && cx.src.text[pos.0..].starts_with('['))
                        && helpers::alignment::enabled_cop_str(cx, "Layout/SpaceInsideArrayLiteralBrackets", "EnforcedStyle").as_deref()
                            == Some("compact");
                    if compact {
                        return;
                    }
                    record_node_break(cx, pos);
                }
            }
        }
    }

    fn on_file(&self, cx: &mut Cx) {
        if any_long_line(cx) {
            init(cx);
        }
        let breaks = std::mem::take(&mut cx.state::<Breakable>().by_line);
        let strings = std::mem::take(&mut cx.state::<Breakable>().strings);
        let endless = std::mem::take(&mut cx.state::<Breakable>().endless);
        let cfg = cx.cfg;
        // check_line compares `Max` for each line: an empty file (no lines) never reads it (#634)
        if cx.src.text.is_empty() {
            return;
        }
        let s = settings(cx);
        let max = s.max;
        let allow_uri = cfg.bool("AllowURI").unwrap_or(true);
        let allow_qn = cfg.bool("AllowQualifiedName").unwrap_or(true);
        let allow_directives = match cfg.bool("IgnoreCopDirectives") {
            Some(v) => v,
            None => cfg.bool("AllowCopDirectives").unwrap_or(true),
        };
        let allow_rbs = cfg.bool("AllowRBSInlineAnnotation").unwrap_or(false);
        let allowed = crate::helpers::allowed::allowed_patterns(cfg);
        let heredoc_ok = |delim: &str| match cfg.get("AllowHeredoc") {
            Some(Value::Bool(b)) => *b,
            Some(Value::Seq(list)) => list.iter().any(|v| v.as_string().as_deref() == Some(delim)),
            _ => false,
        };
        let uri = if allow_uri { uri_regex(&cfg.strings("URISchemes")) } else { None };
        let src = cx.src;

        for (i, line) in src.lines.iter().enumerate() {
            let lineno = i + 1;
            let len = s.line_length(line);
            if len as f64 <= max.f64() {
                continue;
            }
            if allowed.iter().any(|r| r.is_match(line))
                || (i == 0 && line.starts_with("#!"))
                || cx.facts.heredocs.iter().any(|h| h.first <= lineno && lineno < h.terminator && heredoc_ok(&h.delimiter))
            {
                continue;
            }
            let start = src.line_start(lineno);
            // source_range(buffer, line, col...): columns past the line's end (line_length counts
            // tab indentation as several columns) run on into the following lines.
            let at = |col: usize| src.advance(start, col);
            // register_offense: insert a line break before the breakable range, if any.
            let break_line = |c: &mut Corrector| {
                let Some(&(b, e)) = breaks.get(&i) else { return };
                let Some(string) = strings.get(&i) else { return c.insert_before(b, e, "\n") };
                let d = string.delimiter;
                for pos in string_breaks(src, b, string, max.to_i().max(0) as usize) {
                    c.insert_before(pos, skip_chars(src, pos, 1), &format!("{d} \\\n{d}"));
                }
            };
            if let Some(rewrite) = endless.get(&i) {
                let from = s.highlight_start(line);
                limit(cx, at(from), at(len), len);
                cx.add_fix(at(from), at(len), s.message(len), |c| {
                    if let Some((b, e, r)) = rewrite {
                        c.replace(*b, *e, r);
                    }
                });
                continue;
            }
            let comment = src.comment_on_line(lineno).map(|c| src.slice(c.start, c.end));
            if allow_rbs
                && comment.is_some_and(|c| RBS_ANNOTATION.is_match(c))
            {
                continue;
            }
            if allow_directives && comment.is_some_and(|c| crate::directives::parse(c).is_some()) {
                // `before_comment(line).rstrip.length`
                let before = src.char_len(helpers::ruby_string::rstrip(DIRECTIVE.split(line).next().unwrap_or("")));
                if before as f64 > max.f64() {
                    // `max..(length - 1)`
                    let Num::Int(from) = max else { panic!("can't iterate from Float") };
                    limit(cx, at(from as usize), at(before), len);
                    cx.add_fix(at(from as usize), at(before), s.message(before), break_line);
                }
                continue;
            }
            let mut range = None;
            if allow_uri || allow_qn {
                let u = uri.as_ref().and_then(|r| s.excessive_range(line, last_uri(r, line)));
                let q = if allow_qn { s.excessive_range(line, last_match(&QUALIFIED_NAME, line)) } else { None };
                let ok = |r: (usize, usize)| (r.0 as f64) < max.f64() && r.1 == len;
                let allowed_combination = match (u, q) {
                    (Some(u), Some(q)) => ok(u) && ok(q),
                    (Some(r), None) | (None, Some(r)) => ok(r),
                    (None, None) => false,
                };
                if allowed_combination {
                    continue;
                }
                range = u.or(q);
            }
            let from = match range {
                Some((b, e)) if (b as f64) < max.f64() => e,
                _ => s.highlight_start(line),
            };
            limit(cx, at(from), at(len), len);
            cx.add_fix(at(from), at(len), s.message(len), break_line);
        }
    }
}

/// `self.max = line_length(line)` in the offense's block.
fn limit(cx: &Cx, start: usize, end: usize, len: usize) {
    if crate::autogen::on() && cx.block_runs(start, end) {
        cx.exclude_limit("Max", len as i64);
    }
}
