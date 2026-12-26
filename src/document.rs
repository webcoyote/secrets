//! Method 3: a 1Password document (a Secure Note item), one concealed field
//! per setting, labelled with the setting's name. example.env explains each.

use anyhow::Result;
use serde_json::{Value, json};

use crate::exit;
use crate::settings::{Project, line_name};
use crate::store::{Store, ValueSource, import_values, op, report_import};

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
    fn item(&self, quiet: bool) -> Result<Value> {
        let out = op(
            &[
                "item",
                "get",
                &self.document,
                "--vault",
                &self.vault,
                "--format=json",
            ],
            None,
            quiet,
        )
        .map_err(|_| {
            exit(
                1,
                format!(
                    "Couldn't read {}: run `secrets import` first?",
                    self.label()
                ),
            )
        })?;
        Ok(serde_json::from_slice(&out)?)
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
        let item = self.item(false)?;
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
        let mut item = self.item(false)?;
        let value = value()?;
        put(&mut item, name, &value);
        self.save(&item)
    }

    fn import(&self, force: bool) -> Result<()> {
        let (values, overwrite) = import_values(self.project, force)?;
        let Ok(mut item) = self.item(true) else {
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
            return Ok(());
        };

        let tagged = item["tags"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t == TAG));
        if !tagged {
            return Err(exit(
                1,
                format!(
                    "{} exists but wasn't made by this tool (no {TAG} tag); not changing it",
                    self.label()
                ),
            ));
        }
        let have: Vec<String> = settings(&item)
            .filter_map(|f| f["label"].as_str().map(String::from))
            .collect();
        let (mut added, mut overwrote, mut kept) = (Vec::new(), Vec::new(), Vec::new());
        for (name, value) in &values {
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
        Ok(())
    }

    /// example.env, each setting the document has replaced by its op://
    /// reference. Vault and item by ID: names may contain spaces.
    fn refs(&self) -> Result<String> {
        let item = self.item(false)?;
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
