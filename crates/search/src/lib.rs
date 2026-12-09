use cottonmd_markdown::{parse_note, ParsedNote};

pub mod fuzzy;
pub mod query;

pub use fuzzy::{fuzzy_match, FuzzyMatch};
use query::{parse_query, SearchTerm, SearchTermKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedDocument {
    pub path: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: String,
    pub line: usize,
    pub snippet: String,
    pub score: u32,
}

#[derive(Debug, Clone)]
struct Entry {
    doc: IndexedDocument,
    parsed: ParsedNote,
}

#[derive(Debug, Default)]
pub struct SearchIndex {
    entries: Vec<Entry>,
}

impl SearchIndex {
    pub fn insert(&mut self, doc: IndexedDocument) {
        let parsed = parse_note(&doc.body);
        if let Some(existing) = self.entries.iter_mut().find(|e| e.doc.path == doc.path) {
            existing.doc = doc;
            existing.parsed = parsed;
        } else {
            self.entries.push(Entry { doc, parsed });
        }
    }

    pub fn search(&self, raw_query: &str, limit: usize) -> Vec<SearchHit> {
        let ast = parse_query(raw_query);
        if ast.or_clauses.is_empty() {
            return Vec::new();
        }

        let mut hits = Vec::new();
        for entry in &self.entries {
            if let Some(hit) = evaluate_document(entry, &ast.or_clauses) {
                hits.push(hit);
            }
        }

        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
        hits.truncate(limit);
        hits
    }
}

fn evaluate_document(entry: &Entry, or_clauses: &[Vec<SearchTerm>]) -> Option<SearchHit> {
    let mut best_hit: Option<SearchHit> = None;
    for clause in or_clauses {
        let mut matched_line: Option<(usize, String, u32)> = None;
        let mut all_ok = true;
        for term in clause {
            match match_term(entry, term) {
                Some((line, snippet, score)) => {
                    if !term.negated && (matched_line.is_none() || score > matched_line.as_ref().unwrap().2) {
                        matched_line = Some((line, snippet, score));
                    }
                }
                None => {
                    if !term.negated {
                        all_ok = false;
                        break;
                    }
                }
            }
            if term.negated && match_term_positive(entry, &term.kind).is_some() {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            let (line, snippet, score) = matched_line.unwrap_or((0, entry.doc.title.clone(), 40));
            let candidate = SearchHit {
                path: entry.doc.path.clone(),
                line,
                snippet,
                score,
            };
            if best_hit.as_ref().is_none_or(|b| candidate.score > b.score) {
                best_hit = Some(candidate);
            }
        }
    }
    best_hit
}

fn match_term(entry: &Entry, term: &SearchTerm) -> Option<(usize, String, u32)> {
    if term.negated {
        return Some((0, entry.doc.title.clone(), 10));
    }
    match_term_positive(entry, &term.kind)
}

fn match_term_positive(entry: &Entry, kind: &SearchTermKind) -> Option<(usize, String, u32)> {
    let doc = &entry.doc;
    match kind {
        SearchTermKind::Text(needle) => {
            if needle.is_empty() {
                return Some((0, doc.title.clone(), 10));
            }
            if doc.title.to_ascii_lowercase().contains(needle) {
                return Some((0, doc.title.clone(), 100));
            }
            for (idx, line) in doc.body.lines().enumerate() {
                if line.to_ascii_lowercase().contains(needle) {
                    return Some((idx + 1, line.trim().to_string(), 50));
                }
            }
            None
        }
        SearchTermKind::Tag(tag) => {
            if entry
                .parsed
                .tags
                .iter()
                .any(|t| t.to_ascii_lowercase() == *tag || t.to_ascii_lowercase().starts_with(&format!("{tag}/")))
            {
                Some((0, format!("#{tag}"), 70))
            } else {
                None
            }
        }
        SearchTermKind::Path(sub) => doc
            .path
            .to_ascii_lowercase()
            .contains(sub)
            .then(|| (0, doc.path.clone(), 80)),
        SearchTermKind::File(sub) => doc
            .title
            .to_ascii_lowercase()
            .contains(sub)
            .then(|| (0, doc.title.clone(), 90)),
        SearchTermKind::Line(sub) => {
            for (idx, line) in doc.body.lines().enumerate() {
                if line.to_ascii_lowercase().contains(sub) {
                    return Some((idx + 1, line.trim().to_string(), 65));
                }
            }
            None
        }
        SearchTermKind::Task { query, state } => {
            for task in &entry.parsed.tasks {
                let is_done = task.status.eq_ignore_ascii_case(&'x');
                if state.is_some_and(|want| want != is_done) {
                    continue;
                }
                if query.is_empty() || task.text.to_ascii_lowercase().contains(query) {
                    return Some((task.line, format!("[{}] {}", task.status, task.text), 75));
                }
            }
            None
        }
        SearchTermKind::Property { key, value } => {
            for (k, v) in &entry.parsed.properties {
                if k.to_ascii_lowercase() == *key {
                    match value {
                        None => return Some((0, format!("{k}: {v}"), 70)),
                        Some(want) if v.to_ascii_lowercase().contains(want) => {
                            return Some((0, format!("{k}: {v}"), 80))
                        }
                        _ => {}
                    }
                }
            }
            None
        }
        SearchTermKind::Regex(re) => {
            if re.is_match(&doc.title) {
                return Some((0, doc.title.clone(), 90));
            }
            for (idx, line) in doc.body.lines().enumerate() {
                if re.is_match(line) {
                    return Some((idx + 1, line.trim().to_string(), 60));
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_title_matches_above_body_matches() {
        let mut idx = SearchIndex::default();
        idx.insert(IndexedDocument {
            path: "Notes/Body.md".into(),
            title: "Body".into(),
            body: "Mentions rust graph engine".into(),
        });
        idx.insert(IndexedDocument {
            path: "Notes/Rust.md".into(),
            title: "Rust".into(),
            body: "Overview".into(),
        });

        let results = idx.search("rust", 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].path, "Notes/Rust.md");
        assert_eq!(results[1].path, "Notes/Body.md");
    }

    #[test]
    fn supports_operators_negation_or_and_regex() {
        let mut idx = SearchIndex::default();
        idx.insert(IndexedDocument {
            path: "Projects/Alpha.md".into(),
            title: "Alpha".into(),
            body: "---\nstatus: active\n---\n#project\n- [ ] Ship v1".into(),
        });
        idx.insert(IndexedDocument {
            path: "Archive/Beta.md".into(),
            title: "Beta".into(),
            body: "---\nstatus: done\n---\n#archive\n- [x] Done".into(),
        });

        assert_eq!(idx.search("tag:project [status:active] task-todo:Ship", 10).len(), 1);
        assert_eq!(idx.search("path:Projects -tag:archive", 10).len(), 1);
        assert_eq!(idx.search("tag:project OR tag:archive", 10).len(), 2);
        assert_eq!(idx.search("/Ship\\s+v\\d/", 10).len(), 1);
    }
}
