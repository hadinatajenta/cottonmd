use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use cottonmd_bases::{export_csv, parse_base_yaml, query_view_with_formulas};
use cottonmd_graph::VaultGraph;
use cottonmd_markdown::{
    parse_note, render_markdown_to_html, rewrite_links_for_rename, ParsedNote,
};
use cottonmd_search::{IndexedDocument, SearchIndex};
use cottonmd_vault::{
    daily_note_path, discover_plugins, render_template, sync_vault_with_remote, EntryKind, Vault,
    VaultFile,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_usage();
        return Ok(());
    }

    let mut vault_path = env::current_dir().map_err(|e| e.to_string())?;
    let mut pos = 0;
    if args.first().map(String::as_str) == Some("--vault") {
        let dir = args
            .get(1)
            .ok_or_else(|| "missing directory after --vault".to_string())?;
        vault_path = PathBuf::from(dir);
        pos = 2;
    }

    let cmd = args
        .get(pos)
        .map(String::as_str)
        .ok_or_else(|| "missing subcommand (run with --help)".to_string())?;
    let rest = &args[pos + 1..];

    let vault = Vault::open(&vault_path)
        .map_err(|e| format!("failed to open vault {}: {e}", vault_path.display()))?;
    let files = vault.list_files().map_err(|e| e.to_string())?;

    match cmd {
        "files" => {
            for f in &files {
                println!("{}\t({:?}, {} B)", f.relative_path, f.kind, f.size_bytes);
            }
        }
        "read" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: read <relative-path>".to_string())?;
            let content = vault.read_to_string(target).map_err(|e| e.to_string())?;
            print!("{content}");
        }
        "stats" => {
            let (parsed, graph) = index_vault(&vault, &files)?;
            let total_links: usize = parsed.values().map(|p| p.links.len()).sum();
            let total_tasks: usize = parsed.values().map(|p| p.tasks.len()).sum();
            println!("Vault:       {}", vault.root().display());
            println!("Files:       {}", files.len());
            println!("Markdown:    {}", graph.note_count());
            println!("Links:       {total_links}");
            println!("Tags:        {}", graph.tags().len());
            println!("Tasks:       {total_tasks}");
            println!("Orphans:     {}", graph.orphans().len());
            println!("Deadends:    {}", graph.deadends().len());
            println!("Unresolved:  {}", graph.unresolved_links().len());
        }
        "search" => {
            let query = rest.join(" ");
            if query.trim().is_empty() {
                return Err("usage: search <query>".into());
            }
            let mut index = SearchIndex::default();
            for f in files.iter().filter(|f| f.kind == EntryKind::Markdown) {
                if let Ok(body) = vault.read_to_string(&f.relative_path) {
                    index.insert(IndexedDocument {
                        path: f.relative_path.clone(),
                        title: f.stem.clone(),
                        body,
                    });
                }
            }
            for hit in index.search(&query, 50) {
                println!("{}:{}  {}", hit.path, hit.line, hit.snippet);
            }
        }
        "links" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: links <relative-path>".to_string())?;
            let (_, graph) = index_vault(&vault, &files)?;
            for link in graph.outgoing_links(target) {
                println!("{link}");
            }
        }
        "backlinks" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: backlinks <relative-path>".to_string())?;
            let (_, graph) = index_vault(&vault, &files)?;
            for link in graph.backlinks(target) {
                println!("{link}");
            }
        }
        "related" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: related <relative-path>".to_string())?;
            let (parsed, graph) = index_vault(&vault, &files)?;
            print_related_notes(target, &parsed, &graph)?;
        }
        "orphans" => {
            let (_, graph) = index_vault(&vault, &files)?;
            for note in graph.orphans() {
                println!("{note}");
            }
        }
        "deadends" => {
            let (_, graph) = index_vault(&vault, &files)?;
            for note in graph.deadends() {
                println!("{note}");
            }
        }
        "unresolved" => {
            let (_, graph) = index_vault(&vault, &files)?;
            for (src, targets) in graph.unresolved_links() {
                for t in targets {
                    println!("{src} -> {t}");
                }
            }
        }
        "tags" => {
            let (_, graph) = index_vault(&vault, &files)?;
            for (tag, notes) in graph.tags() {
                println!("#{tag}\t({})", notes.len());
            }
        }
        "tasks" => {
            let (parsed, _) = index_vault(&vault, &files)?;
            for (path, note) in &parsed {
                for task in &note.tasks {
                    println!("{path}:{} [{}] {}", task.line, task.status, task.text);
                }
            }
        }
        "mv" => {
            if rest.len() < 2 {
                return Err("usage: mv <old-path> <new-path>".into());
            }
            let old_path = &rest[0];
            let new_path = &rest[1];
            vault.rename_path(old_path, new_path).map_err(|e| e.to_string())?;
            let updated_files = vault.list_files().map_err(|e| e.to_string())?;
            let mut touched_files = 0usize;
            let mut rewritten_links = 0usize;
            for f in updated_files.iter().filter(|f| f.kind == EntryKind::Markdown) {
                if let Ok(content) = vault.read_to_string(&f.relative_path) {
                    let (new_content, count) = rewrite_links_for_rename(
                        &content,
                        &f.relative_path,
                        old_path,
                        new_path,
                    );
                    if count > 0 {
                        vault
                            .write_string(&f.relative_path, &new_content)
                            .map_err(|e| e.to_string())?;
                        touched_files += 1;
                        rewritten_links += count;
                    }
                }
            }
            println!(
                "Moved {old_path} -> {new_path} ({rewritten_links} links updated across {touched_files} files)"
            );
        }
        "mkdir" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: mkdir <folder-path>".to_string())?;
            vault.create_folder(target).map_err(|e| e.to_string())?;
            println!("Created folder {target}");
        }
        "rm" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: rm <path>".to_string())?;
            let trashed = vault.delete_to_trash(target).map_err(|e| e.to_string())?;
            println!("Moved {target} to trash: {}", trashed.display());
        }
        "base" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: base <file.base>".to_string())?;
            let raw = vault.read_to_string(target).map_err(|e| e.to_string())?;
            let base_spec = parse_base_yaml(&raw)?;
            let (parsed, _) = index_vault(&vault, &files)?;
            let notes: Vec<_> = files
                .iter()
                .filter(|f| f.kind == EntryKind::Markdown)
                .filter_map(|f| parsed.get(&f.relative_path).map(|p| (f, p)))
                .collect();
            let mut view = base_spec.views[0].clone();
            if view.filters.is_empty() {
                view.filters = base_spec.filters.clone();
            }
            let rows = query_view_with_formulas(&view, &base_spec.formulas, &notes);
            print!("{}", export_csv(&view.columns, &rows));
        }
        "daily" => {
            let folder = rest.first().map(String::as_str).unwrap_or("Daily");
            let path = daily_note_path(folder, "%Y-%m-%d");
            if vault.read_to_string(&path).is_err() {
                let stem = path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&path)
                    .trim_end_matches(".md");
                vault
                    .write_string(&path, &format!("# {stem}\n\n"))
                    .map_err(|e| e.to_string())?;
            }
            println!("{path}");
        }
        "template" => {
            if rest.len() < 2 {
                return Err("usage: template <template-path> <target-path>".into());
            }
            let tpl = vault.read_to_string(&rest[0]).map_err(|e| e.to_string())?;
            let title = rest[1]
                .rsplit('/')
                .next()
                .unwrap_or(&rest[1])
                .trim_end_matches(".md");
            let rendered = render_template(&tpl, title);
            vault
                .write_string(&rest[1], &rendered)
                .map_err(|e| e.to_string())?;
            println!("{}", rest[1]);
        }
        "quicklook" => {
            let target = rest
                .first()
                .ok_or_else(|| "usage: quicklook <relative-path>".to_string())?;
            let content = vault.read_to_string(target).map_err(|e| e.to_string())?;
            print!("{}", render_markdown_to_html(&content, target));
        }
        "sync" => {
            let remote_dir = rest
                .first()
                .ok_or_else(|| "usage: sync <remote-dir> [passphrase]".to_string())?;
            let passphrase = rest
                .get(1)
                .cloned()
                .or_else(|| env::var("COTTONMD_SYNC_PASSPHRASE").ok())
                .ok_or_else(|| "passphrase required (arg or COTTONMD_SYNC_PASSPHRASE)".to_string())?;
            let report = sync_vault_with_remote(&vault, std::path::Path::new(remote_dir), &passphrase)?;
            println!(
                "Synced: {} uploaded, {} downloaded, {} conflicts, {} unchanged",
                report.uploaded.len(),
                report.downloaded.len(),
                report.conflicts.len(),
                report.unchanged
            );
        }
        "plugins" => {
            let plugins = discover_plugins(&vault);
            if plugins.is_empty() {
                println!("No plugins installed in {}/plugins", vault.config_dir());
            } else {
                for (manifest, _) in plugins {
                    println!(
                        "{}\t{}\t({:?})\tenabled={}",
                        manifest.id, manifest.version, manifest.capabilities, manifest.enabled
                    );
                }
            }
        }
        other => return Err(format!("unknown subcommand: {other} (run with --help)")),
    }

    Ok(())
}

