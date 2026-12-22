//! Parse result types for the prism parser.

mod comments;
mod diagnostics;

use std::ptr::NonNull;

use ruby_prism_sys::{
    pm_arena_free, pm_arena_t, pm_comment_next, pm_diagnostic_next, pm_diagnostic_t, pm_line_offset_list_line_column, pm_location_t, pm_magic_comment_next, pm_node_t, pm_parser_comments_first, pm_parser_comments_size, pm_parser_data_loc, pm_parser_errors_first, pm_parser_errors_size, pm_parser_free,
    pm_parser_frozen_string_literal, pm_parser_line_offsets, pm_parser_magic_comments_first, pm_parser_magic_comments_size, pm_parser_start, pm_parser_start_line, pm_parser_t, pm_parser_warnings_first, pm_parser_warnings_size,
};

pub use self::comments::{Comment, CommentType, Comments, MagicComment, MagicComments, NodeComments};
pub use self::diagnostics::{Diagnostic, Diagnostics};

use crate::Node;

/// A range in the source file, represented as a start offset and length.
pub struct Location<'pr> {
    pub(crate) parser: *const pm_parser_t,
    pub(crate) start: u32,
    pub(crate) length: u32,
    marker: std::marker::PhantomData<&'pr [u8]>,
}

impl<'pr> Location<'pr> {
    /// Returns a byte slice for the range.
    #[must_use]
    pub fn as_slice(&self) -> &'pr [u8] {
        unsafe {
            let parser_start = pm_parser_start(self.parser);
            std::slice::from_raw_parts(parser_start.add(self.start as usize), self.length as usize)
        }
    }

    /// Return a Location from the given `pm_location_t`.
    #[must_use]
    pub(crate) const fn new(parser: *const pm_parser_t, location: &'pr pm_location_t) -> Self {
        Location {
            parser,
            start: location.start,
            length: location.length,
            marker: std::marker::PhantomData,
        }
    }

    /// Returns the start offset from the beginning of the parsed source.
    #[must_use]
    pub const fn start(&self) -> u32 {
        self.start
    }

    /// Returns the end offset from the beginning of the parsed source.
    #[must_use]
    pub const fn end(&self) -> u32 {
        self.start + self.length
    }

    /// rbcop patch: [`Location::start`] as the `usize` ruby-prism 1.x's `start_offset` returned.
    #[must_use]
    pub const fn start_offset(&self) -> usize {
        self.start as usize
    }

    /// rbcop patch: [`Location::end`] as the `usize` ruby-prism 1.x's `end_offset` returned.
    #[must_use]
    pub const fn end_offset(&self) -> usize {
        (self.start + self.length) as usize
    }

    /// Return a Location starting at self and ending at the end of other.
    /// Returns None if both locations did not originate from the same parser,
    /// or if self starts after other.
    #[must_use]
    pub fn join(&self, other: &Self) -> Option<Self> {
        if self.parser != other.parser || self.start > other.start {
            None
        } else {
            Some(Location {
                parser: self.parser,
                start: self.start,
                length: other.end() - self.start,
                marker: std::marker::PhantomData,
            })
        }
    }

    /// Returns a new location that is the result of chopping off the last byte.
    #[must_use]
    pub const fn chop(&self) -> Self {
        Location {
            parser: self.parser,
            start: self.start,
            length: if self.length == 0 { 0 } else { self.length - 1 },
            marker: std::marker::PhantomData,
        }
    }
}

impl Location<'_> {
    /// Returns the line number where this location starts.
    #[must_use]
    pub fn start_line(&self) -> i32 {
        self.line_column(self.start).0
    }

    /// Returns the column number in bytes where this location starts from the
    /// start of the line.
    #[must_use]
    pub fn start_column(&self) -> u32 {
        self.line_column(self.start).1
    }

    /// Returns the line number where this location ends.
    #[must_use]
    pub fn end_line(&self) -> i32 {
        self.line_column(self.end()).0
    }

    /// Returns the column number in bytes where this location ends from the
    /// start of the line.
    #[must_use]
    pub fn end_column(&self) -> u32 {
        self.line_column(self.end()).1
    }

    /// Returns the line and column number for the given byte offset.
    fn line_column(&self, cursor: u32) -> (i32, u32) {
        unsafe {
            let line_offsets = pm_parser_line_offsets(self.parser);
            let start_line = pm_parser_start_line(self.parser);
            let result = pm_line_offset_list_line_column(line_offsets, cursor, start_line);
            (result.line, result.column)
        }
    }
}

