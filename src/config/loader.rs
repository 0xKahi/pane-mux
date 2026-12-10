//! Optional user files layered over validated built-in presets.

use std::{io::ErrorKind, path::Path};

use anyhow::{Context, Result};

use super::{
    Config, Theme,
    keymap::{Keymap, section::KeymapFile},
    merge, paths, preset,
};

/// Fully loaded settings, bindings, and appearance for the picker.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub config: Config,
    pub keymap: Keymap,
    pub theme: Theme,
}

/// Load user files from the environment-selected configuration directory.
pub fn load() -> Result<Loaded> {
    load_from(paths::config_dir().as_deref())
}

/// Load optional files from a directory, or only presets when no directory is given.
pub fn load_from(dir: Option<&Path>) -> Result<Loaded> {
    let dir = dir
        .map(|dir| {
            if dir.is_absolute() {
                Ok(dir.to_path_buf())
            } else {
                std::env::current_dir()
                    .context("cannot resolve configuration directory")
                    .map(|cwd| cwd.join(dir))
            }
        })
        .transpose()?;
    let dir = dir.as_deref();

    // Parse each preset once; layering reuses its table or binding definitions.
    let config_preset =
        merge::from_toml(&preset::config(), None).context("preset config-default.toml")?;
    let config = layer(dir, "config", |user| {
        Config::from_table(merge::overlay(config_preset.clone(), user)?)
    })?;
    let keymap_preset: KeymapFile = toml::from_str(&preset::keymap())
        .context("invalid preset keymap.toml")
        .context("preset keymap-default.toml")?;
    let keymap = layer(dir, "keymap", |user| {
        Keymap::from_preset(keymap_preset.clone(), user)
    })?;
    let theme_preset =
        merge::from_toml(&preset::theme(), None).context("preset theme-default.toml")?;
    let theme = layer(dir, "theme", |user| {
        Theme::from_table(merge::overlay(theme_preset.clone(), user)?)
    })?;
    Ok(Loaded {
        config,
        keymap,
        theme,
    })
}

/// Validate the preset independently before attributing overlay errors to a user file.
fn layer<T>(dir: Option<&Path>, name: &str, load: impl Fn(Option<&str>) -> Result<T>) -> Result<T> {
    let default = load(None).with_context(|| format!("preset {name}-default.toml"))?;
    if let Some(dir) = dir {
        let path = dir.join(format!("{name}.toml"));
        if let Some(text) = read_optional(&path)? {
            return load(Some(&text)).with_context(|| path.display().to_string());
        }
    }
    Ok(default)
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| path.display().to_string()),
    }
}