fn index_vault(
    vault: &Vault,
    files: &[VaultFile],
) -> Result<(BTreeMap<String, ParsedNote>, VaultGraph), String> {
    let mut parsed = BTreeMap::new();
    for file in files.iter().filter(|f| f.kind == EntryKind::Markdown) {
        let text = vault
            .read_to_string(&file.relative_path)
            .map_err(|e| format!("read {}: {e}", file.relative_path))?;
        parsed.insert(file.relative_path.clone(), parse_note(&text));
    }
    let graph = VaultGraph::build(
        files,
        parsed.iter().map(|(k, v)| (k.as_str(), v)),
    );
    Ok((parsed, graph))
}

fn print_related_notes(
    target: &str,
    parsed: &BTreeMap<String, ParsedNote>,
    graph: &VaultGraph,
) -> Result<(), String> {
    if !parsed.contains_key(target) {
        return Err(format!("note not found in vault: {target}"));
    }
    let mut incoming = graph.backlinks(target);
    incoming.sort_by(|left, right| right.cmp(left));
    let outgoing = graph.outgoing_links(target);
    let directed_notes = incoming
        .into_iter()
        .map(|path| ("in", path))
        .chain(outgoing.into_iter().map(|path| ("out", path)));
    for (direction, path) in directed_notes {
        println!("{direction}\t{path}\t{}", note_title(path, parsed));
    }
    Ok(())
}