impl std::fmt::Debug for Location<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let slice: &[u8] = self.as_slice();

        let mut visible = String::new();
        visible.push('"');

        for &byte in slice {
            let part: Vec<u8> = std::ascii::escape_default(byte).collect();
            visible.push_str(std::str::from_utf8(&part).unwrap());
        }

        visible.push('"');
        write!(f, "{visible}")
    }
}

// Collects the items of one of the parser's lists into a Vec, starting from the
// first item and following each item's successor until it is null.
unsafe fn collect<T>(size: usize, first: *const T, next: unsafe extern "C" fn(*const T) -> *const T) -> Vec<*const T> {
    let mut ptrs = Vec::with_capacity(size);
    let mut current = first;
    while !current.is_null() {
        ptrs.push(current);
        current = next(current);
    }
    ptrs
}

/// The result of parsing a source string.
#[derive(Debug)]
pub struct ParseResult<'pr> {
    source: &'pr [u8],
    arena: *mut pm_arena_t,
    parser: *mut pm_parser_t,
    node: NonNull<pm_node_t>,
    /// rbcop patch: errors `drop_errors` hides from `errors()`.
    hidden_errors: Vec<*const pm_diagnostic_t>,
    /// rbcop patch: nodes `add_numbered_parameters` made; the arena does not own them.
    added_nodes: Vec<Box<ruby_prism_sys::pm_numbered_parameters_node_t>>,
    /// rbcop patch: the options of `parse_with_version`, which the parser needs until it is freed.
    pub(crate) owned_options: Option<crate::OwnedOptions>,
}

impl<'pr> ParseResult<'pr> {
    pub(crate) const unsafe fn new(source: &'pr [u8], arena: *mut pm_arena_t, parser: *mut pm_parser_t, node: NonNull<pm_node_t>) -> Self {
        ParseResult { source, arena, parser, node, hidden_errors: Vec::new(), added_nodes: Vec::new(), owned_options: None }
    }

