//! Plugins whose rules are no file. Most plugins give RuboCop the path of their `config/default.yml`
//! (LintRoller `type: :path`). standard-performance and standard-rails have no cops: their plugin
//! class loads the cops of rubocop-performance or rubocop-rails, without those gems' own plugin,
//! and builds the config in Ruby (`type: :object`) from its `config/base.yml` and the default.yml
//! of that gem. This builds the same Hash from the vendored files.

use super::value::{Map, Value, parse_yaml_file};
use crate::helpers::cop_registry::{NativePlugin, native_plugin};
use std::sync::Arc;

struct ObjectRules {
    gem: &'static str,
    /// The plugin whose cops its `rules` method loads.
    upstream: &'static str,
    /// The gem's config files by name, `base.yml` first.
    files: &'static [(&'static str, &'static str)],
}

const OBJECT_RULES: &[ObjectRules] = &[
    ObjectRules {
        gem: "standard-performance",
        upstream: "rubocop-performance",
        files: &[
            ("base.yml", include_str!("../../config/plugins/standard-performance.yml")),
            ("ruby-1.8.yml", include_str!("../../config/plugins/standard-performance-ruby-1.8.yml")),
            ("ruby-1.9.yml", include_str!("../../config/plugins/standard-performance-ruby-1.9.yml")),
            ("ruby-2.0.yml", include_str!("../../config/plugins/standard-performance-ruby-2.0.yml")),
            ("ruby-2.1.yml", include_str!("../../config/plugins/standard-performance-ruby-2.1.yml")),
            ("ruby-2.2.yml", include_str!("../../config/plugins/standard-performance-ruby-2.2.yml")),
        ],
    },
    ObjectRules {
        gem: "standard-rails",
        upstream: "rubocop-rails",
        files: &[("base.yml", include_str!("../../config/plugins/standard-rails.yml"))],
    },
];

fn object_rules(gem: &str) -> Option<&'static ObjectRules> {
    OBJECT_RULES.iter().find(|r| r.gem == gem)
}

/// The plugin whose cops `gem`'s rules load, when `gem` is one of these plugins.
pub fn upstream(gem: &str) -> Option<&'static NativePlugin> {
    native_plugin(object_rules(gem)?.upstream)
}

/// The gem's `config/base.yml`, whose entries are the cops its rules configure.
pub fn base_yml(gem: &str) -> Option<&'static str> {
    Some(object_rules(gem)?.files[0].1)
}

/// The file whose path RuboCop gives the config (`plugin.method(:rules).source_location`).
pub fn label(gem: &str) -> String {
    format!("{gem}/lib/{}/plugin.rb", gem.replace('-', "/"))
}

/// What the plugin's `rules` method returns for a config with this target Ruby version, given the
/// plugin's own options (the Hash of a `plugins:` entry). None when `gem` is not one of these.
pub fn build(gem: &str, target_ruby: f64, options: Option<&Map>) -> Result<Option<Map>, String> {
    let Some(rules) = object_rules(gem) else { return Ok(None) };
    let Some(upstream) = native_plugin(rules.upstream) else { return Ok(None) };
    let upstream_yml = yaml(upstream.default_yml, &format!("{}/config/default.yml", upstream.gem))?;
    let built = match gem {
        "standard-performance" => {
            let own = load_with_inheritance(rules, performance_file(target_ruby))?;
            merge_upstream_metadata(own, &upstream_yml)
        }
        _ => {
            let mut own = load_with_inheritance(rules, "base.yml")?;
            // `rules["AllCops"]["TargetRailsVersion"] = @config["target_rails_version"]`
            if let Some(version) = options.and_then(|o| o.get("target_rails_version"))
                && let Some(all) = own.map_mut("AllCops")
            {
                all.insert("TargetRailsVersion", version.clone());
            }
            sanitize_rails(merge_upstream_metadata(own, &upstream_yml))
        }
    };
    Ok(Some(built))
}

fn yaml(text: &str, label: &str) -> Result<Map, String> {
    match parse_yaml_file(text, label)? {
        Value::Map(m) => Ok(Arc::unwrap_or_clone(m)),
        _ => Ok(Map::default()),
    }
}

/// Standard::Performance::DeterminesYamlPath#determine.
fn performance_file(target_ruby: f64) -> &'static str {
    match target_ruby {
        v if v < 1.9 => "ruby-1.8.yml",
        v if v < 2.0 => "ruby-1.9.yml",
        v if v < 2.1 => "ruby-2.0.yml",
        v if v < 2.2 => "ruby-2.1.yml",
        v if v < 2.3 => "ruby-2.2.yml",
        _ => "base.yml",
    }
}

/// Standard::Performance::LoadsYamlWithInheritance#load: `inherit_from` names one parent file,
/// whose sections the child's are merged into, one level deep.
fn load_with_inheritance(rules: &ObjectRules, name: &str) -> Result<Map, String> {
    let text = rules.files.iter().find(|(n, _)| *n == name).map_or("", |(_, t)| t);
    let mut own = yaml(text, &format!("{}/config/{name}", rules.gem))?;
    let Some(parent) = own.remove("inherit_from").and_then(|p| p.as_string()) else { return Ok(own) };
    let mut merged = load_with_inheritance(rules, parent.trim_start_matches("./"))?;
    for (key, value) in own.0 {
        let value = match (merged.get(&key), value) {
            (Some(Value::Map(parent)), Value::Map(child)) => {
                let mut section = Map::clone(parent);
                section.insert_all(Arc::unwrap_or_clone(child).0);
                Value::Map(section.into())
            }
            (_, value) => value,
        };
        merged.insert(key, value);
    }
    Ok(merged)
}

