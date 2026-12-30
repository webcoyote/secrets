//! Method 3: a 1Password document (a Secure Note item), one concealed field
//! per setting, labelled with the setting's name. example.env explains each.

use std::io::Write;

use anyhow::Result;
use serde_json::{Value, json};

use crate::exit;
use crate::settings::{Project, line_name};
use crate::store::{
    Store, ValueSource, import_values, op, op_json, op_or_stderr, report_extra_import,
    report_import,
};

/// Marks documents this tool made; others are never changed. The
/// op-doc-* scripts in env-secrets-compared use the same tag.
const TAG: &str = "op-doc";

pub struct DocumentStore<'a> {
    pub project: &'a Project,
    pub vault: String,
    pub document: String,
}

impl DocumentStore<'_> {
    /// The item as JSON, values included.
    fn item(&self) -> Result<Value> {
        self.find_item(true)?.ok_or_else(|| {
            exit(
                1,
                format!(
                    "Couldn't read {}: run `secrets import` first?",
                    self.label()
                ),
            )
        })
    }

    /// The item as JSON, or None if op can't get it, after showing op's
    /// error message if SHOW_ERRORS. A missing vault is an error instead.
    fn find_item(&self, show_errors: bool) -> Result<Option<Value>> {
        let args = [
            "item",
            "get",
            &self.document,
            "--vault",
            &self.vault,
            "--format=json",
        ];
        match op_or_stderr(&args)? {
            Ok(out) => Ok(Some(serde_json::from_slice(&out)?)),
            Err(stderr) => {
                if let Some(e) = self.missing_vault() {
                    return Err(e);
                }
                if show_errors {
                    std::io::stderr().write_all(&stderr)?;
                }
                Ok(None)
            }
        }
    }

    /// An error saying the vault doesn't exist, and in which account, if
    /// op lists the account's vaults and it isn't one of them. None when op
    /// can't list them (1Password locked, op signed out...): the vault
    /// isn't known to be the problem. Reads op's JSON, not its messages.
    fn missing_vault(&self) -> Option<anyhow::Error> {
        let vaults = op_json(&["vault", "list", "--format=json"], true).ok()?;
        let exists = vaults.as_array()?.iter().any(|v| {
            v["id"] == self.vault.as_str()
                || v["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&self.vault))
        });
        if exists {
            return None;
        }
        let url = op_json(&["whoami", "--format=json"], true)
            .ok()
            .and_then(|w| w["url"].as_str().map(String::from))
            .unwrap_or_default();
        let host = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(&url);
        let host = host.strip_suffix('/').unwrap_or(host);
        let account = if host.is_empty() {
            "this 1Password account".to_string()
        } else {
            format!("1Password account {host}")
        };
        Some(exit(
            1,
            format!(
                "\"{}\" isn't a vault in {account}.\n\
                 Pass --vault with a vault from `op vault list`, or set OP_ACCOUNT (in .envrc.local) to use another account.",
                self.vault
            ),
        ))
    }

    /// Refuses to change ITEM unless this tool made it: another item in the
    /// vault may have the document's name.
    fn check_tagged(&self, item: &Value) -> Result<()> {
        let tagged = item["tags"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t == TAG));
        if tagged {
            return Ok(());
        }
        Err(exit(
            1,
            format!(
                "{} exists but wasn't made by this tool (no {TAG} tag); not changing it",
                self.label()
            ),
        ))
    }

    /// Save ITEM (JSON through stdin).
    fn save(&self, item: &Value) -> Result<()> {
        let id = item["id"].as_str().unwrap_or_default();
        op(
            &["item", "edit", id, "--vault", &self.vault],
            Some(&serde_json::to_vec(item)?),
            false,
        )?;
        Ok(())
    }
}

/// The item's setting fields: those without a purpose (not the notes).
fn settings(item: &Value) -> impl Iterator<Item = &Value> {
    item["fields"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|f| f["purpose"].is_null() && f["label"] != "notesPlain")
}

fn field(name: &str, value: &str) -> Value {
    json!({ "id": name, "label": name, "type": "CONCEALED", "value": value })
}

