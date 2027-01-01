use crate::prelude::*;

pub const NAME: &str = "RSpecRails/Timecop";
pub static COP: Timecop = Timecop;
pub struct Timecop;

/// rails_group?: `(block (send #rspec? #ExampleGroups.all ... #rails_metadata?(%1)) ...)`, the
/// metadata being `(hash <(pair (sym :type) (sym %1)) ...>)`
fn rails_group(cx: &Cx, l: &helpers::rspec::Language, node: &Node) -> bool {
    let Some(call) = helpers::rspec::plain_block_call(node) else { return false };
    if !helpers::rspec::rspec_recv(&call) || !l.example_group(method_name(&call)) {
        return false;
    }
    let sym = |n: &Node| helpers::rspec::is_sym(cx, n).then(|| helpers::rails::sym_value(n)).flatten();
    send_args(&call).last().and_then(helpers::rails::hash_elements).is_some_and(|pairs| {
        pairs.iter().filter_map(|p| p.as_assoc_node()).any(|p| {
            sym(&p.key()).as_deref() == Some("type")
                && sym(&p.value()).is_some_and(|t| cx.cfg.strings("SpecTypes").contains(&t))
        })
    })
}

impl Cop for Timecop {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["freeze", "return", "scale", "travel"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // (send (const {nil? cbase} :Timecop) ${:freeze :return :scale :travel} $...)
        let call = node.as_call_node().unwrap();
        if is_csend(&call)
            || !call.receiver().is_some_and(|r| helpers::parser_parent::is_top_const(&r, "Timecop"))
            || !cx.config.rails_at_least_or_unknown("7.1")
        {
            return;
        }
        let l = helpers::rspec::lang(cx);
        if !helpers::rspec::inside_example_scope(&l, cx.ancestors) || !cx.ancestors.iter().any(|a| rails_group(cx, &l, a)) {
            return;
        }
        // `&block` is an argument too
        let arguments = call.arguments().is_some() || call.block().is_some_and(|b| b.as_block_argument_node().is_some());
        let (msg, replacement) = match method_name(&call) {
            "freeze" if arguments => ("Use `travel` or `travel_to` instead of `Timecop.freeze`", None),
            "freeze" => ("Use `freeze_time` instead of `Timecop.freeze`", Some("freeze_time")),
            "return" => ("Use `travel_back` instead of `Timecop.return`", Some("travel_back")),
            "scale" => (
                "Use `travel` or `travel_to` instead of `Timecop.scale`. \
                 If you need time to keep flowing, simulate it by travelling again.",
                None,
            ),
            "travel" => (
                "Use `travel` or `travel_to` instead of `Timecop.travel`. \
                 If you need time to keep flowing, simulate it by travelling again.",
                None,
            ),
            _ => return,
        };
        let (s, e) = send_range(&call);
        let sel_end = call.message_loc().unwrap().end_offset();
        cx.add_fix(s, e, msg, |c| {
            if let Some(r) = replacement {
                c.replace(s, sel_end, r);
            }
        });
    }
}