    /// Returns the source string that was parsed.
    #[must_use]
    pub const fn source(&self) -> &'pr [u8] {
        self.source
    }

    /// Returns whether we found a `frozen_string_literal` magic comment with a true value.
    #[must_use]
    pub fn frozen_string_literals(&self) -> bool {
        unsafe { pm_parser_frozen_string_literal(self.parser) == 1 }
    }

    /// Returns a slice of the source string that was parsed using the given
    /// slice range.
    #[must_use]
    pub fn as_slice(&self, location: &Location<'pr>) -> &'pr [u8] {
        let start = location.start as usize;
        let end = start + location.length as usize;
        &self.source[start..end]
    }

    /// Returns a slice containing the offsets of the start of each line in the source string
    /// that was parsed.
    #[must_use]
    pub fn line_offsets(&self) -> &'pr [u32] {
        unsafe {
            let list = &*pm_parser_line_offsets(self.parser);
            std::slice::from_raw_parts(list.offsets, list.size)
        }
    }

    /// Returns an iterator that can be used to iterate over the errors in the
    /// parse result.
    #[must_use]
    pub fn errors(&self) -> Diagnostics<'_> {
        let mut ptrs = unsafe { collect(pm_parser_errors_size(self.parser), pm_parser_errors_first(self.parser), pm_diagnostic_next) };
        ptrs.retain(|p| !self.hidden_errors.contains(p));
        Diagnostics::new(ptrs, self.parser)
    }

    /// Returns an iterator that can be used to iterate over the warnings in the
    /// parse result.
    #[must_use]
    pub fn warnings(&self) -> Diagnostics<'_> {
        let ptrs = unsafe { collect(pm_parser_warnings_size(self.parser), pm_parser_warnings_first(self.parser), pm_diagnostic_next) };
        Diagnostics::new(ptrs, self.parser)
    }

    /// Returns an iterator that can be used to iterate over the comments in the
    /// parse result.
    #[must_use]
    pub fn comments(&self) -> Comments<'_> {
        let ptrs = unsafe { collect(pm_parser_comments_size(self.parser), pm_parser_comments_first(self.parser), pm_comment_next) };
        Comments::new(ptrs, self.parser)
    }

    /// Returns an iterator that can be used to iterate over the magic comments in the
    /// parse result.
    #[must_use]
    pub fn magic_comments(&self) -> MagicComments<'_> {
        let ptrs = unsafe { collect(pm_parser_magic_comments_size(self.parser), pm_parser_magic_comments_first(self.parser), pm_magic_comment_next) };
        MagicComments::new(ptrs, self.parser)
    }

    /// Returns an optional location of the __END__ marker and the rest of the content of the file.
    #[must_use]
    pub fn data_loc(&self) -> Option<Location<'_>> {
        let location = unsafe { &*pm_parser_data_loc(self.parser) };
        if location.length == 0 {
            None
        } else {
            Some(Location::new(self.parser, location))
        }
    }

    /// Returns the root node of the parse result.
    #[must_use]
    pub fn node(&self) -> Node<'_> {
        Node::new(self.parser, self.node.as_ptr())
    }

    /// rbcop patch: drop the NumberedParametersNode of every block and lambda (with `only`: of
    /// those starting at one of its sorted offsets), so they read as blocks without parameters
    /// (the parser gem below Ruby 2.7, where `_1` is an identifier, or where it declared `_1` as a
    /// local). The `_1` reads in their bodies stay LocalVariableReadNodes.
    pub fn drop_numbered_parameters(&mut self, only: Option<&[usize]>) {
        use ruby_prism_sys::{pm_block_node_t, pm_lambda_node_t};
        struct Data<'a> {
            only: Option<&'a [usize]>,
        }
        unsafe extern "C" fn visit(node: *const pm_node_t, data: *mut std::ffi::c_void) -> std::ffi::c_int {
            unsafe {
                let data = &*data.cast::<Data<'_>>();
                let params = match node_type(node) {
                    "PM_BLOCK_NODE" => &mut (*node.cast_mut().cast::<pm_block_node_t>()).parameters,
                    "PM_LAMBDA_NODE" => &mut (*node.cast_mut().cast::<pm_lambda_node_t>()).parameters,
                    _ => return VISIT_DESCEND,
                };
                if let Some(only) = data.only {
                    if only.binary_search(&((*node).location.start as usize)).is_err() {
                        return VISIT_DESCEND;
                    }
                }
                // The arena owns the node: detaching it is enough.
                if !params.is_null() && node_type(*params) == "PM_NUMBERED_PARAMETERS_NODE" {
                    *params = std::ptr::null_mut();
                }
            }
            VISIT_DESCEND
        }
        let mut data = Data { only };
        // SAFETY: no Node views exist while `&mut self` is held.
        unsafe { pm_visit_node(self.node.as_ptr(), visit, std::ptr::from_mut(&mut data).cast()) };
    }

    /// rbcop patch: give each block and lambda without parameters that starts at a `blocks` offset
    /// (sorted, with the maximum) a NumberedParametersNode spanning it. For a block the parser gem
    /// makes a numblock where Prism took an inner block's `_1` local read for that block's numbered
    /// parameter and refused one ("numbered parameter is already used in inner block").
    pub fn add_numbered_parameters(&mut self, blocks: &[(usize, u8)]) {
        use ruby_prism_sys::{pm_block_node_t, pm_lambda_node_t, pm_numbered_parameters_node_t};
        struct Data<'a> {
            blocks: &'a [(usize, u8)],
            added: Vec<Box<pm_numbered_parameters_node_t>>,
        }
        unsafe extern "C" fn visit(node: *const pm_node_t, data: *mut std::ffi::c_void) -> std::ffi::c_int {
            unsafe {
                let data = &mut *data.cast::<Data<'_>>();
                let params = match node_type(node) {
                    "PM_BLOCK_NODE" => &mut (*node.cast_mut().cast::<pm_block_node_t>()).parameters,
                    "PM_LAMBDA_NODE" => &mut (*node.cast_mut().cast::<pm_lambda_node_t>()).parameters,
                    _ => return VISIT_DESCEND,
                };
                let Ok(i) = data.blocks.binary_search_by_key(&((*node).location.start as usize), |b| b.0) else {
                    return VISIT_DESCEND;
                };
                if params.is_null() {
                    let mut n: Box<pm_numbered_parameters_node_t> = Box::new(std::mem::zeroed());
                    n.base.type_ = node_type_id("PM_NUMBERED_PARAMETERS_NODE");
                    n.base.location = (*node).location;
                    n.maximum = data.blocks[i].1;
                    *params = std::ptr::from_mut(&mut *n).cast();
                    data.added.push(n);
                }
            }
            VISIT_DESCEND
        }
        let mut data = Data { blocks, added: Vec::new() };
        // SAFETY: no Node views exist while `&mut self` is held; the boxes live as long as `self`.
        unsafe { pm_visit_node(self.node.as_ptr(), visit, std::ptr::from_mut(&mut data).cast()) };
        self.added_nodes.append(&mut data.added);
    }

    /// rbcop patch: for each `(from, to)` of `ends` (sorted by `from`, `to < from`), a heredoc
    /// terminator Prism found at `from` belongs at `to`, the start of its line: every string node
    /// whose closing starts at `from`, or whose content ends there, is moved to `to`, and the
    /// `from - to` spaces/tabs the content's unescaped value ends with before its last newline are
    /// dropped. For a copy parsed with the terminator's indentation moved before the previous
    /// newline (`foo\n  EOS` read as `foo  \nEOS`).
    pub fn move_heredoc_ends(&mut self, ends: &[(usize, usize)]) {
        use ruby_prism_sys::{pm_location_t, pm_string_t};
        struct Data<'a> {
            source: std::ops::Range<*const u8>,
            ends: &'a [(usize, usize)],
        }
        impl Data<'_> {
            fn target(&self, offset: u32) -> Option<u32> {
                let i = self.ends.binary_search_by_key(&(offset as usize), |e| e.0).ok()?;
                u32::try_from(self.ends[i].1).ok()
            }
        }
        unsafe fn trim(d: &Data<'_>, s: &mut pm_string_t, k: usize) {
            unsafe {
                if d.source.contains(&s.source) {
                    // A slice of the (restored) source: `...\n` + the indentation.
                    if s.length >= k {
                        s.length -= k;
                    }
                } else if s.length > k {
                    // Owned by the arena.
                    let bytes = std::slice::from_raw_parts_mut(s.source.cast_mut(), s.length);
                    let n = bytes.len();
                    if bytes[n - 1] == b'\n' && bytes[n - 1 - k..n - 1].iter().all(|&b| b == b' ' || b == b'\t') {
                        bytes[n - 1 - k] = b'\n';
                        s.length -= k;
                    }
                }
            }
        }
        fn content(d: &Data<'_>, loc: &mut pm_location_t, unescaped: Option<&mut pm_string_t>) {
            let end = loc.start + loc.length;
            if let Some(to) = d.target(end) {
                let k = (end - to) as usize;
                if loc.start > to || loc.length == 0 {
                    loc.start = to;
                }
                loc.length = to - loc.start;
                if let Some(u) = unescaped {
                    unsafe { trim(d, u, k) };
                }
            }
        }
        fn closing(d: &Data<'_>, loc: &mut pm_location_t) {
            if let Some(to) = d.target(loc.start) {
                let end = loc.start + loc.length;
                loc.start = to;
                loc.length = end - to;
            }
        }
        unsafe extern "C" fn visit(node: *const pm_node_t, data: *mut std::ffi::c_void) -> std::ffi::c_int {
            unsafe {
                let d = &*data.cast::<Data<'_>>();
                let node = node.cast_mut();
                match node_type(node) {
                    "PM_STRING_NODE" => {
                        let n = &mut *node.cast::<ruby_prism_sys::pm_string_node_t>();
                        // A part's location is its content; a heredoc's is its opener.
                        if n.base.location.start + n.base.location.length == n.content_loc.start + n.content_loc.length {
                            let mut loc = n.base.location;
                            content(d, &mut loc, None);
                            n.base.location = loc;
                        }
                        content(d, &mut n.content_loc, Some(&mut n.unescaped));
                        closing(d, &mut n.closing_loc);
                    }
                    "PM_X_STRING_NODE" => {
                        let n = &mut *node.cast::<ruby_prism_sys::pm_x_string_node_t>();
                        content(d, &mut n.content_loc, Some(&mut n.unescaped));
                        closing(d, &mut n.closing_loc);
                    }
                    "PM_INTERPOLATED_STRING_NODE" => {
                        closing(d, &mut (*node.cast::<ruby_prism_sys::pm_interpolated_string_node_t>()).closing_loc);
                    }
                    "PM_INTERPOLATED_X_STRING_NODE" => {
                        closing(d, &mut (*node.cast::<ruby_prism_sys::pm_interpolated_x_string_node_t>()).closing_loc);
                    }
                    _ => {}
                }
            }
            VISIT_DESCEND
        }
        let base = self.source.as_ptr();
        let mut data = Data { source: base..base.wrapping_add(self.source.len()), ends };
        // SAFETY: no Node views exist while `&mut self` is held.
        unsafe { pm_visit_node(self.node.as_ptr(), visit, std::ptr::from_mut(&mut data).cast()) };
    }

    /// rbcop patch: turn the variable calls (`foo`, no receiver, arguments or block) starting at
    /// `offsets` into LocalVariableReadNodes of the same name (depth 0), in place. For `_1` reads
    /// after `_1 = 1` below Ruby 3.0, which Prism, having refused to declare `_1`, gives as calls.
    pub fn variable_calls_as_locals(&mut self, offsets: &[usize]) {
        use ruby_prism_sys::{pm_call_node_t, pm_local_variable_read_node_t};
        struct Data<'a> {
            offsets: &'a [usize],
            local_read: u16,
        }
        const VARIABLE_CALL: u16 = 8;
        unsafe extern "C" fn visit(node: *const pm_node_t, data: *mut std::ffi::c_void) -> std::ffi::c_int {
            unsafe {
                let data = &*data.cast::<Data<'_>>();
                if node_type(node) != "PM_CALL_NODE" || (*node).flags & VARIABLE_CALL == 0 {
                    return VISIT_DESCEND;
                }
                if data.offsets.binary_search(&((*node).location.start as usize)).is_err() {
                    return VISIT_DESCEND;
                }
                let call = node.cast_mut().cast::<pm_call_node_t>();
                // A variable call owns no children, so nothing is leaked; the read node is smaller
                // than the call node it overwrites, and the arena owns the memory.
                let name = (*call).name;
                let read = node.cast_mut().cast::<pm_local_variable_read_node_t>();
                (*read).base.type_ = data.local_read;
                (*read).base.flags &= 0x3; // newline, static literal
                (*read).name = name;
                (*read).depth = 0;
            }
            VISIT_DESCEND
        }
        let mut data = Data { offsets, local_read: node_type_id("PM_LOCAL_VARIABLE_READ_NODE") };
        // SAFETY: no Node views exist while `&mut self` is held.
        unsafe { pm_visit_node(self.node.as_ptr(), visit, std::ptr::from_mut(&mut data).cast()) };
    }

    /// rbcop patch: hide the errors of type `kind` (`Diagnostic::type_name`) that start at one of
    /// `offsets` (sorted) from `errors()`. For the parser gem's accepted `_1` names Prism reserves.
    pub fn drop_errors(&mut self, kind: &str, offsets: &[usize]) {
        let hidden: Vec<*const pm_diagnostic_t> = self
            .errors()
            .filter(|e| e.type_name() == kind && offsets.binary_search(&e.location().start_offset()).is_ok())
            .map(|e| e.raw_ptr())
            .collect();
        self.hidden_errors.extend(hidden);
    }
}

