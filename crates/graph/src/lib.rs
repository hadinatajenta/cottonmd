use std::collections::{BTreeMap, BTreeSet, VecDeque};

use cottonmd_markdown::{resolve_relative_link, LinkStyle, ParsedNote};
use cottonmd_vault::{EntryKind, VaultFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalGraphOptions {
    pub depth: usize,
    pub include_incoming: bool,
    pub include_outgoing: bool,
}

impl Default for LocalGraphOptions {
    fn default() -> Self {
        Self {
            depth: 1,
            include_incoming: true,
            include_outgoing: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkedMention {
    pub path: String,
    pub line: usize,
    pub snippet: String,
    pub matched_term: String,
}

#[derive(Debug, Clone, Default)]
pub struct VaultGraph {
    notes: BTreeSet<String>,
    outgoing: BTreeMap<String, BTreeSet<String>>,
    incoming: BTreeMap<String, BTreeSet<String>>,
    unresolved: BTreeMap<String, BTreeSet<String>>,
    tags: BTreeMap<String, BTreeSet<String>>,
}

impl VaultGraph {
    pub fn build<'a>(
        files: &[VaultFile],
        parsed_notes: impl IntoIterator<Item = (&'a str, &'a ParsedNote)>,
    ) -> Self {
        let mut graph = Self::default();
        let mut by_stem: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut by_rel_lower: BTreeMap<String, String> = BTreeMap::new();
        let mut by_no_ext_lower: BTreeMap<String, String> = BTreeMap::new();
        let mut by_alias: BTreeMap<String, String> = BTreeMap::new();

        for file in files {
            let rel_lower = file.relative_path.to_ascii_lowercase();
            by_rel_lower.insert(rel_lower.clone(), file.relative_path.clone());
            if let Some(stripped) = rel_lower.strip_suffix(".md") {
                by_no_ext_lower.insert(stripped.to_string(), file.relative_path.clone());
            }
            by_stem
                .entry(file.stem.to_ascii_lowercase())
                .or_default()
                .push(file.relative_path.clone());

            if file.kind == EntryKind::Markdown {
                graph.notes.insert(file.relative_path.clone());
            }
        }

        let collected: Vec<(&'a str, &'a ParsedNote)> = parsed_notes.into_iter().collect();
        for &(source_path, parsed) in &collected {
            for alias in &parsed.aliases {
                let key = alias.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    by_alias.entry(key).or_insert_with(|| source_path.to_string());
                }
            }
        }

        for (source_path, parsed) in collected {
            graph.notes.insert(source_path.to_string());
            for tag in &parsed.tags {
                graph
                    .tags
                    .entry(tag.clone())
                    .or_default()
                    .insert(source_path.to_string());
            }

            for link in &parsed.links {
                if link.target.is_empty() {
                    continue;
                }
                let resolved = match link.style {
                    LinkStyle::Markdown => resolve_relative_link(source_path, &link.target)
                        .and_then(|path| by_rel_lower.get(&path.to_ascii_lowercase()))
                        .cloned(),
                    LinkStyle::Wiki => {
                        let key = link.target.to_ascii_lowercase();
                        by_rel_lower
                            .get(&key)
                            .or_else(|| by_no_ext_lower.get(&key))
                            .or_else(|| by_stem.get(&key).and_then(|v| v.first()))
                            .or_else(|| by_alias.get(&key))
                            .cloned()
                    }
                };

                match resolved {
                    Some(target_path) => {
                        graph
                            .outgoing
                            .entry(source_path.to_string())
                            .or_default()
                            .insert(target_path.clone());
                        graph
                            .incoming
                            .entry(target_path)
                            .or_default()
                            .insert(source_path.to_string());
                    }
                    None => {
                        graph
                            .unresolved
                            .entry(source_path.to_string())
                            .or_default()
                            .insert(link.target.clone());
                    }
                }
            }
        }

        graph
    }

    pub fn note_count(&self) -> usize {
        self.notes.len()
    }

    pub fn outgoing_links(&self, note_path: &str) -> Vec<&str> {
        self.outgoing
            .get(note_path)
            .map(|set| set.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    pub fn backlinks(&self, note_path: &str) -> Vec<&str> {
        self.incoming
            .get(note_path)
            .map(|set| set.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    pub fn orphans(&self) -> Vec<&str> {
        self.notes
            .iter()
            .filter(|n| self.incoming.get(*n).is_none_or(|s| s.is_empty()))
            .map(String::as_str)
            .collect()
    }

    pub fn deadends(&self) -> Vec<&str> {
        self.notes
            .iter()
            .filter(|n| self.outgoing.get(*n).is_none_or(|s| s.is_empty()))
            .map(String::as_str)
            .collect()
    }

    pub fn unresolved_links(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.unresolved
    }

    pub fn tags(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.tags
    }

    pub fn local_subgraph(&self, center: &str, opts: LocalGraphOptions) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        if !self.notes.contains(center) {
            return visited;
        }
        let max_depth = opts.depth.clamp(1, 3);
        let mut queue = VecDeque::new();
        visited.insert(center.to_string());
        queue.push_back((center.to_string(), 0usize));

        while let Some((node, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            if opts.include_outgoing {
                for next in self.outgoing_links(&node) {
                    if visited.insert(next.to_string()) {
                        queue.push_back((next.to_string(), depth + 1));
                    }
                }
            }
            if opts.include_incoming {
                for prev in self.backlinks(&node) {
                    if visited.insert(prev.to_string()) {
                        queue.push_back((prev.to_string(), depth + 1));
                    }
                }
            }
        }
        visited
    }

    pub fn unlinked_mentions(
        &self,
        target_path: &str,
        terms: &[String],
        note_bodies: &[(&str, &str)],
    ) -> Vec<UnlinkedMention> {
        let clean_terms: Vec<String> = terms
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| t.chars().count() >= 2)
            .collect();
        if clean_terms.is_empty() {
            return Vec::new();
        }
        let linked_sources: BTreeSet<&str> = self.backlinks(target_path).into_iter().collect();
        let mut mentions = Vec::new();

        for &(source_path, body) in note_bodies {
            if source_path == target_path || linked_sources.contains(source_path) {
                continue;
            }
            let lines: Vec<&str> = body.lines().collect();
            let mut idx = 0usize;
            if lines.first().map(|l| l.trim()) == Some("---") {
                idx = 1;
                while idx < lines.len() {
                    let t = lines[idx].trim();
                    idx += 1;
                    if t == "---" || t == "..." {
                        break;
                    }
                }
            }
            let mut in_fence = false;
            while idx < lines.len() {
                let line = lines[idx];
                let trimmed = line.trim_start();
                if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                    in_fence = !in_fence;
                } else if !in_fence {
                    if let Some(term) = find_first_unlinked_term(line, &clean_terms) {
                        mentions.push(UnlinkedMention {
                            path: source_path.to_string(),
                            line: idx + 1,
                            snippet: line.trim().to_string(),
                            matched_term: term,
                        });
                    }
                }
                idx += 1;
            }
        }
        mentions
    }
}

fn find_first_unlinked_term(line: &str, terms: &[String]) -> Option<String> {
    let lower_line = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut in_code = false;
    let mut in_wikilink = false;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code && i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            in_wikilink = true;
            i += 2;
            continue;
        }
        if in_wikilink && i + 1 < bytes.len() && bytes[i] == b']' && bytes[i + 1] == b']' {
            in_wikilink = false;
            i += 2;
            continue;
        }
        if !in_code && !in_wikilink {
            for term in terms {
                let lt = term.to_ascii_lowercase();
                if lower_line[i..].starts_with(&lt) {
                    let end = i + lt.len();
                    let left_ok = i == 0
                        || !line[..i]
                            .chars()
                            .next_back()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_');
                    let right_ok = end == line.len()
                        || !line[end..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_');
                    if left_ok && right_ok {
                        return Some(line[i..end].to_string());
                    }
                }
            }
        }
        let ch = line[i..].chars().next()?;
        i += ch.len_utf8();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use cottonmd_markdown::parse_note;

    fn md_file(path: &str, stem: &str) -> VaultFile {
        VaultFile {
            relative_path: path.to_string(),
            stem: stem.to_string(),
            extension: Some("md".to_string()),
            kind: EntryKind::Markdown,
            size_bytes: 10,
            modified: None,
            created: None,
        }
    }

    #[test]
    fn resolves_backlinks_orphans_deadends_and_unresolved() {
        let files = vec![
            md_file("Start.md", "Start"),
            md_file("Guide.md", "Guide"),
            md_file("Lonely.md", "Lonely"),
        ];
        let p_start = parse_note("Link to [[Guide]] and [[Missing Note]] #index");
        let p_guide = parse_note("No outgoing links here.");
        let p_lonely = parse_note("Isolated.");

        let g = VaultGraph::build(
            &files,
            [
                ("Start.md", &p_start),
                ("Guide.md", &p_guide),
                ("Lonely.md", &p_lonely),
            ],
        );

        assert_eq!(g.outgoing_links("Start.md"), vec!["Guide.md"]);
        assert_eq!(g.backlinks("Guide.md"), vec!["Start.md"]);
        assert_eq!(g.orphans(), vec!["Lonely.md", "Start.md"]);
        assert_eq!(g.deadends(), vec!["Guide.md", "Lonely.md"]);
        assert!(g.unresolved_links()["Start.md"].contains("Missing Note"));
        assert!(g.tags()["index"].contains("Start.md"));
    }

    #[test]
    fn resolves_relative_markdown_links_across_folders() {
        let files = vec![
            md_file("docs/sprint_36/docs/CRMMS-1/README.md", "README"),
            md_file("_library/repos/zenith.md", "zenith"),
            md_file("docs/sprint_36/backend-work.md", "backend-work"),
        ];
        let ticket = parse_note(
            "Services: [zenith](../../../../_library/repos/zenith.md), [missing](../../nope.md)",
        );
        let sprint = parse_note("| [CRMMS-1](docs/CRMMS-1/README.md) |");
        let repo_page = parse_note("No links.");

        let graph = VaultGraph::build(
            &files,
            [
                ("docs/sprint_36/docs/CRMMS-1/README.md", &ticket),
                ("docs/sprint_36/backend-work.md", &sprint),
                ("_library/repos/zenith.md", &repo_page),
            ],
        );

        assert_eq!(
            graph.backlinks("_library/repos/zenith.md"),
            vec!["docs/sprint_36/docs/CRMMS-1/README.md"]
        );
        assert_eq!(
            graph.backlinks("docs/sprint_36/docs/CRMMS-1/README.md"),
            vec!["docs/sprint_36/backend-work.md"]
        );
        assert!(graph.unresolved_links()["docs/sprint_36/docs/CRMMS-1/README.md"]
            .contains("../../nope.md"));
    }

    #[test]
    fn resolves_aliases_local_subgraph_and_unlinked_mentions() {
        let files = vec![
            md_file("Center.md", "Center"),
            md_file("Neighbor.md", "Neighbor"),
            md_file("Hop2.md", "Hop2"),
            md_file("Mentioner.md", "Mentioner"),
        ];
        let p_center = parse_note("---\naliases:\n  - Core Hub\n---\nLinks to [[Neighbor]].");
        let p_neighbor = parse_note("Links to [[Hop2]].");
        let p_hop2 = parse_note("Leaf.");
        let p_mentioner = parse_note("Mentions Core Hub in plain text.");

        let g = VaultGraph::build(
            &files,
            [
                ("Center.md", &p_center),
                ("Neighbor.md", &p_neighbor),
                ("Hop2.md", &p_hop2),
                ("Mentioner.md", &p_mentioner),
            ],
        );

        let depth1 = g.local_subgraph("Center.md", LocalGraphOptions::default());
        assert!(depth1.contains("Center.md"));
        assert!(depth1.contains("Neighbor.md"));
        assert!(!depth1.contains("Hop2.md"));

        let depth2 = g.local_subgraph(
            "Center.md",
            LocalGraphOptions {
                depth: 2,
                include_incoming: true,
                include_outgoing: true,
            },
        );
        assert!(depth2.contains("Hop2.md"));

        let mentions = g.unlinked_mentions(
            "Center.md",
            &["Center".into(), "Core Hub".into()],
            &[
                ("Center.md", "Links to [[Neighbor]]."),
                ("Mentioner.md", "Mentions Core Hub in plain text."),
            ],
        );
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0].path, "Mentioner.md");
        assert_eq!(mentions[0].matched_term, "Core Hub");
    }
}
