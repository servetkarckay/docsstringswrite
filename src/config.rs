use crate::util::{config_path, read_json, write_json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::env;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub include_examples: bool,
    pub examples_only_public_or_extern: bool,
    pub include_safety_details: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            include_examples: true,
            examples_only_public_or_extern: false,
            include_safety_details: false,
        }
    }
}

pub fn load() -> Config {
    let mut config: Config = read_json(&config_path())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if let Ok(v) = env::var("DOCSSTRINGSWRITE_INCLUDE_EXAMPLES") {
        config.include_examples = matches!(v.trim(), "1" | "true" | "yes" | "on");
    }
    if let Ok(v) = env::var("DOCSSTRINGSWRITE_EXAMPLES_ONLY_PUBLIC") {
        config.examples_only_public_or_extern = matches!(v.trim(), "1" | "true" | "yes" | "on");
    }
    if let Ok(v) = env::var("DOCSSTRINGSWRITE_INCLUDE_SAFETY_DETAILS") {
        config.include_safety_details = matches!(v.trim(), "1" | "true" | "yes" | "on");
    }
    config
}

pub fn set(key: &str, value: bool) -> anyhow::Result<()> {
    let mut config = load();
    match key {
        "include_examples" => config.include_examples = value,
        "examples_only_public_or_extern" => config.examples_only_public_or_extern = value,
        "include_safety_details" => config.include_safety_details = value,
        _ => anyhow::bail!("unknown config key '{}'; expected include_examples, examples_only_public_or_extern or include_safety_details", key),
    }
    write_json(&config_path(), &serde_json::to_value(&config)?)
}

pub fn to_json(config: &Config) -> serde_json::Value {
    serde_json::to_value(config).unwrap_or_else(|_| json!({}))
}
