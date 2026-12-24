def alias_rescue_mod_case
begin
  a
rescue X => e
  log(e)
end rescue e
end

def and_case
begin
  a
rescue X => e
  log(e)
end and e
end

def array_case
[begin
  a
rescue X => e
  log(e)
end, e]
end

def attr_op_case
foo(begin
  a
rescue X => ex
  log(ex)
end).bar += ex
end

def attr_write_case
foo(begin
  a
rescue X => ex
  log(ex)
end).bar = ex
end

def block_body_case
foo { begin
  a
rescue X => e
  log(e)
end }
ex
end

def block_ensure_case
foo do
begin
  a
rescue X => e
  log(e)
end
ensure
  b(e)
end
end

def break_args_case
loop { break begin
  a
rescue X => e
  log(e)
end, e }
end

def call_args_case
foo(begin
  a
rescue X => ex
  log(ex)
end, ex)
end

def case_in_case
case begin
  a
rescue X => e
  log(e)
end
in 1 if e then b(e)
else c(e)
end
end

def case_subj_case
case begin
  a
rescue X => e
  log(e)
end
when e then b(e)
else c(e)
end
end

def case_when_reassign_case
case begin
  a
rescue X => e
  log(e)
end
when 1 then ex = 2
when ex then b(ex)
end
end

def csend_case
foo&.bar(begin
  a
rescue X => ex
  log(ex)
end, ex)
end

def defined_case
defined?(begin
  a
rescue X => e
  log(e)
end) && ex
end

def do_until_case
begin
  a
rescue X => e
  log(e)
end until b(ex)
end

def do_while_case
begin
  a
rescue X => e
  log(e)
end while b(ex)
end

def dstr_case
"#{begin
  a
rescue X => e
  log(e)
end} #{ex}"
end

def early_mod_case
ex = 1
use(e) if begin
  a
rescue X => e
  log(e)
end
end

def early_while_case
ex = 1
use(e) while begin
  a
rescue X => e
  log(e)
end
end

def else_ensure_case
begin
  q
rescue Y
  1
else
begin
  a
rescue X => e
  log(e)
end
ensure
  c(ex)
end
end

def else_multi_case
if begin
  a
rescue X => e
  log(e)
end
  1
else
  b(e)
  c(e)
end
end

def flipflop_case
x if (begin
  a
rescue X => e
  log(e)
end)..ex
end

def for_coll_case
for i in begin
  a
rescue X => e
  log(e)
end
  b(e)
end
end

def hash_key_case
{ begin
  a
rescue X => e
  log(e)
end => e }
end

def hash_pat_case
case begin
  a
rescue X => e
  log(e)
end
in { a: Integer => z } if e then b(z, e)
end
end

def hash_val_case
{ a: begin
  a
rescue X => e
  log(e)
end, b: ex }
end

def if_cond_case
if begin
  a
rescue X => e
  log(e)
end
  e
else
  b(e)
end
end

def if_mod_case
use(ex) if begin
  a
rescue X => e
  log(e)
end
end

def if_reassign_case
if begin
  a
rescue X => e
  log(e)
end
  ex = 1
  ex
else
  b(ex)
end
end

def if_shadow_case
if begin
  a
rescue X => e
  log(e)
end
  foo(e)
else
  b(e)
end
end

def in_body_case
case q
in 1
begin
  a
rescue X => e
  log(e)
end
in 2 then d(ex)
else c(ex)
end
end

def in_guard_case
case q
in 1 if begin
  a
rescue X => e
  log(e)
end
  d(ex)
end
end

def in_guard_pin_case
ex = 1
case q
in ^ex if begin
  a
rescue X => e
  log(e)
end
  d(ex)
end
end

def index_args_case
foo[begin
  a
rescue X => ex
  log(ex)
end, ex]
end

def index_op_case
foo[begin
  a
rescue X => ex
  log(ex)
end] += ex
end

def index_or_case
foo[begin
  a
rescue X => ex
  log(ex)
end] ||= ex
end

def index_or_val_case
foo[1] ||= begin
  a
rescue X => e
  log(e)
end
b(ex)
end

def index_target_case
foo[begin
  a
rescue X => ex
  log(ex)
end], y = ex
end

def index_write_case
foo[begin
  a
rescue X => ex
  log(ex)
end] = ex
end

def iop_case
foo.x ||= begin
  a
rescue X => e
  log(e)
end
end

def kw_in_else_if_case
if a
  1
elsif begin
  a
rescue X => e
  log(e)
end
  b(e)
else
  c(e)
end
end

def lambda_case
-> { begin
  a
rescue X => e
  log(e)
end }
ex
end

def lvasgn_same_case
ex = begin
  a
rescue X => e
  log(e)
end
b(ex)
end

def masgn_case
x, y = begin
  a
rescue X => e
  log(e)
end, e
end

def masgn_splat_case
x, *y = *begin
  a
rescue X => e
  log(e)
end, ex
end

def masgn_target_case
foo(begin
  a
rescue X => ex
  log(ex)
end).x, y = ex
end

def match_in_case
begin
  a
rescue X => e
  log(e)
end in ^e
end

def match_pat_case
begin
  a
rescue X => e
  log(e)
end => {a:}
b(ex)
end

def nested_kwbegin_case
begin
  begin
begin
  a
rescue X => e
  log(e)
end
    b(e)
  end
  c(ex)
end
d(ex)
end

def next_args_case
loop { next begin
  a
rescue X => e
  log(e)
end, e }
end

