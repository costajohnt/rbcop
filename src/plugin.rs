//! Plugins a host program links in ([`register`]), next to the ones rbcop has built in.

use crate::config::value::{Value, parse_yaml};
use crate::cop::Registered;
use crate::helpers::cop_registry::{
    NATIVE_PLUGINS, NativePlugin, REGISTRY, built_in_owner, department_of, plugin_cop_names,
};
use std::collections::HashSet;
use std::sync::OnceLock;

/// A RuboCop plugin written in Rust: a project's own cops and their default configuration.
///
/// It loads as a plugin gem does, when a config names it under `plugins:` (or `require:`), and
/// needs no gem and no Ruby. Its cops then behave as any other plugin's: `# rubocop:disable`,
/// `--only`, `--show-cops`, config validation, `-a` and the result cache all know them.
#[derive(Clone, Copy)]
pub struct Plugin {
    /// What `plugins:` calls it, `rubocop-acme`.
    pub name: &'static str,
    /// What `rbcop -V` prints; `env!("CARGO_PKG_VERSION")` is the usual choice.
    pub version: &'static str,
    /// Its `config/default.yml`. Every cop needs an entry. An entry with no cop in `cops` is one
    /// that only the Ruby gem of this name has, which the command line leaves to RuboCop.
    pub default_yml: &'static str,
    /// Its cops, in departments of its own (`Acme/NoSleep`) or in one of RuboCop's or of a plugin
    /// rbcop has (`Lint/Mine`, `Rails/Mine`), under a name no cop has there.
    pub cops: &'static [Registered],
}

struct Table {
    /// `crate::cops::ALL`, then the registered plugins' cops.
    cops: &'static [Registered],
    registered: Vec<NativePlugin>,
}

/// Fixed by `register`, or by the first look at the cops: what rbcop knows of them is computed once.
static TABLE: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    TABLE.get_or_init(|| Table { cops: crate::cops::ALL, registered: Vec::new() })
}

/// Every cop that can run: rbcop's own, then the registered plugins'.
pub(crate) fn cops() -> &'static [Registered] {
    table().cops
}

/// The registered plugins' cops.
pub(crate) fn registered_cops() -> &'static [Registered] {
    &cops()[crate::cops::ALL.len()..]
}

/// The registered plugins.
pub(crate) fn registered() -> &'static [NativePlugin] {
    &table().registered
}

/// The built-in plugins, then the registered ones.
pub(crate) fn plugins() -> impl Iterator<Item = &'static NativePlugin> {
    NATIVE_PLUGINS.iter().chain(registered())
}

/// Makes `plugins` available to every config this process loads, by the command line
/// ([`cli::main`](crate::cli::main)) or by [`Config`](crate::Config). Call it once, first: a
/// config that does not name a plugin is unaffected by it.
///
/// Registering plugins that are registered already does nothing.
///
/// # Errors
///
/// A plugin that cannot work (a cop without a `default_yml` entry, or with the name of one that
/// RuboCop or another plugin has), or a call after a config was loaded or other plugins were
/// registered.
pub fn register(plugins: &[Plugin]) -> Result<(), String> {
    if TABLE.get().is_none() {
        let registered = plugins.iter().map(|p| native(p, plugins)).collect::<Result<Vec<_>, _>>()?;
        distinct(plugins, &registered)?;
        let cops: Vec<Registered> =
            crate::cops::ALL.iter().chain(plugins.iter().flat_map(|p| p.cops)).copied().collect();
        // Leaked once per process: cops are `&'static` everywhere.
        let _ = TABLE.set(Table { cops: Vec::leak(cops), registered });
    }
    // Set above, or before (by another thread, too). Compared by name and config: a `const` plugin's
    // cops have an address of their own in every module that names it.
    let known = |p: &Plugin| {
        table().registered.iter().any(|r| r.gem == p.name && r.default_yml == p.default_yml)
            && p.cops.iter().all(|c| registered_cops().iter().any(|k| k.name == c.name))
    };
    match plugins.iter().find(|p| !known(p)) {
        Some(p) => Err(format!("{}: register every plugin in one call, before the first config loads", p.name)),
        None => Ok(()),
    }
}

