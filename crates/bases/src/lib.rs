use std::collections::BTreeMap;

use cottonmd_markdown::ParsedNote;
use cottonmd_vault::VaultFile;

pub mod format;
pub mod formula;

pub use format::{parse_base_yaml, serialize_base_yaml, BaseFileSpec};
pub use formula::{cmp_values, eval_formula, BaseValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseViewKind {
    Table,
    Cards,
    List,
    Kanban,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterPredicate {
    FolderPrefix(String),
    HasTag(String),
    PropertyEquals { key: String, value: String },
    PropertyExists(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseViewSpec {
    pub name: String,
    pub kind: BaseViewKind,
    pub columns: Vec<String>,
    pub filters: Vec<FilterPredicate>,
    pub sort_by: Option<String>,
    pub descending: bool,
    pub group_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRow {
    pub path: String,
    pub title: String,
    pub values: BTreeMap<String, String>,
}

pub fn query_view(spec: &BaseViewSpec, items: &[(&VaultFile, &ParsedNote)]) -> Vec<BaseRow> {
    query_view_with_formulas(spec, &BTreeMap::new(), items)
}

pub fn query_view_with_formulas(
    spec: &BaseViewSpec,
    formulas: &BTreeMap<String, String>,
    items: &[(&VaultFile, &ParsedNote)],
) -> Vec<BaseRow> {
    let mut rows: Vec<BaseRow> = items
        .iter()
        .filter(|(file, note)| matches_all(&spec.filters, file, note))
        .map(|(file, note)| {
            let mut values = BTreeMap::new();
            for col in &spec.columns {
                let val = resolve_column(col, formulas, file, note);
                values.insert(col.clone(), val);
            }
            if let Some(ref group_col) = spec.group_by {
                values
                    .entry(group_col.clone())
                    .or_insert_with(|| resolve_column(group_col, formulas, file, note));
            }
            BaseRow {
                path: file.relative_path.clone(),
                title: file.stem.clone(),
                values,
            }
        })
        .collect();

    if let Some(ref sort_col) = spec.sort_by {
        rows.sort_by(|a, b| {
            let va = BaseValue::Text(a.values.get(sort_col).cloned().unwrap_or_default());
            let vb = BaseValue::Text(b.values.get(sort_col).cloned().unwrap_or_default());
            if spec.descending {
                cmp_values(&vb, &va)
            } else {
                cmp_values(&va, &vb)
            }
        });
    }

    rows
}

pub fn group_rows(rows: &[BaseRow], group_col: &str) -> Vec<(String, Vec<BaseRow>)> {
    let mut groups: BTreeMap<String, Vec<BaseRow>> = BTreeMap::new();
    for row in rows {
        let key = row
            .values
            .get(group_col)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("(empty)")
            .to_string();
        groups.entry(key).or_default().push(row.clone());
    }
    groups.into_iter().collect()
}

pub fn numeric_summary(rows: &[BaseRow], col: &str) -> Option<(usize, f64, f64)> {
    let mut count = 0usize;
    let mut sum = 0.0f64;
    for row in rows {
        if let Some(val) = row.values.get(col) {
            if let Ok(num) = val.trim().parse::<f64>() {
                count += 1;
                sum += num;
            }
        }
    }
    (count > 0).then(|| (count, sum, sum / count as f64))
}

pub fn export_csv(columns: &[String], rows: &[BaseRow]) -> String {
    let mut out = String::new();
    let header: Vec<String> = columns.iter().map(|c| csv_escape(c)).collect();
    out.push_str(&header.join(","));
    out.push('\n');

    for row in rows {
        let cells: Vec<String> = columns
            .iter()
            .map(|c| {
                let val = row.values.get(c).map(String::as_str).unwrap_or("");
                csv_escape(val)
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }

    out
}

fn matches_all(filters: &[FilterPredicate], file: &VaultFile, note: &ParsedNote) -> bool {
    filters.iter().all(|pred| match pred {
        FilterPredicate::FolderPrefix(prefix) => file.relative_path.starts_with(prefix),
        FilterPredicate::HasTag(tag) => note.tags.iter().any(|t| t == tag),
        FilterPredicate::PropertyEquals { key, value } => {
            note.properties.get(key).map(String::as_str) == Some(value.as_str())
        }
        FilterPredicate::PropertyExists(key) => note.properties.contains_key(key),
    })
}

fn resolve_column(
    col: &str,
    formulas: &BTreeMap<String, String>,
    file: &VaultFile,
    note: &ParsedNote,
) -> String {
    if let Some(formula_name) = col.strip_prefix("formula.") {
        if let Some(expr) = formulas.get(formula_name) {
            return eval_formula(expr, &|key| lookup_base_value(key, file, note))
                .map(|v| v.as_display())
                .unwrap_or_else(|e| format!("#ERR: {e}"));
        }
    }
    lookup_base_value(col, file, note).as_display()
}

fn lookup_base_value(key: &str, file: &VaultFile, note: &ParsedNote) -> BaseValue {
    match key {
        "file.name" => BaseValue::Text(file.stem.clone()),
        "file.path" => BaseValue::Text(file.relative_path.clone()),
        "file.folder" => BaseValue::Text(
            file.relative_path
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder)
                .to_string(),
        ),
        "file.size" => BaseValue::Number(file.size_bytes as f64),
        "file.tags" => BaseValue::List(note.tags.clone()),
        other => match note.properties.get(other) {
            Some(v) => {
                if let Ok(n) = v.trim().parse::<f64>() {
                    BaseValue::Number(n)
                } else if v.eq_ignore_ascii_case("true") {
                    BaseValue::Bool(true)
                } else if v.eq_ignore_ascii_case("false") {
                    BaseValue::Bool(false)
                } else {
                    BaseValue::Text(v.clone())
                }
            }
            None => BaseValue::Null,
        },
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cottonmd_markdown::parse_note;
    use cottonmd_vault::EntryKind;

    #[test]
    fn filters_sorts_and_exports_csv() {
        let f1 = VaultFile {
            relative_path: "Projects/Beta.md".into(),
            stem: "Beta".into(),
            extension: Some("md".into()),
            kind: EntryKind::Markdown,
            size_bytes: 120,
            modified: None,
            created: None,
        };
        let f2 = VaultFile {
            relative_path: "Projects/Alpha.md".into(),
            stem: "Alpha".into(),
            extension: Some("md".into()),
            kind: EntryKind::Markdown,
            size_bytes: 90,
            modified: None,
            created: None,
        };
        let n1 = parse_note("---\nstatus: active\n---\n#project");
        let n2 = parse_note("---\nstatus: active\n---\n#project");

        let spec = BaseViewSpec {
            name: "Active Projects".into(),
            kind: BaseViewKind::Table,
            columns: vec!["file.name".into(), "status".into()],
            filters: vec![
                FilterPredicate::FolderPrefix("Projects/".into()),
                FilterPredicate::PropertyEquals {
                    key: "status".into(),
                    value: "active".into(),
                },
            ],
            sort_by: Some("file.name".into()),
            descending: false,
            group_by: None,
        };

        let rows = query_view(&spec, &[(&f1, &n1), (&f2, &n2)]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Alpha");
        let csv = export_csv(&spec.columns, &rows);
        assert_eq!(csv, "file.name,status\nAlpha,active\nBeta,active\n");
    }

    #[test]
    fn evaluates_formula_columns_and_grouping() {
        let f1 = VaultFile {
            relative_path: "Tasks/A.md".into(),
            stem: "A".into(),
            extension: Some("md".into()),
            kind: EntryKind::Markdown,
            size_bytes: 2048,
            modified: None,
            created: None,
        };
        let n1 = parse_note("---\nstatus: todo\n---\n");
        let mut formulas = BTreeMap::new();
        formulas.insert("kb".into(), "round(file.size / 1024)".into());
        let spec = BaseViewSpec {
            name: "Board".into(),
            kind: BaseViewKind::Kanban,
            columns: vec!["file.name".into(), "formula.kb".into()],
            filters: vec![],
            sort_by: None,
            descending: false,
            group_by: Some("status".into()),
        };
        let rows = query_view_with_formulas(&spec, &formulas, &[(&f1, &n1)]);
        assert_eq!(rows[0].values["formula.kb"], "2");
        let groups = group_rows(&rows, "status");
        assert_eq!(groups[0].0, "todo");
        assert_eq!(numeric_summary(&rows, "formula.kb"), Some((1, 2.0, 2.0)));
    }
}