def not__case
(not begin
  a
rescue X => ex
  log(ex)
end) && ex
end

def numblock_case
foo { _1; begin
  a
rescue X => e
  log(e)
end }
ex
end

def omit_case
if begin
  a
rescue X => e
  log(e)
end
  foo(ex: e)
end
end

def opasgn_case
x ||= begin
  a
rescue X => e
  log(e)
end
ex
end

def or_case
begin
  a
rescue X => e
  log(e)
end or b(e)
end

def parens_case
(begin
  a
rescue X => e
  log(e)
end; e)
end

def parens_one_case
(begin
  a
rescue X => e
  log(e)
end) && ex
end

def pin_expr_case
case begin
  a
rescue X => e
  log(e)
end
in ^(e) then 1
end
end

def postexe_lambda_case
->(z = begin
  a
rescue X => e
  log(e)
end) { b(ex) }
end

def range_case
(begin
  a
rescue X => e
  log(e)
end)..ex
end

def range_bare_case
begin a; rescue X => e; log(e); end..e
end

def regex_case
/#{begin
  a
rescue X => e
  log(e)
end}/ =~ ex
end

def resbody_body_case
begin
  q
rescue Y
  2
else
begin
  a
rescue X => e
  log(e)
end
end
b(ex)
end

def rescue_begin_case
begin
begin
  a
rescue X => e
  log(e)
end
rescue e
  b(e)
ensure
  c(ex)
end
end

def rescue_exc_case
begin
  q
rescue *begin
  a
rescue X => ex
  log(ex)
end, ex
  b(ex)
end
end

def rescue_reassign_case
begin
begin
  a
rescue X => e
  log(e)
end
rescue Y => e
  b(e)
else
  c(ex)
end
end

def sclass_case
class << begin
  a
rescue X => e
  log(e)
end
  b(ex)
end
end

def splat_case
[*begin
  a
rescue X => e
  log(e)
end, ex]
end

def ternary_case
(begin
  a
rescue X => e
  log(e)
end) ? ex : b(ex)
end

def ternary_bare_case
begin a; rescue X => e; log(e); end ? e : b(e)
end

def then_branch_case
if q
begin
  a
rescue X => e
  log(e)
end
else
  b(e)
end
end

def then_branch_elsif_case
if q
begin
  a
rescue X => e
  log(e)
end
elsif e
  b(e)
end
end

def then_two_case
if q
begin
  a
rescue X => e
  log(e)
end
  z(e)
else
  b(ex)
end
end

def undef_block_pass_case
foo(begin
  a
rescue X => ex
  log(ex)
end, &ex)
end

def unless_cond_case
unless begin
  a
rescue X => e
  log(e)
end
  e
else
  b(e)
end
end

def unless_else_case
unless q
  b(ex)
else
begin
  a
rescue X => e
  log(e)
end
end
end

def unless_mod_case
use(ex) unless begin
  a
rescue X => e
  log(e)
end
end

def until_cond_case
until begin
  a
rescue X => e
  log(e)
end
  b(e)
end
end

def when_body_case
case q
when 1
begin
  a
rescue X => e
  log(e)
end
when ex then d(ex)
else c(ex)
end
end

def when_cond_case
case q
when begin
  a
rescue X => e
  log(e)
end, e then b(e)
when ex then d(ex)
else c(ex)
end
end

def while_cond_case
while begin
  a
rescue X => e
  log(e)
end
  b(e)
end
end

def while_mod_case
b(ex) while begin
  a
rescue X => e
  log(e)
end
end

def while_no_body_case
while begin
  a
rescue X => e
  log(e)
end
end
end

def xstr_case
`#{begin
  a
rescue X => e
  log(e)
end} #{ex}`
end

def endless_case = begin
  a
rescue X => e
  log(e)
end
ex

def ensure_def_case
begin
  a
rescue X => e
  log(e)
end
ensure
  b(e)
end

def kwargs_super_case
  super(a: begin
  a
rescue X => e
  log(e)
end, b: ex)
end

def kwopt_case(a: begin
  a
rescue X => e
  log(e)
end, b: ex)
  c(ex)
end

def optarg_case(a = begin
  a
rescue X => e
  log(e)
end, b = ex)
  c(ex)
end

def rescue_def_case
begin
  a
rescue X => e
  log(e)
end
rescue Y
  b(e)
else
  c(e)
end

def rescue_ensure_case
begin
  a
rescue X => e
  log(e)
end
rescue Y
  b(e)
ensure
  c(ex)
end

def rescue_ensure2_case
begin
  a
rescue X => e
  log(e)
end
  z(e)
rescue Y
  b(ex)
ensure
  c(ex)
end

def return_args_case
  return begin
  a
rescue X => e
  log(e)
end, e
end

def return_one_case
  return begin
  a
rescue X => e
  log(e)
end
  b(ex)
end

def sclass2_case
  class << begin
  a
rescue X => e
  log(e)
end
    self
  end
  b(ex)
end

def splat_ret_case
  return *begin
  a
rescue X => e
  log(e)
end, ex
end

def super_args_case
  super(begin
  a
rescue X => e
  log(e)
end, e)
end

def super_block_case
  super(begin
  a
rescue X => e
  log(e)
end, e) { b(ex) }
end

def super_block2_case
  super() { begin
  a
rescue X => e
  log(e)
end }
end

def super_pass_case
  super(begin
  a
rescue X => e
  log(e)
end, &e)
end

def yield_args_case
  yield begin
  a
rescue X => e
  log(e)
end, e
end