/// Set NAME's field in ITEM, adding it if missing.
fn put(item: &mut Value, name: &str, value: &str) {
    let fields = item["fields"].as_array_mut();
    let Some(fields) = fields else {
        item["fields"] = json!([field(name, value)]);
        return;
    };
    match fields.iter_mut().find(|f| f["label"] == name) {
        Some(f) => f["value"] = json!(value),
        None => fields.push(field(name, value)),
    }
}

impl Store for DocumentStore<'_> {
    fn label(&self) -> String {
        format!("1Password document {} in {}", self.document, self.vault)
    }

    fn stored(&self) -> Result<Vec<(String, String)>> {
        let item = self.item()?;
        Ok(settings(&item)
            .filter_map(|f| {
                Some((
                    f["label"].as_str()?.to_string(),
                    f["value"].as_str().unwrap_or("").to_string(),
                ))
            })
            .collect())
    }

    fn set(&self, name: &str, value: ValueSource) -> Result<()> {
        let mut item = self.item()?;
        self.check_tagged(&item)?;
        let value = value()?;
        put(&mut item, name, &value);
        self.save(&item)
    }

    fn import(&self, force: bool) -> Result<()> {
        let import = import_values(self.project, force, self.allows_new_names())?;
        let (values, overwrite) = (&import.values, &import.overwrite);
        let Some(mut item) = self.find_item(false)? else {
            let mut fields = vec![json!({
                "id": "notesPlain", "type": "STRING", "purpose": "NOTES", "label": "notesPlain",
                "value": "Project settings, one field per setting. example.env in the repo explains each one; the secrets tool manages them."
            })];
            fields.extend(values.iter().map(|(n, v)| field(n, v)));
            let new = json!({ "title": self.document, "category": "SECURE_NOTE", "tags": [TAG], "fields": fields });
            op(
                &["item", "create", "--vault", &self.vault, "-"],
                Some(&serde_json::to_vec(&new)?),
                false,
            )?;
            let names: Vec<&str> = values.iter().map(|(n, _)| n.as_str()).collect();
            println!("Created {}: {}", self.label(), names.join(" "));
            report_extra_import(&import.extra, self.allows_new_names());
            return Ok(());
        };

        self.check_tagged(&item)?;
        let have: Vec<String> = settings(&item)
            .filter_map(|f| f["label"].as_str().map(String::from))
            .collect();
        let (mut added, mut overwrote, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        for (name, value) in values {
            if !have.contains(name) {
                put(&mut item, name, value);
                added.push(name.clone());
            } else if overwrite.contains(name) {
                put(&mut item, name, value);
                overwrote.push(name.clone());
            } else {
                kept.push(name.clone());
            }
        }
        if !added.is_empty() || !overwrote.is_empty() {
            self.save(&item)?;
        }
        report_import(&added, &overwrote, &kept, force);
        report_extra_import(&import.extra, self.allows_new_names());
        Ok(())
    }

    /// example.env, each setting the document has replaced by its op://
    /// reference. Vault and item by ID: names may contain spaces.
    fn refs(&self) -> Result<String> {
        let item = self.item()?;
        let (vault, id) = (
            item["vault"]["id"].as_str().unwrap_or_default(),
            item["id"].as_str().unwrap_or_default(),
        );
        let have: Vec<&str> = settings(&item)
            .filter_map(|f| f["label"].as_str())
            .collect();
        let mut out = String::new();
        for line in self.project.example.text().lines() {
            match line_name(line) {
                Some(name) if have.contains(&name) => {
                    out.push_str(&format!("{name}=op://{vault}/{id}/{name}"))
                }
                _ => out.push_str(line),
            }
            out.push('\n');
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_replaces_or_adds() {
        let mut item = json!({ "fields": [
            { "id": "notesPlain", "label": "notesPlain", "purpose": "NOTES", "value": "n" },
            field("A", "1"),
        ]});
        put(&mut item, "A", "2");
        put(&mut item, "B", "3");
        let got: Vec<(&str, &str)> = settings(&item)
            .map(|f| (f["label"].as_str().unwrap(), f["value"].as_str().unwrap()))
            .collect();
        assert_eq!(got, [("A", "2"), ("B", "3")]);
    }
}