fn note_title<'a>(path: &'a str, parsed: &'a BTreeMap<String, ParsedNote>) -> &'a str {
    parsed
        .get(path)
        .and_then(|note| note.headings.iter().find(|heading| heading.level == 1))
        .map(|heading| heading.text.as_str())
        .unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path))
}

fn print_usage() {
    println!(
        "\
cottonmd-cli — Fast local-first Markdown vault CLI

USAGE:
  cottonmd-cli [--vault <dir>] <command> [args]

COMMANDS:
  stats                 Show vault file, link, tag, and graph counts
  files                 List indexed files inside the vault
  read <path>           Print a vault file
  search <query>        Search note titles and bodies
  links <path>          List resolved outgoing wikilinks
  backlinks <path>      List incoming backlinks
  related <path>        List linked notes as <in|out> TAB <path> TAB <title>,
                        incoming first in reverse path order (newest sprint first)
  orphans               List notes with no incoming links
  deadends              List notes with no outgoing links
  unresolved            List broken/unresolved wikilinks
  tags                  List tags with note counts
  tasks                 List Markdown checklist items
  mv <old> <new>        Rename/move a file and rewrite incoming links
  mkdir <folder>        Create a folder inside the vault
  rm <path>             Move a file or folder to .cottonmd/trash
  base <file.base>      Query a .base file and print CSV output
  daily [folder]        Create (if missing) and print today's daily note path
  template <tpl> <out>  Render a template into a target note
  quicklook <path>      Render a standalone HTML preview for QuickLook
  sync <dir> [pass]     Run E2E encrypted sync against a remote directory
  plugins               List installed WASM plugins and capabilities"
    );
}
