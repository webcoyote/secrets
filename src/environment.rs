//! Method 2: a 1Password Environment, one secret per setting.

use anyhow::{Context, Result};
use serde_json::json;

use crate::settings::Project;
use crate::store::{
    Store, ValueSource, import_values, op, op_json, report_extra_import, report_import,
};

pub struct EnvironmentStore<'a> {
    pub project: &'a Project,
    /// Environment name or ID
    pub environment: String,
}

impl EnvironmentStore<'_> {
    /// Create or edit secret NAME; the value goes through stdin as JSON.
    fn write(&self, action: &str, name: &str, value: &str) -> Result<()> {
        let input = serde_json::to_vec(&json!({ "value": value }))?;
        op(
            &[
                "environment",
                "secret",
                action,
                name,
                "-",
                "--environment",
                &self.environment,
            ],
            Some(&input),
            false,
        )?;
        Ok(())
    }
}

impl Store for EnvironmentStore<'_> {
    fn label(&self) -> String {
        format!("1Password Environment {}", self.environment)
    }

    fn stored(&self) -> Result<Vec<(String, String)>> {
        let list = op_json(
            &[
                "environment",
                "secret",
                "list",
                &self.environment,
                "--reveal",
                "--format=json",
            ],
            false,
        )
        .with_context(|| format!("Couldn't read {} (run `secrets import`?)", self.label()))?;
        Ok(list
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or_default()
            .iter()
            .filter_map(|s| {
                let name = s["name"].as_str()?.to_string();
                Some((name, s["value"].as_str().unwrap_or("").to_string()))
            })
            .collect())
    }

    fn set(&self, name: &str, value: ValueSource) -> Result<()> {
        let exists = self.stored()?.iter().any(|(n, _)| n == name);
        let value = value()?;
        self.write(if exists { "edit" } else { "create" }, name, &value)
    }

    fn import(&self, force: bool) -> Result<()> {
        let import = import_values(self.project, force, self.allows_new_names())?;
        let (values, overwrite) = (&import.values, &import.overwrite);
        if op(&["environment", "get", &self.environment], None, true).is_err() {
            op(&["environment", "create", &self.environment], None, false)?;
            println!("Created Environment {}", self.environment);
        }
        let have: Vec<String> = self.stored()?.into_iter().map(|(n, _)| n).collect();
        let (mut added, mut overwrote, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        for (name, value) in values {
            if !have.contains(name) {
                self.write("create", name, value)?;
                added.push(name.clone());
            } else if overwrite.contains(name) {
                self.write("edit", name, value)?;
                overwrote.push(name.clone());
            } else {
                kept.push(name.clone());
            }
        }
        report_import(&added, &overwrote, &kept, force);
        report_extra_import(&import.extra, self.allows_new_names());
        Ok(())
    }

    fn allows_new_names(&self) -> bool {
        true
    }
}