/// rbcop patch: what `pm_visit_node`'s callback returns to walk into the node's children.
const VISIT_DESCEND: std::ffi::c_int = 1;

extern "C" {
    fn pm_visit_node(node: *const pm_node_t, visitor: unsafe extern "C" fn(*const pm_node_t, *mut std::ffi::c_void) -> std::ffi::c_int, data: *mut std::ffi::c_void) -> bool;
    fn pm_node_type(node_type: u16) -> *const std::ffi::c_char;
}

/// rbcop patch: a node's type name (`"PM_CALL_NODE"`).
///
/// # Safety
/// `node` must point to a live node.
unsafe fn node_type(node: *const pm_node_t) -> &'static str {
    unsafe { std::ffi::CStr::from_ptr(pm_node_type((*node).type_)).to_str().unwrap_or("") }
}

/// rbcop patch: the numeric type of the node type named `name`.
fn node_type_id(name: &str) -> u16 {
    (0..=u16::MAX)
        .find(|&t| unsafe { std::ffi::CStr::from_ptr(pm_node_type(t)).to_str() } == Ok(name))
        .expect("a node type of this name")
}

impl Drop for ParseResult<'_> {
    fn drop(&mut self) {
        unsafe {
            pm_parser_free(self.parser);
            pm_arena_free(self.arena);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parse;

    #[test]
    fn test_is_success() {
        let result = parse(b"1 + 1");
        assert!(result.is_success());
        assert!(!result.is_failure());
    }

    #[test]
    fn test_is_failure() {
        let result = parse(b"<>");
        assert!(result.is_failure());
        assert!(!result.is_success());
    }
}
