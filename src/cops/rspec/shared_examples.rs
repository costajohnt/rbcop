use crate::prelude::*;

pub const NAME: &str = "RSpec/SharedExamples";
pub static COP: SharedExamples = SharedExamples;
pub struct SharedExamples;

/// plain_symbol?
static PLAIN_SYMBOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A[a-zA-Z_][a-zA-Z0-9_]*[!?]?\z").unwrap());

impl Cop for SharedExamples {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // {(send #rspec? #SharedGroups.all $_ ...) (send nil? #Includes.all $_ ...)}
        let call = node.as_call_node().unwrap();
        if is_csend(&call) {
            return;
        }
        // NodePattern checks the arity (`$_`) before it calls the predicates.
        let Some(arg) = send_args(&call).into_iter().next() else { return };
        let l = helpers::rspec::lang(cx);
        let name = method_name(&call);
        let ok = (helpers::rspec::rspec_recv(&call) && l.shared_group(name)) || (call.receiver().is_none() && l.include(name));
        if !ok {
            return;
        }
        let (s, e) = helpers::rspec::node_range(&arg);
        if cx.cfg.str("EnforcedStyle") == Some("symbol") {
            if !helpers::rspec::is_str(&arg) {
                return;
            }
            let value = String::from_utf8_lossy(arg.as_string_node().unwrap().unescaped()).into_owned();
            let name = value.to_lowercase().replace(' ', "_");
            let prefer = if PLAIN_SYMBOL.is_match(&name) {
                format!(":{name}")
            } else {
                format!(":{}", helpers::ruby_string::inspect(name.as_bytes()))
            };
            let current = helpers::ruby_string::inspect(value.as_bytes());
            let msg = format!("Prefer {prefer} over `{current}` to symbolize shared examples.");
            if !helpers::rspec::keeps_heredocs(cx, &arg, (s, e), &prefer)
                || !(PLAIN_SYMBOL.is_match(&name) || helpers::rspec::is_quoted_string(cx, &arg, &prefer[1..]))
            {
                cx.add_withheld_fix(s, e, msg);
                return;
            }
            cx.add_fix(s, e, msg, |c| c.replace(s, e, &prefer));
        } else {
            if !helpers::rspec::is_sym(cx, &arg) {
                return;
            }
            let sym = arg.as_symbol_node().unwrap();
            let value = String::from_utf8_lossy(sym.unescaped()).into_owned();
            let title = value.replace('_', " ");
            let prefer = if title.contains(['\'', '\\']) {
                helpers::ruby_string::inspect(title.as_bytes())
            } else {
                format!("'{title}'")
            };
            let current = helpers::ruby_string::symbol_inspect(sym.unescaped());
            let msg = format!("Prefer {prefer} over `{current}` to titleize shared examples.");
            if !helpers::rspec::keeps_heredocs(cx, &arg, (s, e), &prefer) || !helpers::rspec::is_quoted_string(cx, &arg, &prefer) {
                cx.add_withheld_fix(s, e, msg);
                return;
            }
            cx.add_fix(s, e, msg, |c| c.replace(s, e, &prefer));
        }
    }
}