/// LintRoller::Support::MergesUpstreamMetadata#merge: the plugin's sections, each with the keys of
/// the upstream section of the same name that it does not set itself. Upstream sections the plugin
/// does not name are left out.
fn merge_upstream_metadata(mut plugin: Map, upstream: &Map) -> Map {
    for (key, value) in &mut plugin.0 {
        if let (Value::Map(own), Some(Value::Map(theirs))) = (&mut *value, upstream.get(key)) {
            let own = Arc::make_mut(own);
            for (k, v) in &theirs.0 {
                if !own.contains(k) {
                    own.0.push((k.clone(), v.clone()));
                }
            }
        }
    }
    plugin
}

/// Standard::Rails::Plugin#sanitize_rules.
fn sanitize_rails(mut rules: Map) -> Map {
    // The cops of RuboCop that rubocop-rails gives more options.
    for cop in [
        "Style/InvertibleUnlessCondition",
        "Lint/SafeNavigationChain",
        "Lint/UselessAccessModifier",
        "Lint/UselessMethodDefinition",
    ] {
        rules.remove(cop);
    }
    if let Some(all) = rules.map_mut("AllCops") {
        all.remove("MigratedSchemaVersion");
        if all.get("TargetRailsVersion") == Some(&Value::Null) {
            all.remove("TargetRailsVersion");
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(text: &str) -> Map {
        yaml(text, "test").unwrap()
    }

    #[test]
    fn upstream_fills_in_only_what_the_plugin_names() {
        let plugin = map("A/Cop:\n  Enabled: false\nB/Cop:\n  Enabled: true\n  Max: 3\nAllCops:\n  X: 1\n");
        let upstream = map(
            "A/Cop:\n  Description: a\n  Enabled: true\n  Include:\n    - lib/**\nC/Cop:\n  Enabled: true\nAllCops:\n  X: 2\n  Y: 3\n",
        );
        let merged = merge_upstream_metadata(plugin, &upstream);
        assert_eq!(merged.keys().collect::<Vec<_>>(), ["A/Cop", "B/Cop", "AllCops"]);
        // The plugin's keys first and unchanged, then the upstream keys it lacks.
        let a = merged.map("A/Cop").unwrap();
        assert_eq!(a.keys().collect::<Vec<_>>(), ["Enabled", "Description", "Include"]);
        assert_eq!(a.bool("Enabled"), Some(false));
        assert_eq!(merged.map("B/Cop").unwrap().keys().collect::<Vec<_>>(), ["Enabled", "Max"]);
        let all = merged.map("AllCops").unwrap();
        assert_eq!((all.int("X"), all.int("Y")), (Some(1), Some(3)));
    }

    #[test]
    fn standard_performance_picks_the_file_of_the_target_ruby() {
        assert_eq!(performance_file(1.8), "ruby-1.8.yml");
        assert_eq!(performance_file(2.0), "ruby-2.0.yml");
        assert_eq!(performance_file(2.2), "ruby-2.2.yml");
        assert_eq!(performance_file(2.3), "base.yml");
        let enabled = |target: f64, cop: &str| {
            build("standard-performance", target, None).unwrap().unwrap().map(cop).unwrap().bool("Enabled")
        };
        // ruby-2.2.yml turns one cop off, and ruby-1.9.yml three more, through `inherit_from`.
        assert_eq!(enabled(3.4, "Performance/ConcurrentMonotonicTime"), Some(true));
        assert_eq!(enabled(2.0, "Performance/ConcurrentMonotonicTime"), Some(false));
        assert_eq!(enabled(2.0, "Performance/StartWith"), Some(true));
        assert_eq!(enabled(1.9, "Performance/StartWith"), Some(false));
        assert_eq!(enabled(1.9, "Performance/ConcurrentMonotonicTime"), Some(false));
    }

    #[test]
    fn standard_performance_has_an_entry_for_every_upstream_cop() {
        let built = build("standard-performance", 3.4, None).unwrap().unwrap();
        let upstream = native_plugin("rubocop-performance").unwrap();
        for cop in crate::helpers::cop_registry::plugin_cop_names(upstream.default_yml) {
            let entry = built.map(cop).unwrap_or_else(|| panic!("no entry for {cop}"));
            assert!(entry.contains("Description"), "{cop}");
        }
    }

    #[test]
    fn standard_rails_sanitizes_its_rules() {
        let built = build("standard-rails", 3.4, None).unwrap().unwrap();
        // rubocop-rails' own settings for RuboCop's cops are not part of the rules.
        for cop in
            ["Lint/SafeNavigationChain", "Style/InvertibleUnlessCondition", "Style/SymbolProc", "Lint/NumberConversion"]
        {
            assert!(!built.contains(cop), "{cop}");
        }
        let all = built.map("AllCops").unwrap();
        assert!(!all.contains("MigratedSchemaVersion") && !all.contains("TargetRailsVersion"));
        assert_eq!(all.bool("ActiveSupportExtensionsEnabled"), Some(true));
        // Its Exclude is its own list, not rubocop-rails'.
        assert!(!all.strings("Exclude").iter().any(|e| e.contains("app/assets")));
        assert_eq!(built.map("Rails/Output").unwrap().bool("Enabled"), Some(true));
        assert!(built.map("Rails/Output").unwrap().contains("Include"));

        let options = map("target_rails_version: 7.1\n");
        let built = build("standard-rails", 3.4, Some(&options)).unwrap().unwrap();
        assert_eq!(built.map("AllCops").unwrap().get("TargetRailsVersion"), Some(&Value::Float(7.1)));
    }
}
