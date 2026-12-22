#!/usr/bin/env python3
"""Regenerate src/token_kind.rs from Prism's include/prism/ast.h.

usage: scripts/gen-token-kinds.py <path to prism's include/prism/ast.h> > src/token_kind.rs

ruby-prism-sys leaves the token types out of its bindings. The header is in the ruby-prism-sys
crate (vendor/prism-<version>/include/prism/ast.h), for example under
`cargo metadata --format-version 1` -> the ruby-prism-sys package's manifest directory.
"""
import re
import sys

source = open(sys.argv[1]).read()
enum = re.search(r"typedef enum pm_token_type \{(.*?)\} pm_token_type_t;", source, re.S)
if enum is None:
    sys.exit("no pm_token_type enum in " + sys.argv[1])

names = []
value = 0
for line in enum.group(1).splitlines():
    m = re.match(r"\s*(PM_TOKEN_[A-Z_0-9]+)\s*(?:=\s*(\d+))?\s*,?", line)
    if m is None:
        continue
    if m.group(2) is not None:
        value = int(m.group(2))
    names.append((m.group(1), value))
    value += 1

out = [
    "//! Prism's token types (`pm_token_type_t`), which `ruby-prism-sys` leaves out of its bindings.",
    "//!",
    "//! Generated from `include/prism/ast.h` of the vendored Prism by `scripts/gen-token-kinds.py`; the",
    "//! test in this module checks every value against `pm_token_type`.",
    "",
    "#![allow(missing_docs)]",
    "",
    "/// A token type, as `pm_token_type_t`.",
    "pub type TokenKind = u32;",
    "",
]
out += [f"pub const {n}: TokenKind = {v};" for n, v in names]
out += ["", "/// Every token type with its constant's name, in value order, but for `PM_TOKEN_MAXIMUM`.", "pub const ALL: &[(&str, TokenKind)] = &["]
out += [f'    ("{n}", {n}),' for n, _ in names if n != "PM_TOKEN_MAXIMUM"]
out += [
    "];",
    "",
    "#[cfg(test)]",
    "mod tests {",
    "    use std::ffi::{CStr, c_char, c_uint};",
    "",
    '    unsafe extern "C" {',
    "        fn pm_token_type(token_type: c_uint) -> *const c_char;",
    "    }",
    "",
    "    #[test]",
    "    fn every_constant_names_the_token_type_prism_reports_for_it() {",
    "        for &(name, kind) in super::ALL {",
    "            // SAFETY: pm_token_type returns a static C string for every token type.",
    "            let reported = unsafe { CStr::from_ptr(pm_token_type(kind)) }.to_str().unwrap();",
    "            assert_eq!(Some(reported), name.strip_prefix(\"PM_TOKEN_\"));",
    "        }",
    "    }",
    "}",
    "",
]
print("\n".join(out), end="")