/// `p`, one of `all`, as rbcop's plugin table holds it.
fn native(p: &Plugin, all: &[Plugin]) -> Result<NativePlugin, String> {
    let err = |m: String| Err(format!("{}: {m}", p.name));
    // `./x` and `/x` are the Ruby files of a `require:`.
    if p.name.is_empty() || p.name.starts_with(['.', '/']) {
        return err("a plugin is named as a gem is, `rubocop-acme`".into());
    }
    if p.name == "rubocop" || NATIVE_PLUGINS.iter().any(|n| n.gem == p.name) {
        return err("rbcop has a plugin of this name".into());
    }
    match parse_yaml(p.default_yml) {
        Ok(Value::Map(_)) => {}
        Ok(_) => return err("default_yml is not a mapping of cops".into()),
        Err(e) => return err(format!("default_yml: {e}")),
    }
    let taken = |d: &str| {
        NATIVE_PLUGINS.iter().any(|n| n.departments.contains(&d))
            || REGISTRY.core().iter().any(|c| department_of(c) == d)
    };
    let configured = plugin_cop_names(p.default_yml);
    for (i, c) in p.cops.iter().enumerate() {
        if !configured.contains(&c.name) {
            return err(format!("{} has no entry in default_yml", c.name));
        }
        // Perhaps only since an rbcop upgrade: two cops of one name could not be told apart.
        if let Some(owner) = built_in_owner(c.name) {
            return err(format!("{} is already a cop of {owner}: rename yours, or remove it to use that one", c.name));
        }
        if taken(c.name) {
            return err(format!("{} is already a department", c.name));
        }
        if p.cops[..i].iter().any(|o| o.name == c.name) {
            return err(format!("{} is listed twice", c.name));
        }
        // The runner would call the cop once per mention.
        let (kinds, sends) = (c.cop.kinds(), c.cop.restrict_on_send());
        if repeats(kinds) || repeats(sends) {
            return err(format!("{} names a node kind or a method twice", c.name));
        }
        if kinds.iter().any(|&k| k >= crate::node_kind::COUNT) {
            return err(format!("{} has a node kind that does not exist", c.name));
        }
        if !sends.is_empty() && !kinds.contains(&crate::node_kind::CALL_NODE) {
            return err(format!("{} has restrict_on_send but not CALL_NODE among its kinds", c.name));
        }
    }
    // In a department rbcop has already, the plugin's cops are its own by name: were the department
    // the plugin's, a config that does not load it would lose RuboCop's cops there. An entry may also
    // just configure a cop of RuboCop or of another plugin, which stays theirs.
    let theirs = |n: &str| {
        built_in_owner(n).is_some()
            || all.iter().any(|o| o.name != p.name && o.cops.iter().any(|c| c.name == n))
                && !p.cops.iter().any(|c| c.name == n)
    };
    let (shared, own): (Vec<&str>, Vec<&str>) = configured.into_iter().partition(|n| taken(department_of(n)));
    let added: Vec<&str> = shared.into_iter().filter(|n| !theirs(n)).collect();
    let mut departments: Vec<&str> = own.into_iter().map(department_of).collect();
    departments.sort_unstable();
    departments.dedup();
    Ok(NativePlugin {
        gem: p.name,
        version: p.version,
        plugin_class: "",
        departments: Vec::leak(departments),
        added: Vec::leak(added),
        default_yml: p.default_yml,
        obsoletion: None,
    })
}

fn repeats<T: Eq + std::hash::Hash>(items: &[T]) -> bool {
    let mut seen = HashSet::new();
    !items.iter().all(|i| seen.insert(i))
}

/// No two plugins share a name, a department of their own or a cop. `table` has what `native` made
/// of each of `plugins`.
fn distinct(plugins: &[Plugin], table: &[NativePlugin]) -> Result<(), String> {
    for (i, p) in table.iter().enumerate() {
        for (j, o) in table[..i].iter().enumerate() {
            if o.gem == p.gem {
                return Err(format!("{}: registered twice", p.gem));
            }
            if let Some(d) = p.departments.iter().find(|d| o.departments.contains(d)) {
                return Err(format!("{}: {d} is a department of {}", p.gem, o.gem));
            }
            if let Some(c) = plugins[i].cops.iter().find(|c| plugins[j].cops.iter().any(|k| k.name == c.name)) {
                return Err(format!("{}: {} is already a cop of {}", p.gem, c.name, o.gem));
            }
        }
    }
    Ok(())
}
