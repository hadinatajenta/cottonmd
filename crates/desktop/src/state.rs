use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cottonmd_bases::{parse_base_yaml, serialize_base_yaml, BaseFileSpec};
use cottonmd_canvas::CanvasDocument;
use cottonmd_graph::{UnlinkedMention, VaultGraph};
use cottonmd_markdown::{
    link_unlinked_mention_in_line, parse_note, remove_frontmatter_property,
    resolve_relative_link, rewrite_links_for_rename, set_frontmatter_list,
    set_frontmatter_property, ParsedNote,
};
use cottonmd_search::{fuzzy_match, IndexedDocument, SearchHit, SearchIndex};
use cottonmd_vault::{
    daily_note_path, discover_plugins, extract_to_note, install_sample_plugin,
    list_recovery_snapshots, merge_notes, parse_cotton_uri, read_recovery_snapshot,
    render_template, save_recovery_snapshot, sync_vault_with_r2, sync_vault_with_remote,
    test_r2_connection, unique_note_path, CottonUri, EntryKind, OsKeychainStore, PluginCommand,
    PluginManifest, R2SyncConfig, RecoverySnapshot, SecretBackend, SyncReport, Vault, VaultEvent,
    VaultFile, VaultWatcher, WasmPluginRuntime,
};
use eframe::egui;

use crate::commands::CommandId;
use crate::file_tree::{toggle_collapsed, FolderTreeNode};
use crate::image_cache::{paste_clipboard_image, ImageCache};
use crate::pdf_view::PdfDocument;
use crate::theme::{
    builtin_custom_themes, install_sample_theme, load_custom_themes, CustomThemeSpec, Palette,
};
use crate::vault_config::{
    load_app_config, save_app_config, AppConfig, SyncMode, R2_ACCESS_KEY_ID_SECRET,
    R2_SECRET_ACCESS_KEY_SECRET,
};
use crate::workspace::{ExternalSyncResult, NoteViewMode, TabKind, WorkspaceState};

enum SyncTaskOutcome {
    SyncDone(Result<SyncReport, String>),
    TestDone(Result<usize, String>),
}

const SELF_WRITE_SUPPRESS_MS: u64 = 650;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Files,
    Search,
    Tags,
    Bookmarks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RightTab {
    Backlinks,
    Outline,
    Properties,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsTab {
    Appearance,
    Editor,
    FilesAndLinks,
    Workflows,
    Recovery,
    PluginsAndSecrets,
    Sync,
    Hotkeys,
    Vaults,
}

#[derive(Debug, Clone)]
pub enum FileDialogKind {
    NewFolder { parent: String },
    Rename { target: String },
    Move { target: String },
    ConfirmDelete { target: String },
}

#[derive(Debug, Clone)]
pub struct FileDialogState {
    pub kind: FileDialogKind,
    pub input: String,
    pub focus_needed: bool,
}

pub struct AppState {
    pub config: AppConfig,
    pub dark_mode: bool,
    pub show_left_sidebar: bool,
    pub show_right_sidebar: bool,
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub workspace: WorkspaceState,

    pub vault: Option<Vault>,
    pub watcher: Option<VaultWatcher>,
    pub files: Vec<VaultFile>,
    pub file_map: BTreeMap<String, VaultFile>,
    pub parsed_notes: BTreeMap<String, ParsedNote>,
    pub graph: VaultGraph,
    pub search_index: SearchIndex,
    pub folder_tree: FolderTreeNode,
    pub collapsed_folders: BTreeSet<String>,

    pub file_filter: String,
    pub search_query: String,
    pub search_results: Vec<SearchHit>,
    pub selected_tag: Option<String>,

    pub show_quick_switcher: bool,
    pub quick_switcher_query: String,
    pub quick_switcher_focus_needed: bool,
    pub quick_switcher_selected: usize,
    pub should_focus_file_filter: bool,
    pub should_focus_search: bool,
    pub pending_toggle_find: bool,
    pub last_note_path: Option<String>,

    pub show_command_palette: bool,
    pub command_palette_query: String,
    pub command_palette_focus_needed: bool,
    pub command_palette_selected: usize,

    pub show_settings: bool,
    pub settings_tab: SettingsTab,
    pub hotkey_filter: String,
    pub editing_hotkey_slug: Option<String>,
    pub hotkey_input: String,

    pub show_new_note_dialog: bool,
    pub new_note_name: String,
    pub new_note_focus_needed: bool,
    pub file_dialog: Option<FileDialogState>,

    pub show_template_picker: bool,
    pub show_note_composer: bool,
    pub composer_merge_target: String,
    pub composer_extract_title: String,
    pub composer_start_line: String,
    pub composer_end_line: String,
    pub new_workspace_name: String,

    pub image_cache: ImageCache,
    pub last_edit_at: Option<Instant>,
    pub last_snapshot_at: BTreeMap<String, Instant>,

    pub custom_themes: Vec<CustomThemeSpec>,
    pub discovered_plugins: Vec<(PluginManifest, PathBuf)>,
    pub plugin_commands: Vec<PluginCommand>,
    pub plugin_logs: Vec<String>,
    pub secret_key_input: String,
    pub secret_val_input: String,
    pub sync_passphrase_input: String,
    pub last_sync_report: Option<SyncReport>,
    pub r2_access_key_input: String,
    pub r2_secret_key_input: String,
    pub r2_sync_in_progress: bool,
    pub r2_test_status: Option<Result<String, String>>,
    sync_rx: Option<std::sync::mpsc::Receiver<SyncTaskOutcome>>,

    pub external_conflict_path: Option<String>,
    self_written_paths: BTreeMap<String, Instant>,
    repaint_ctx: Option<egui::Context>,

    pub status_message: Option<String>,
    pub graph_revision: u64,
}

impl AppState {
    pub fn new_with_uri(initial_vault: Option<PathBuf>, initial_uri: Option<&str>) -> Self {
        let mut state = Self::new(initial_vault);
        if let Some(raw) = initial_uri {
            if let Ok(uri) = parse_cotton_uri(raw) {
                state.apply_uri(&uri);
            }
        }
        state
    }

    pub fn new(initial_vault: Option<PathBuf>) -> Self {
        let config = load_app_config();
        let mut state = Self::from_config(config);
        let candidate = initial_vault.or_else(|| state.config.last_vault.clone());
        if let Some(path) = candidate {
            if path.is_dir() {
                state.open_vault(&path);
            }
        }
        state
    }

    #[cfg(test)]
    pub fn empty() -> Self {
        Self::from_config(AppConfig::default())
    }

    fn from_config(config: AppConfig) -> Self {
        let dark_mode = config.dark_mode;
        let show_left_sidebar = config.show_left_sidebar;
        let show_right_sidebar = config.show_right_sidebar;
        Self {
            config,
            dark_mode,
            show_left_sidebar,
            show_right_sidebar,
            left_tab: LeftTab::Files,
            right_tab: RightTab::Backlinks,
            workspace: WorkspaceState::default(),
            vault: None,
            watcher: None,
            files: Vec::new(),
            file_map: BTreeMap::new(),
            parsed_notes: BTreeMap::new(),
            graph: VaultGraph::default(),
            search_index: SearchIndex::default(),
            folder_tree: FolderTreeNode::default(),
            collapsed_folders: BTreeSet::new(),
            file_filter: String::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            selected_tag: None,
            show_quick_switcher: false,
            quick_switcher_query: String::new(),
            quick_switcher_focus_needed: false,
            quick_switcher_selected: 0,
            should_focus_file_filter: false,
            should_focus_search: false,
            pending_toggle_find: false,
            last_note_path: None,
            show_command_palette: false,
            command_palette_query: String::new(),
            command_palette_focus_needed: false,
            command_palette_selected: 0,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,
            hotkey_filter: String::new(),
            editing_hotkey_slug: None,
            hotkey_input: String::new(),
            show_new_note_dialog: false,
            new_note_name: String::new(),
            new_note_focus_needed: false,
            file_dialog: None,
            show_template_picker: false,
            show_note_composer: false,
            composer_merge_target: String::new(),
            composer_extract_title: String::new(),
            composer_start_line: "1".to_string(),
            composer_end_line: "1".to_string(),
            new_workspace_name: String::new(),
            image_cache: ImageCache::default(),
            last_edit_at: None,
            last_snapshot_at: BTreeMap::new(),
            custom_themes: builtin_custom_themes(),
            discovered_plugins: Vec::new(),
            plugin_commands: Vec::new(),
            plugin_logs: Vec::new(),
            secret_key_input: String::new(),
            secret_val_input: String::new(),
            sync_passphrase_input: String::new(),
            last_sync_report: None,
            r2_access_key_input: String::new(),
            r2_secret_key_input: String::new(),
            r2_sync_in_progress: false,
            r2_test_status: None,
            sync_rx: None,
            external_conflict_path: None,
            self_written_paths: BTreeMap::new(),
            repaint_ctx: None,
            status_message: None,
            graph_revision: 0,
        }
    }

    pub fn bind_repaint_context(&mut self, ctx: &egui::Context) {
        if self.repaint_ctx.is_none() {
            self.repaint_ctx = Some(ctx.clone());
            self.restart_watcher();
        }
    }

    pub fn persist_config(&mut self) {
        self.config.dark_mode = self.dark_mode;
        self.config.show_left_sidebar = self.show_left_sidebar;
        self.config.show_right_sidebar = self.show_right_sidebar;
        if let Some(ref vault) = self.vault {
            let key = vault.root().to_string_lossy().to_string();
            let paths = self.workspace.all_open_paths();
            if paths.is_empty() {
                self.config.open_tabs.remove(&key);
            } else {
                self.config.open_tabs.insert(key, paths);
            }
        }
        if let Err(err) = save_app_config(&self.config) {
            eprintln!("Failed to save config: {err}");
        }
    }

    pub fn vault_name(&self) -> String {
        self.vault
            .as_ref()
            .and_then(|vault| vault.root().file_name())
            .map_or_else(|| "No vault".to_string(), |name| name.to_string_lossy().to_string())
    }

    pub fn active_path(&self) -> Option<&str> {
        self.workspace.focused_pane().active().kind.path()
    }

    pub fn active_note_path(&self) -> Option<&str> {
        match &self.workspace.focused_pane().active().kind {
            TabKind::Note { path, .. } => Some(path.as_str()),
            _ => None,
        }
    }

    pub fn record_active_note_if_any(&mut self) {
        if let Some(p) = self.active_note_path() {
            self.last_note_path = Some(p.to_string());
        }
    }

    pub fn local_graph_target(&self) -> Option<&str> {
        if let Some(p) = self.active_note_path() {
            return Some(p);
        }
        for (idx, pane) in self.workspace.panes.iter().enumerate() {
            if idx != self.workspace.focused_pane {
                if let TabKind::Note { path, .. } = &pane.active().kind {
                    return Some(path.as_str());
                }
            }
        }
        self.last_note_path
            .as_deref()
            .filter(|p| self.file_map.contains_key(*p))
    }

    pub fn is_dirty(&self) -> bool {
        self.workspace.focused_pane().active().kind.is_dirty()
    }

    pub fn any_dirty_tab(&self) -> bool {
        self.workspace
            .panes
            .iter()
            .any(|p| p.tabs.iter().any(|t| t.kind.is_dirty()))
    }

    pub fn any_modal_open(&self) -> bool {
        self.show_quick_switcher
            || self.show_command_palette
            || self.show_new_note_dialog
            || self.show_settings
            || self.show_template_picker
            || self.show_note_composer
            || self.file_dialog.is_some()
    }

    pub fn close_all_modals(&mut self) {
        self.show_quick_switcher = false;
        self.show_command_palette = false;
        self.show_new_note_dialog = false;
        self.show_settings = false;
        self.show_template_picker = false;
        self.show_note_composer = false;
        self.file_dialog = None;
        self.editing_hotkey_slug = None;
    }

    pub fn open_quick_switcher(&mut self) {
        self.close_all_modals();
        self.show_quick_switcher = true;
        self.quick_switcher_query.clear();
        self.quick_switcher_selected = 0;
        self.quick_switcher_focus_needed = true;
    }

    pub fn open_command_palette(&mut self) {
        self.close_all_modals();
        self.show_command_palette = true;
        self.command_palette_query.clear();
        self.command_palette_selected = 0;
        self.command_palette_focus_needed = true;
    }

    pub fn open_new_note_dialog(&mut self, folder_prefix: Option<&str>) {
        self.close_all_modals();
        self.show_new_note_dialog = true;
        self.new_note_name = match folder_prefix {
            Some(p) if !p.is_empty() => format!("{p}/"),
            _ => String::new(),
        };
        self.new_note_focus_needed = true;
    }

    pub fn open_new_folder_dialog(&mut self, parent: &str) {
        self.close_all_modals();
        let initial = if parent.is_empty() {
            String::new()
        } else {
            format!("{parent}/")
        };
        self.file_dialog = Some(FileDialogState {
            kind: FileDialogKind::NewFolder {
                parent: parent.to_string(),
            },
            input: initial,
            focus_needed: true,
        });
    }

    pub fn open_rename_dialog(&mut self, target: &str) {
        self.close_all_modals();
        self.file_dialog = Some(FileDialogState {
            kind: FileDialogKind::Rename {
                target: target.to_string(),
            },
            input: target.to_string(),
            focus_needed: true,
        });
    }

    pub fn open_move_dialog(&mut self, target: &str) {
        self.close_all_modals();
        self.file_dialog = Some(FileDialogState {
            kind: FileDialogKind::Move {
                target: target.to_string(),
            },
            input: target.to_string(),
            focus_needed: true,
        });
    }

    pub fn open_delete_dialog(&mut self, target: &str) {
        self.close_all_modals();
        self.file_dialog = Some(FileDialogState {
            kind: FileDialogKind::ConfirmDelete {
                target: target.to_string(),
            },
            input: String::new(),
            focus_needed: true,
        });
    }

    pub fn toggle_folder(&mut self, folder_path: &str) {
        toggle_collapsed(&mut self.collapsed_folders, folder_path);
    }

    pub fn focus_file_filter(&mut self) {
        self.show_left_sidebar = true;
        self.left_tab = LeftTab::Files;
        self.should_focus_file_filter = true;
    }

    pub fn open_vault(&mut self, dir: &Path) {
        match Vault::open(dir) {
            Ok(v) => {
                self.config.record_vault(v.root());
                let saved_tabs = self
                    .config
                    .open_tabs
                    .get(&v.root().to_string_lossy().to_string())
                    .cloned()
                    .unwrap_or_default();

                self.vault = Some(v);
                self.image_cache.clear();
                self.workspace.reset_empty();
                self.selected_tag = None;
                self.external_conflict_path = None;
                self.reindex_vault();
                self.reload_themes();
                self.reload_plugins();
                self.restart_watcher();

                let mut restored_any = false;
                for (idx, path) in saved_tabs.iter().enumerate() {
                    if self.file_map.contains_key(path) {
                        if idx == 0 {
                            self.open_file(path);
                        } else {
                            self.open_file_in_new_tab(path);
                        }
                        restored_any = true;
                    }
                }
                if !restored_any {
                    let first_md = self
                        .files
                        .iter()
                        .find(|f| f.relative_path.eq_ignore_ascii_case("Start here.md"))
                        .or_else(|| self.files.iter().find(|f| f.kind == EntryKind::Markdown))
                        .map(|f| f.relative_path.clone());
                    if let Some(path) = first_md {
                        self.open_file(&path);
                    }
                }
                self.persist_config();
                self.status_message = Some(format!("Opened vault ({} files)", self.files.len()));
            }
            Err(err) => {
                self.status_message = Some(format!("Failed to open vault: {err}"));
            }
        }
    }

    fn restart_watcher(&mut self) {
        let Some(ref vault) = self.vault else {
            self.watcher = None;
            return;
        };
        let wake = self.repaint_ctx.as_ref().map(|ctx| {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint()) as Arc<dyn Fn() + Send + Sync>
        });
        match VaultWatcher::start(vault, wake) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(err) => {
                self.watcher = None;
                eprintln!("Watcher unavailable: {err}");
            }
        }
    }

    pub fn poll_fs_events(&mut self) {
        let events = match self.watcher {
            Some(ref w) => w.drain_events(),
            None => return,
        };
        if events.is_empty() {
            return;
        }
        let now = Instant::now();
        self.self_written_paths
            .retain(|_, ts| now.duration_since(*ts) < Duration::from_millis(SELF_WRITE_SUPPRESS_MS));

        let mut needs_graph_rebuild = false;
        let mut rescan = false;

        for ev in events {
            match ev {
                VaultEvent::RescanAll => {
                    rescan = true;
                    break;
                }
                VaultEvent::Changed(rel) => {
                    if self.self_written_paths.contains_key(&rel) {
                        continue;
                    }
                    if self.apply_incremental_change(&rel) {
                        needs_graph_rebuild = true;
                    }
                }
                VaultEvent::Removed(rel) => {
                    if self.self_written_paths.contains_key(&rel) {
                        continue;
                    }
                    if self.apply_incremental_remove(&rel) {
                        needs_graph_rebuild = true;
                    }
                }
            }
        }

        if rescan {
            self.reindex_vault();
            self.status_message = Some("Vault synced from disk".to_string());
        } else if needs_graph_rebuild {
            self.rebuild_derived_views();
        }
    }

    fn apply_incremental_change(&mut self, rel: &str) -> bool {
        let Some(ref vault) = self.vault else {
            return false;
        };
        let Ok(file) = vault.stat_file(rel) else {
            return false;
        };
        let is_new = !self.file_map.contains_key(rel);
        self.file_map.insert(rel.to_string(), file.clone());
        if is_new {
            self.files.push(file.clone());
            self.files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        } else if let Some(existing) = self.files.iter_mut().find(|f| f.relative_path == rel) {
            *existing = file.clone();
        }

        if file.kind == EntryKind::Markdown {
            if let Ok(text) = vault.read_to_string(rel) {
                match self.workspace.sync_external_note(rel, &text) {
                    ExternalSyncResult::ConflictDirty => {
                        self.external_conflict_path = Some(rel.to_string());
                    }
                    ExternalSyncResult::UpdatedClean | ExternalSyncResult::NotOpen => {}
                }
                let parsed = parse_note(&text);
                self.parsed_notes.insert(rel.to_string(), parsed);
                self.search_index.insert(IndexedDocument {
                    path: rel.to_string(),
                    title: file.stem.clone(),
                    body: text,
                });
            }
        }
        true
    }

    fn apply_incremental_remove(&mut self, rel: &str) -> bool {
        let had_file = self.file_map.remove(rel).is_some();
        self.files.retain(|f| f.relative_path != rel);
        self.parsed_notes.remove(rel);
        self.workspace.remove_deleted(rel);
        if self.external_conflict_path.as_deref() == Some(rel) {
            self.external_conflict_path = None;
        }
        had_file
    }

    fn rebuild_derived_views(&mut self) {
        let mut tree = FolderTreeNode::default();
        let mut search_index = SearchIndex::default();
        for file in &self.files {
            tree.insert(&file.relative_path);
            if file.kind == EntryKind::Markdown {
                if let Some(ref vault) = self.vault {
                    let text = vault
                        .read_to_string(&file.relative_path)
                        .unwrap_or_default();
                    search_index.insert(IndexedDocument {
                        path: file.relative_path.clone(),
                        title: file.stem.clone(),
                        body: text,
                    });
                }
            }
        }
        self.folder_tree = tree;
        self.search_index = search_index;
        self.graph = VaultGraph::build(
            &self.files,
            self.parsed_notes.iter().map(|(k, v)| (k.as_str(), v)),
        );
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.refresh_search();
    }

    pub fn reindex_vault(&mut self) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let files = match vault.list_files() {
            Ok(f) => f,
            Err(err) => {
                self.status_message = Some(format!("Failed to scan vault: {err}"));
                return;
            }
        };

        let mut file_map = BTreeMap::new();
        let mut parsed_notes = BTreeMap::new();
        let mut search_index = SearchIndex::default();
        let mut tree = FolderTreeNode::default();

        for folder in vault.list_folders().unwrap_or_default() {
            tree.insert_folder(&folder);
        }

        for file in &files {
            file_map.insert(file.relative_path.clone(), file.clone());
            tree.insert(&file.relative_path);

            if file.kind == EntryKind::Markdown {
                let text = self
                    .find_dirty_buffer(&file.relative_path)
                    .unwrap_or_else(|| {
                        vault
                            .read_to_string(&file.relative_path)
                            .unwrap_or_default()
                    });
                let parsed = parse_note(&text);
                parsed_notes.insert(file.relative_path.clone(), parsed);
                search_index.insert(IndexedDocument {
                    path: file.relative_path.clone(),
                    title: file.stem.clone(),
                    body: text,
                });
            }
        }

        let graph = VaultGraph::build(
            &files,
            parsed_notes.iter().map(|(k, v)| (k.as_str(), v)),
        );

        self.files = files;
        self.file_map = file_map;
        self.parsed_notes = parsed_notes;
        self.graph = graph;
        self.search_index = search_index;
        self.folder_tree = tree;
        self.graph_revision = self.graph_revision.wrapping_add(1);
        self.refresh_search();
    }

    fn find_dirty_buffer(&self, rel_path: &str) -> Option<String> {
        for pane in &self.workspace.panes {
            for tab in &pane.tabs {
                if let TabKind::Note {
                    path,
                    editor_buffer,
                    saved_buffer,
                    ..
                } = &tab.kind
                {
                    if path == rel_path && editor_buffer != saved_buffer {
                        return Some(editor_buffer.clone());
                    }
                }
            }
        }
        None
    }

    pub fn open_file(&mut self, relative_path: &str) {
        self.open_file_internal(relative_path, false, true);
    }

    pub fn open_file_in_new_tab(&mut self, relative_path: &str) {
        self.open_file_internal(relative_path, true, false);
    }

    fn open_file_internal(&mut self, relative_path: &str, in_new_tab: bool, record_history: bool) {
        if self.vault.is_none() {
            return;
        }
        if self.config.auto_save_on_switch && !in_new_tab && self.is_dirty() {
            self.save_active_file();
        }
        let kind = self
            .file_map
            .get(relative_path)
            .map(|f| f.kind)
            .unwrap_or(EntryKind::Markdown);

        let Some(ref vault) = self.vault else {
            return;
        };
        if kind == EntryKind::Pdf {
            if let Ok(full) = vault.resolve_checked(relative_path) {
                if let Ok(bytes) = std::fs::read(full) {
                    let doc = PdfDocument::parse_bytes(&bytes).unwrap_or_default();
                    self.workspace
                        .open_pdf(relative_path, doc, in_new_tab, record_history);
                    self.persist_config();
                    return;
                }
            }
        }
        match vault.read_to_string(relative_path) {
            Ok(text) => {
                if kind == EntryKind::Canvas {
                    match CanvasDocument::from_json_str(&text) {
                        Ok(doc) => self.workspace.open_canvas(
                            relative_path,
                            Some(doc),
                            None,
                            in_new_tab,
                            record_history,
                        ),
                        Err(e) => self.workspace.open_canvas(
                            relative_path,
                            None,
                            Some(e),
                            in_new_tab,
                            record_history,
                        ),
                    }
                } else if kind == EntryKind::Base {
                    match parse_base_yaml(&text) {
                        Ok(spec) => self.workspace.open_base_file(
                            relative_path,
                            spec,
                            None,
                            in_new_tab,
                            record_history,
                        ),
                        Err(e) => self.workspace.open_base_file(
                            relative_path,
                            BaseFileSpec::default(),
                            Some(e),
                            in_new_tab,
                            record_history,
                        ),
                    }
                } else {
                    let default_mode: NoteViewMode = self.config.default_note_mode.into();
                    self.workspace.open_note(
                        relative_path,
                        &text,
                        default_mode,
                        in_new_tab,
                        record_history,
                    );
                    self.last_note_path = Some(relative_path.to_string());
                }
                self.persist_config();
            }
            Err(err) => {
                self.status_message = Some(format!("Cannot read {relative_path}: {err}"));
            }
        }
    }

    pub fn navigate_back(&mut self, pane_idx: usize) {
        if let Some(prev) = self.workspace.pop_back(pane_idx) {
            self.workspace.focused_pane = pane_idx;
            self.open_file_internal(&prev, false, false);
        }
    }

    pub fn navigate_forward(&mut self, pane_idx: usize) {
        if let Some(next) = self.workspace.pop_forward(pane_idx) {
            self.workspace.focused_pane = pane_idx;
            self.open_file_internal(&next, false, false);
        }
    }

    pub fn reload_external_conflict(&mut self) {
        let Some(path) = self.external_conflict_path.take() else {
            return;
        };
        if let Some(ref vault) = self.vault {
            if let Ok(disk) = vault.read_to_string(&path) {
                for pane in &mut self.workspace.panes {
                    for tab in &mut pane.tabs {
                        if let TabKind::Note {
                            path: tab_path,
                            editor_buffer,
                            saved_buffer,
                            ..
                        } = &mut tab.kind
                        {
                            if tab_path == &path {
                                *editor_buffer = disk.clone();
                                *saved_buffer = disk.clone();
                            }
                        }
                    }
                }
                self.status_message = Some(format!("Reloaded {path} from disk"));
            }
        }
    }

    pub fn open_wikilink(&mut self, target: &str) {
        if let Some(resolved) = self.resolve_link_target(target) {
            self.open_file(&resolved);
            return;
        }
        let mut candidate = target.trim().to_string();
        if candidate.is_empty() {
            return;
        }
        if !candidate.to_ascii_lowercase().ends_with(".md")
            && !candidate.to_ascii_lowercase().ends_with(".canvas")
        {
            candidate.push_str(".md");
        }
        self.create_and_open_note(&candidate, &format!("# {}\n\n", target.trim()));
    }

    pub fn open_relative_link(&mut self, href: &str) {
        match resolve_relative_in_files(&self.files, self.active_path(), href) {
            Some(resolved) => self.open_file(&resolved),
            None => self.status_message = Some(format!("Link target not found: {href}")),
        }
    }

    pub fn resolve_link_target(&self, target: &str) -> Option<String> {
        if let Some(found) = resolve_link_in_files(&self.files, target) {
            return Some(found);
        }
        let key = target.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        for (path, parsed) in &self.parsed_notes {
            if parsed
                .aliases
                .iter()
                .any(|alias| alias.trim().eq_ignore_ascii_case(&key))
            {
                return Some(path.clone());
            }
        }
        None
    }

    pub fn create_and_open_note(&mut self, raw_name: &str, initial_content: &str) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let normalized = raw_name.trim().replace('\\', "/");
        let trimmed = normalized.trim_start_matches('/');
        if trimmed.is_empty() {
            return;
        }
        let rel = if trimmed.contains('.') {
            trimmed.to_string()
        } else {
            format!("{trimmed}.md")
        };
        self.mark_self_written(&rel);
        if let Err(err) = vault.write_string(&rel, initial_content) {
            self.status_message = Some(format!("Failed to create {rel}: {err}"));
            return;
        }
        self.reindex_vault();
        self.open_file(&rel);
        self.status_message = Some(format!("Created {rel}"));
    }

    pub fn create_folder(&mut self, raw_path: &str) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let normalized = raw_path.trim().replace('\\', "/");
        match vault.create_folder(&normalized) {
            Ok(()) => {
                self.reindex_vault();
                self.status_message = Some(format!("Created folder {normalized}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Failed to create folder: {err}"));
            }
        }
    }

    pub fn rename_entry(&mut self, old_path: &str, raw_new_path: &str) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let mut new_path = raw_new_path.trim().replace('\\', "/");
        if new_path.is_empty() || new_path == old_path {
            return;
        }
        if old_path.ends_with(".md") && !new_path.contains('.') {
            new_path.push_str(".md");
        }
        self.mark_self_written(old_path);
        self.mark_self_written(&new_path);

        if let Err(err) = vault.rename_path(old_path, &new_path) {
            self.status_message = Some(format!("Rename failed: {err}"));
            return;
        }

        let updated_files = vault.list_files().unwrap_or_default();
        let mut rewritten_links = 0usize;
        let mut touched_files = 0usize;
        for f in updated_files.iter().filter(|f| f.kind == EntryKind::Markdown) {
            if let Ok(content) = vault.read_to_string(&f.relative_path) {
                let (rewritten, count) =
                    rewrite_links_for_rename(&content, &f.relative_path, old_path, &new_path);
                if count > 0 {
                    self.mark_self_written(&f.relative_path);
                    if vault.write_string(&f.relative_path, &rewritten).is_ok() {
                        rewritten_links += count;
                        touched_files += 1;
                    }
                }
            }
        }

        self.workspace.rename_references(old_path, &new_path);
        self.reindex_vault();
        // Sync any clean open buffers whose links were rewritten on disk
        for f in &self.files {
            if f.kind == EntryKind::Markdown {
                if let Some(ref v) = self.vault {
                    if let Ok(disk) = v.read_to_string(&f.relative_path) {
                        let _ = self.workspace.sync_external_note(&f.relative_path, &disk);
                    }
                }
            }
        }
        self.persist_config();
        self.status_message = Some(format!(
            "Renamed to {new_path} ({rewritten_links} links updated in {touched_files} files)"
        ));
    }

    pub fn duplicate_entry(&mut self, relative_path: &str) {
        let Some(ref vault) = self.vault else {
            return;
        };
        match vault.duplicate_file(relative_path) {
            Ok(copy_path) => {
                self.mark_self_written(&copy_path);
                self.reindex_vault();
                self.open_file_in_new_tab(&copy_path);
                self.status_message = Some(format!("Duplicated to {copy_path}"));
            }
            Err(err) => {
                self.status_message = Some(format!("Duplicate failed: {err}"));
            }
        }
    }

    pub fn delete_entry(&mut self, relative_path: &str) {
        let Some(vault) = self.vault.clone() else {
            return;
        };
        self.mark_self_written(relative_path);
        match vault.delete_to_trash(relative_path) {
            Ok(_) => {
                self.workspace.remove_deleted(relative_path);
                self.reindex_vault();
                self.persist_config();
                self.status_message = Some(format!("Moved {relative_path} to .cottonmd/trash"));
            }
            Err(err) => {
                self.status_message = Some(format!("Delete failed: {err}"));
            }
        }
    }

    pub fn save_active_file(&mut self) {
        let pane_idx = self.workspace.focused_pane;
        let tab_idx = self.workspace.focused_pane().active_tab;
        self.save_tab(pane_idx, tab_idx);
    }

    pub fn save_all_dirty_tabs(&mut self) {
        let dirty_coords: Vec<(usize, usize)> = self
            .workspace
            .panes
            .iter()
            .enumerate()
            .flat_map(|(p_idx, pane)| {
                pane.tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.kind.is_dirty())
                    .map(move |(t_idx, _)| (p_idx, t_idx))
            })
            .collect();
        for (p_idx, t_idx) in dirty_coords {
            self.save_tab(p_idx, t_idx);
        }
    }

    pub fn save_tab(&mut self, pane_idx: usize, tab_idx: usize) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let Some(tab) = self.workspace.panes.get_mut(pane_idx).and_then(|p| p.tabs.get_mut(tab_idx)) else {
            return;
        };
        let mut saved_ok = false;
        match &mut tab.kind {
            TabKind::Note {
                path,
                editor_buffer,
                saved_buffer,
                ..
            } => {
                let path_owned = path.clone();
                let buffer_owned = editor_buffer.clone();
                self.self_written_paths
                    .insert(path_owned.clone(), Instant::now());
                match vault.write_string(&path_owned, &buffer_owned) {
                    Ok(()) => {
                        *saved_buffer = buffer_owned.clone();
                        self.last_edit_at = None;
                        let should_snap = self
                            .last_snapshot_at
                            .get(&path_owned)
                            .is_none_or(|t| t.elapsed() >= Duration::from_secs(120));
                        if should_snap {
                            let _ = save_recovery_snapshot(vault, &path_owned, &buffer_owned);
                            self.last_snapshot_at.insert(path_owned.clone(), Instant::now());
                        }
                        if self.external_conflict_path.as_deref() == Some(path_owned.as_str()) {
                            self.external_conflict_path = None;
                        }
                        self.status_message = Some(format!("Saved {path_owned}"));
                        self.reindex_vault();
                        saved_ok = true;
                    }
                    Err(err) => {
                        self.status_message = Some(format!("Save failed: {err}"));
                    }
                }
            }
            TabKind::Canvas { path, doc, dirty, .. } => {
                let Some(canvas_doc) = doc.as_ref() else {
                    return;
                };
                let path_owned = path.clone();
                match canvas_doc.to_json_string() {
                    Ok(json) => {
                        self.self_written_paths
                            .insert(path_owned.clone(), Instant::now());
                        match vault.write_string(&path_owned, &json) {
                            Ok(()) => {
                                *dirty = false;
                                self.last_edit_at = None;
                                self.status_message = Some(format!("Saved {path_owned}"));
                                saved_ok = true;
                            }
                            Err(err) => {
                                self.status_message = Some(format!("Save failed: {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        self.status_message = Some(format!("Canvas serialize failed: {err}"));
                    }
                }
            }
            TabKind::BaseFile { path, spec, dirty, .. } => {
                let path_owned = path.clone();
                let yaml = serialize_base_yaml(spec);
                self.self_written_paths
                    .insert(path_owned.clone(), Instant::now());
                match vault.write_string(&path_owned, &yaml) {
                    Ok(()) => {
                        *dirty = false;
                        self.last_edit_at = None;
                        self.status_message = Some(format!("Saved {path_owned}"));
                        saved_ok = true;
                    }
                    Err(err) => {
                        self.status_message = Some(format!("Save failed: {err}"));
                    }
                }
            }
            _ => {}
        }
        if saved_ok {
            self.sync_saved_tab_siblings(pane_idx, tab_idx);
            if self.config.sync_mode == SyncMode::CloudflareR2
                && self.config.r2_auto_sync_on_save
                && !self.r2_sync_in_progress
            {
                self.start_r2_sync();
            }
        }
    }

    fn sync_saved_tab_siblings(&mut self, src_pane: usize, src_tab: usize) {
        let Some(source_kind) = self
            .workspace
            .panes
            .get(src_pane)
            .and_then(|p| p.tabs.get(src_tab))
            .map(|t| t.kind.clone())
        else {
            return;
        };
        for (p_idx, pane) in self.workspace.panes.iter_mut().enumerate() {
            for (t_idx, tab) in pane.tabs.iter_mut().enumerate() {
                if p_idx == src_pane && t_idx == src_tab {
                    continue;
                }
                match (&source_kind, &mut tab.kind) {
                    (
                        TabKind::Note {
                            path: src_path,
                            editor_buffer: src_buf,
                            ..
                        },
                        TabKind::Note {
                            path,
                            editor_buffer,
                            saved_buffer,
                            ..
                        },
                    ) if path == src_path => {
                        *editor_buffer = src_buf.clone();
                        *saved_buffer = src_buf.clone();
                    }
                    (
                        TabKind::Canvas {
                            path: src_path,
                            doc: src_doc,
                            ..
                        },
                        TabKind::Canvas {
                            path, doc, dirty, ..
                        },
                    ) if path == src_path => {
                        *doc = src_doc.clone();
                        *dirty = false;
                    }
                    (
                        TabKind::BaseFile {
                            path: src_path,
                            spec: src_spec,
                            ..
                        },
                        TabKind::BaseFile {
                            path, spec, dirty, ..
                        },
                    ) if path == src_path => {
                        *spec = src_spec.clone();
                        *dirty = false;
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn set_note_property(&mut self, path: &str, key: &str, value: &str) {
        self.mutate_note_markdown(path, |text| set_frontmatter_property(text, key, value));
    }

    pub fn set_note_list_property(&mut self, path: &str, key: &str, items: &[String]) {
        self.mutate_note_markdown(path, |text| set_frontmatter_list(text, key, items));
    }

    pub fn remove_note_property(&mut self, path: &str, key: &str) {
        self.mutate_note_markdown(path, |text| remove_frontmatter_property(text, key));
    }

    pub fn link_unlinked_mention(
        &mut self,
        source_path: &str,
        line: usize,
        term: &str,
        target_stem: &str,
    ) {
        self.mutate_note_markdown(source_path, |text| {
            link_unlinked_mention_in_line(text, line, term, target_stem)
        });
        self.status_message = Some(format!("Linked mention in {source_path}"));
    }

    pub fn unlinked_mentions_for_active(&self) -> Vec<UnlinkedMention> {
        let Some(active_path) = self.active_path() else {
            return Vec::new();
        };
        let Some(file) = self.file_map.get(active_path) else {
            return Vec::new();
        };
        let Some(ref vault) = self.vault else {
            return Vec::new();
        };
        let mut terms = vec![file.stem.clone()];
        if let Some(parsed) = self.active_parsed() {
            for alias in parsed.aliases {
                if !terms.iter().any(|t| t.eq_ignore_ascii_case(&alias)) {
                    terms.push(alias);
                }
            }
        }
        let bodies: Vec<(String, String)> = self
            .files
            .iter()
            .filter(|f| f.kind == EntryKind::Markdown && f.relative_path != active_path)
            .filter_map(|f| {
                vault
                    .read_to_string(&f.relative_path)
                    .ok()
                    .map(|body| (f.relative_path.clone(), body))
            })
            .collect();
        let refs: Vec<(&str, &str)> = bodies
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_str()))
            .collect();
        self.graph.unlinked_mentions(active_path, &terms, &refs)
    }

    fn mutate_note_markdown(&mut self, path: &str, transform: impl FnOnce(&str) -> String) {
        if !path.ends_with(".md") {
            return;
        }
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let current = self
            .find_open_buffer(path)
            .or_else(|| vault.read_to_string(path).ok())
            .unwrap_or_default();
        let updated = transform(&current);
        if updated == current {
            return;
        }
        self.mark_self_written(path);
        if let Err(err) = vault.write_string(path, &updated) {
            self.status_message = Some(format!("Failed to update {path}: {err}"));
            return;
        }
        for pane in &mut self.workspace.panes {
            for tab in &mut pane.tabs {
                if let TabKind::Note {
                    path: tab_path,
                    editor_buffer,
                    saved_buffer,
                    ..
                } = &mut tab.kind
                {
                    if tab_path == path {
                        *editor_buffer = updated.clone();
                        *saved_buffer = updated.clone();
                    }
                }
            }
        }
        self.reindex_vault();
    }

    fn find_open_buffer(&self, rel_path: &str) -> Option<String> {
        for pane in &self.workspace.panes {
            for tab in &pane.tabs {
                if let TabKind::Note {
                    path,
                    editor_buffer,
                    ..
                } = &tab.kind
                {
                    if path == rel_path {
                        return Some(editor_buffer.clone());
                    }
                }
            }
        }
        None
    }

    pub fn toggle_task_line(&mut self, line_number_1based: usize) {
        let pane_idx = self.workspace.focused_pane;
        let tab_idx = self.workspace.focused_pane().active_tab;
        let Some(tab) = self.workspace.panes.get_mut(pane_idx).and_then(|p| p.tabs.get_mut(tab_idx)) else {
            return;
        };
        let TabKind::Note { editor_buffer, .. } = &mut tab.kind else {
            return;
        };
        let mut lines: Vec<String> = editor_buffer.lines().map(String::from).collect();
        let idx = line_number_1based.saturating_sub(1);
        if let Some(line) = lines.get_mut(idx) {
            if let Some(pos) = line.find("[ ]") {
                line.replace_range(pos..pos + 3, "[x]");
            } else if let Some(pos) = line.find("[x]").or_else(|| line.find("[X]")) {
                line.replace_range(pos..pos + 3, "[ ]");
            }
            let trailing_nl = editor_buffer.ends_with('\n');
            *editor_buffer = lines.join("\n");
            if trailing_nl {
                editor_buffer.push('\n');
            }
            self.save_tab(pane_idx, tab_idx);
        }
    }

    pub fn cycle_focused_view_mode(&mut self) {
        let tab = self.workspace.focused_pane_mut().active_mut();
        match &mut tab.kind {
            TabKind::Note { mode, .. } => {
                *mode = match *mode {
                    NoteViewMode::Edit => NoteViewMode::Split,
                    NoteViewMode::Split => NoteViewMode::Preview,
                    NoteViewMode::Preview | NoteViewMode::LivePreview => NoteViewMode::Edit,
                };
            }
            TabKind::Graph
            | TabKind::Bases
            | TabKind::BaseFile { .. }
            | TabKind::Canvas { .. }
            | TabKind::Pdf { .. }
            | TabKind::Empty => {
                if let Some(first_note) = self
                    .files
                    .iter()
                    .find(|f| f.kind == EntryKind::Markdown)
                    .map(|f| f.relative_path.clone())
                {
                    self.open_file(&first_note);
                }
            }
        }
    }

    pub fn execute_command(&mut self, cmd: CommandId) -> bool {
        match cmd {
            CommandId::NewNote => self.open_new_note_dialog(None),
            CommandId::NewFolder => self.open_new_folder_dialog(""),
            CommandId::OpenVault => return true,
            CommandId::QuickSwitcher => {
                if self.show_quick_switcher {
                    self.show_quick_switcher = false;
                } else {
                    self.open_quick_switcher();
                }
            }
            CommandId::CommandPalette => {
                if self.show_command_palette {
                    self.show_command_palette = false;
                } else {
                    self.open_command_palette();
                }
            }
            CommandId::SaveNote => self.save_active_file(),
            CommandId::NewTab => self.workspace.new_empty_tab(),
            CommandId::CloseTab => {
                let p = self.workspace.focused_pane;
                let t = self.workspace.focused_pane().active_tab;
                self.workspace.close_tab(p, t);
                self.persist_config();
            }
            CommandId::TogglePinTab => {
                let p = self.workspace.focused_pane;
                let t = self.workspace.focused_pane().active_tab;
                self.workspace.toggle_pin(p, t);
            }
            CommandId::SplitPane => self.workspace.toggle_split(),
            CommandId::CycleViewMode => self.cycle_focused_view_mode(),
            CommandId::OpenGraph => self.workspace.open_graph(false),
            CommandId::OpenBases => self.workspace.open_bases(false),
            CommandId::OpenCanvas => {
                if let Some(canvas_path) = self
                    .files
                    .iter()
                    .find(|f| f.kind == EntryKind::Canvas)
                    .map(|f| f.relative_path.clone())
                {
                    self.open_file(&canvas_path);
                } else {
                    self.status_message = Some("No .canvas file in this vault".to_string());
                }
            }
            CommandId::FocusSearch => {
                self.show_left_sidebar = true;
                self.left_tab = LeftTab::Search;
                self.should_focus_search = true;
            }
            CommandId::ToggleLeftSidebar => {
                self.show_left_sidebar = !self.show_left_sidebar;
                self.persist_config();
            }
            CommandId::ToggleRightSidebar => {
                self.show_right_sidebar = !self.show_right_sidebar;
                self.persist_config();
            }
            CommandId::ToggleTheme => {
                self.config.active_custom_theme = None;
                self.dark_mode = !self.dark_mode;
                self.persist_config();
            }
            CommandId::ReloadVault => {
                self.reindex_vault();
                self.status_message = Some("Vault reloaded".to_string());
            }
            CommandId::NavigateBack => self.navigate_back(self.workspace.focused_pane),
            CommandId::NavigateForward => self.navigate_forward(self.workspace.focused_pane),
            CommandId::OpenSettings => {
                let was_open = self.show_settings;
                self.close_all_modals();
                self.show_settings = !was_open;
            }
            CommandId::RenameActiveNote => {
                if let Some(path) = self.active_path().map(str::to_string) {
                    self.open_rename_dialog(&path);
                }
            }
            CommandId::DuplicateActiveNote => {
                if let Some(path) = self.active_path().map(str::to_string) {
                    self.duplicate_entry(&path);
                }
            }
            CommandId::DeleteActiveNote => {
                if let Some(path) = self.active_path().map(str::to_string) {
                    self.open_delete_dialog(&path);
                }
            }
            CommandId::OpenDailyNote => self.open_today_daily_note(),
            CommandId::InsertTemplate => {
                self.close_all_modals();
                self.show_template_picker = true;
            }
            CommandId::CreateUniqueNote => self.create_unique_note(),
            CommandId::ToggleBookmark => {
                if let Some(path) = self.active_path().map(str::to_string) {
                    self.toggle_bookmark(&path);
                }
            }
            CommandId::FindInNote => {
                self.pending_toggle_find = true;
            }
            CommandId::PasteImage => self.paste_image_to_active_note(),
            CommandId::ToggleLivePreview => {
                if let TabKind::Note { mode, .. } = &mut self.workspace.focused_pane_mut().active_mut().kind {
                    *mode = if *mode == NoteViewMode::LivePreview {
                        NoteViewMode::Edit
                    } else {
                        NoteViewMode::LivePreview
                    };
                }
            }
            CommandId::OpenComposer => {
                self.close_all_modals();
                self.show_note_composer = true;
            }
            CommandId::SyncNow => match self.config.sync_mode {
                SyncMode::CloudflareR2 => self.start_r2_sync(),
                SyncMode::LocalFolder => {
                    let pass = self.sync_passphrase_input.clone();
                    self.run_encrypted_sync(&pass);
                }
            },
        }
        false
    }

    pub fn note_edited(&mut self) {
        self.last_edit_at = Some(Instant::now());
    }

    pub fn poll_autosave(&mut self, ctx: &egui::Context) {
        if !self.config.auto_save_enabled {
            return;
        }
        let Some(edited_at) = self.last_edit_at else {
            return;
        };
        if !self.any_dirty_tab() {
            self.last_edit_at = None;
            return;
        }
        let delay = Duration::from_millis(self.config.auto_save_delay_ms.max(400));
        let elapsed = edited_at.elapsed();
        if elapsed >= delay {
            self.save_all_dirty_tabs();
        } else {
            ctx.request_repaint_after(delay - elapsed);
        }
    }

    pub fn open_today_daily_note(&mut self) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let path = daily_note_path(&self.config.daily_notes_folder, &self.config.daily_notes_format);
        if vault.read_to_string(&path).is_err() {
            let stem = path
                .rsplit('/')
                .next()
                .unwrap_or(&path)
                .trim_end_matches(".md");
            let content = format!("# {stem}\n\n");
            self.create_and_open_note(&path, &content);
        } else {
            self.open_file(&path);
        }
    }

    pub fn create_unique_note(&mut self) {
        let path = unique_note_path("", "Note");
        let stem = path.trim_end_matches(".md").to_string();
        self.create_and_open_note(&path, &format!("# {stem}\n\n"));
    }

    pub fn insert_template_by_path(&mut self, template_path: &str) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let Ok(raw) = vault.read_to_string(template_path) else {
            return;
        };
        let title = self
            .active_path()
            .and_then(|p| self.file_map.get(p))
            .map_or("Untitled", |f| f.stem.as_str());
        let rendered = render_template(&raw, title);
        if let TabKind::Note { editor_buffer, .. } = &mut self.workspace.focused_pane_mut().active_mut().kind {
            if !editor_buffer.is_empty() && !editor_buffer.ends_with('\n') {
                editor_buffer.push('\n');
            }
            editor_buffer.push_str(&rendered);
            self.note_edited();
            self.status_message = Some(format!("Inserted template {template_path}"));
        }
    }

    pub fn vault_key(&self) -> Option<String> {
        self.vault
            .as_ref()
            .map(|v| v.root().to_string_lossy().to_string())
    }

    pub fn active_bookmarks(&self) -> Vec<String> {
        self.vault_key()
            .and_then(|k| self.config.bookmarks.get(&k).cloned())
            .unwrap_or_default()
    }

    pub fn is_bookmarked(&self, path: &str) -> bool {
        self.active_bookmarks().iter().any(|p| p == path)
    }

    pub fn toggle_bookmark(&mut self, path: &str) {
        let Some(k) = self.vault_key() else {
            return;
        };
        let list = self.config.bookmarks.entry(k).or_default();
        if let Some(pos) = list.iter().position(|p| p == path) {
            list.remove(pos);
            self.status_message = Some(format!("Removed bookmark: {path}"));
        } else {
            list.push(path.to_string());
            self.status_message = Some(format!("Bookmarked: {path}"));
        }
        self.persist_config();
    }

    pub fn save_named_workspace(&mut self, name: &str) {
        let clean = name.trim();
        let Some(k) = self.vault_key() else {
            return;
        };
        if clean.is_empty() {
            return;
        }
        let open_paths = self.workspace.all_open_paths();
        self.config
            .saved_workspaces
            .entry(k)
            .or_default()
            .insert(clean.to_string(), open_paths);
        self.persist_config();
        self.status_message = Some(format!("Saved workspace '{clean}'"));
    }

    pub fn load_named_workspace(&mut self, name: &str) {
        let Some(k) = self.vault_key() else {
            return;
        };
        let Some(paths) = self
            .config
            .saved_workspaces
            .get(&k)
            .and_then(|m| m.get(name))
            .cloned()
        else {
            return;
        };
        self.workspace.reset_empty();
        for (idx, path) in paths.iter().enumerate() {
            if self.file_map.contains_key(path) {
                if idx == 0 {
                    self.open_file(path);
                } else {
                    self.open_file_in_new_tab(path);
                }
            }
        }
        self.status_message = Some(format!("Loaded workspace '{name}'"));
    }

    pub fn delete_named_workspace(&mut self, name: &str) {
        let Some(k) = self.vault_key() else {
            return;
        };
        if let Some(map) = self.config.saved_workspaces.get_mut(&k) {
            map.remove(name);
            self.persist_config();
        }
    }

    pub fn paste_image_to_active_note(&mut self) {
        if self.active_note_path().is_none() {
            self.status_message = Some("Open a Markdown note to paste an image.".to_string());
            return;
        }
        let Some(ref vault) = self.vault else {
            return;
        };
        match paste_clipboard_image(vault, &self.config.attachments_folder) {
            Ok(rel_path) => {
                if let TabKind::Note { editor_buffer, .. } =
                    &mut self.workspace.focused_pane_mut().active_mut().kind
                {
                    if !editor_buffer.is_empty() && !editor_buffer.ends_with('\n') {
                        editor_buffer.push('\n');
                    }
                    editor_buffer.push_str(&format!("![[{rel_path}]]\n"));
                    self.note_edited();
                }
                self.reindex_vault();
                self.status_message = Some(format!("Pasted image to {rel_path}"));
            }
            Err(err) => {
                self.status_message = Some(err);
            }
        }
    }

    pub fn merge_active_note_into(&mut self, target_path: &str) {
        let Some(source_path) = self.active_note_path().map(str::to_string) else {
            return;
        };
        if source_path == target_path {
            return;
        }
        let Some(ref vault) = self.vault else {
            return;
        };
        let Some(target_text) = self
            .find_open_buffer(target_path)
            .or_else(|| vault.read_to_string(target_path).ok())
        else {
            self.status_message = Some(format!("Target note not found: {target_path}"));
            return;
        };
        let source_text = self
            .find_open_buffer(&source_path)
            .or_else(|| vault.read_to_string(&source_path).ok())
            .unwrap_or_default();
        let source_title = self
            .file_map
            .get(&source_path)
            .map_or("Merged", |f| f.stem.as_str());
        let merged = merge_notes(&target_text, &source_text, source_title);
        self.mutate_note_markdown(target_path, |_| merged);
        self.open_file(target_path);
        self.status_message = Some(format!("Merged {source_path} into {target_path}"));
    }

    pub fn extract_lines_to_new_note(&mut self, start: usize, end: usize, title: &str) {
        let Some(source_path) = self.active_note_path().map(str::to_string) else {
            return;
        };
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return;
        }
        let Some(source_text) = self.find_open_buffer(&source_path) else {
            return;
        };
        let (updated_source, extracted) = extract_to_note(&source_text, start, end, clean_title);
        self.mutate_note_markdown(&source_path, |_| updated_source);
        self.create_and_open_note(clean_title, &extracted);
    }

    pub fn active_snapshots(&self) -> Vec<RecoverySnapshot> {
        let (Some(ref vault), Some(path)) = (&self.vault, self.active_path()) else {
            return Vec::new();
        };
        list_recovery_snapshots(vault, path)
    }

    pub fn restore_snapshot(&mut self, snap: &RecoverySnapshot) {
        let Some(path) = self.active_path().map(str::to_string) else {
            return;
        };
        if let Ok(content) = read_recovery_snapshot(snap) {
            self.mutate_note_markdown(&path, |_| content);
            self.status_message = Some(format!("Restored snapshot {}", snap.id));
        }
    }

    pub fn apply_uri(&mut self, uri: &CottonUri) {
        let target_vault = match uri {
            CottonUri::Open { vault, .. }
            | CottonUri::New { vault, .. }
            | CottonUri::Daily { vault }
            | CottonUri::Search { vault, .. } => vault.as_deref(),
        };
        if let Some(v) = target_vault {
            let p = PathBuf::from(v);
            if p.is_dir() {
                self.open_vault(&p);
            } else if let Some(found) = self
                .config
                .recent_vaults
                .iter()
                .find(|rv| rv.file_name().and_then(|n| n.to_str()) == Some(v))
                .cloned()
            {
                self.open_vault(&found);
            }
        }
        match uri {
            CottonUri::Open { file: Some(f), .. } => {
                let target = self.resolve_link_target(f).unwrap_or_else(|| f.clone());
                self.open_file(&target);
            }
            CottonUri::Open { file: None, .. } => {}
            CottonUri::New { name, content, .. } => {
                let body = content
                    .clone()
                    .unwrap_or_else(|| format!("# {}\n\n", name.trim_end_matches(".md")));
                self.create_and_open_note(name, &body);
            }
            CottonUri::Daily { .. } => self.open_today_daily_note(),
            CottonUri::Search { query, .. } => {
                self.show_left_sidebar = true;
                self.left_tab = LeftTab::Search;
                self.search_query = query.clone();
                self.refresh_search();
            }
        }
    }

    pub fn reload_themes(&mut self) {
        self.custom_themes = match &self.vault {
            Some(v) => load_custom_themes(Some(v.root()), v.config_dir()),
            None => builtin_custom_themes(),
        };
    }

    pub fn install_sample_custom_theme(&mut self) {
        let Some(ref vault) = self.vault else {
            return;
        };
        match install_sample_theme(vault) {
            Ok(_) => {
                self.reload_themes();
                self.config.active_custom_theme = Some("Nord Night".to_string());
                self.persist_config();
                self.status_message = Some("Installed and activated Nord Night theme".to_string());
            }
            Err(err) => {
                self.status_message = Some(format!("Failed to install theme: {err}"));
            }
        }
    }

    pub fn active_theme_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.config.active_custom_theme.hash(&mut hasher);
        self.custom_themes.len().hash(&mut hasher);
        if let Some(ref active_name) = self.config.active_custom_theme {
            if let Some(spec) = self.custom_themes.iter().find(|t| &t.name == active_name) {
                if let Ok(json) = serde_json::to_string(spec) {
                    json.hash(&mut hasher);
                }
            }
        }
        hasher.finish()
    }

    pub fn resolve_active_palette(&self) -> (bool, Palette) {
        if let Some(ref active_name) = self.config.active_custom_theme {
            if let Some(spec) = self.custom_themes.iter().find(|t| &t.name == active_name) {
                return (spec.is_dark(), spec.to_palette());
            }
        }
        let pal = if self.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        };
        (self.dark_mode, pal)
    }

    pub fn reload_plugins(&mut self) {
        self.plugin_commands.clear();
        self.plugin_logs.clear();
        let Some(ref vault) = self.vault else {
            self.discovered_plugins.clear();
            return;
        };
        self.discovered_plugins = discover_plugins(vault);
        for (manifest, wasm_path) in &self.discovered_plugins {
            if !manifest.enabled {
                continue;
            }
            match WasmPluginRuntime::run_file(vault, manifest, wasm_path, "onload") {
                Ok(outcome) => {
                    self.plugin_commands.extend(outcome.registered_commands);
                    self.plugin_logs.extend(outcome.logs);
                }
                Err(err) => {
                    self.plugin_logs.push(format!("{}: {}", manifest.id, err));
                }
            }
        }
    }

    pub fn execute_plugin_command(&mut self, cmd_idx: usize) {
        let Some(cmd) = self.plugin_commands.get(cmd_idx).cloned() else {
            return;
        };
        if let Some(ref vault) = self.vault {
            for (manifest, wasm_path) in &self.discovered_plugins {
                if manifest.enabled {
                    if let Ok(outcome) =
                        WasmPluginRuntime::run_file(vault, manifest, wasm_path, "onload")
                    {
                        if outcome
                            .registered_commands
                            .iter()
                            .any(|c| c.plugin_id == cmd.plugin_id && c.name == cmd.name)
                        {
                            self.plugin_logs.push(format!("Executed command '{}'", cmd.name));
                            self.status_message = Some(format!("Plugin command: {}", cmd.name));
                            return;
                        }
                    }
                }
            }
        }
        self.status_message = Some(format!("Plugin command: {}", cmd.name));
    }

    pub fn install_sample_wasm_plugin(&mut self) {
        let Some(ref vault) = self.vault else {
            return;
        };
        match install_sample_plugin(vault) {
            Ok(_) => {
                self.reload_plugins();
                self.status_message = Some("Installed sample WASM plugin (hello-wasm)".to_string());
            }
            Err(err) => {
                self.status_message = Some(format!("Plugin install failed: {err}"));
            }
        }
    }

    pub fn save_keychain_secret(&mut self, key: &str, value: &str) {
        let clean_key = key.trim();
        if clean_key.is_empty() || value.is_empty() {
            return;
        }
        let store = OsKeychainStore::default();
        match store.set(clean_key, value) {
            Ok(()) => {
                if !self.config.secret_keys.iter().any(|k| k == clean_key) {
                    self.config.secret_keys.push(clean_key.to_string());
                    self.persist_config();
                }
                self.status_message = Some(format!("Stored secret '{clean_key}' in OS Keychain"));
            }
            Err(err) => {
                self.status_message = Some(format!("Keychain error: {err}"));
            }
        }
    }

    pub fn delete_keychain_secret(&mut self, key: &str) {
        let store = OsKeychainStore::default();
        let _ = store.delete(key);
        self.config.secret_keys.retain(|k| k != key);
        self.persist_config();
        self.status_message = Some(format!("Removed secret '{key}'"));
    }

    pub fn run_encrypted_sync(&mut self, passphrase_input: &str) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let Some(ref remote) = self.config.sync_remote_dir else {
            self.status_message = Some("Select a remote sync directory first".to_string());
            return;
        };
        let store = OsKeychainStore::default();
        let pass = if !passphrase_input.trim().is_empty() {
            let p = passphrase_input.trim().to_string();
            let _ = store.set(&self.config.sync_passphrase_key, &p);
            p
        } else {
            match store.get(&self.config.sync_passphrase_key) {
                Ok(Some(saved)) => saved,
                _ => {
                    self.status_message =
                        Some("Enter an E2E sync passphrase (stored in OS Keychain)".to_string());
                    return;
                }
            }
        };

        match sync_vault_with_remote(vault, remote, &pass) {
            Ok(report) => {
                self.status_message = Some(format!(
                    "Synced: {} up, {} down, {} conflicts",
                    report.uploaded.len(),
                    report.downloaded.len(),
                    report.conflicts.len()
                ));
                self.last_sync_report = Some(report);
                self.reindex_vault();
            }
            Err(err) => {
                self.status_message = Some(format!("Sync failed: {err}"));
            }
        }
    }

    pub fn has_saved_r2_credentials(&self) -> bool {
        let store = OsKeychainStore::default();
        matches!(store.get(R2_ACCESS_KEY_ID_SECRET), Ok(Some(v)) if !v.trim().is_empty())
            && matches!(store.get(R2_SECRET_ACCESS_KEY_SECRET), Ok(Some(v)) if !v.trim().is_empty())
    }

    pub fn save_r2_credentials(&mut self) {
        let store = OsKeychainStore::default();
        let mut updated = false;
        if !self.r2_access_key_input.trim().is_empty() {
            match store.set(R2_ACCESS_KEY_ID_SECRET, self.r2_access_key_input.trim()) {
                Ok(()) => {
                    self.r2_access_key_input.clear();
                    updated = true;
                }
                Err(err) => {
                    self.status_message = Some(format!("Keychain error: {err}"));
                    return;
                }
            }
        }
        if !self.r2_secret_key_input.trim().is_empty() {
            match store.set(R2_SECRET_ACCESS_KEY_SECRET, self.r2_secret_key_input.trim()) {
                Ok(()) => {
                    self.r2_secret_key_input.clear();
                    updated = true;
                }
                Err(err) => {
                    self.status_message = Some(format!("Keychain error: {err}"));
                    return;
                }
            }
        }
        if updated {
            self.r2_test_status = None;
            self.status_message = Some("Saved R2 credentials to OS Keychain".to_string());
        } else {
            self.status_message = Some("Enter Access Key ID and Secret Access Key first".to_string());
        }
    }

    fn resolve_r2_config(&mut self) -> Result<R2SyncConfig, String> {
        let store = OsKeychainStore::default();
        let access_key = if !self.r2_access_key_input.trim().is_empty() {
            let v = self.r2_access_key_input.trim().to_string();
            let _ = store.set(R2_ACCESS_KEY_ID_SECRET, &v);
            self.r2_access_key_input.clear();
            v
        } else {
            store
                .get(R2_ACCESS_KEY_ID_SECRET)
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Enter R2 Access Key ID in Settings -> Sync".to_string())?
        };
        let secret_key = if !self.r2_secret_key_input.trim().is_empty() {
            let v = self.r2_secret_key_input.trim().to_string();
            let _ = store.set(R2_SECRET_ACCESS_KEY_SECRET, &v);
            self.r2_secret_key_input.clear();
            v
        } else {
            store
                .get(R2_SECRET_ACCESS_KEY_SECRET)
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Enter R2 Secret Access Key in Settings -> Sync".to_string())?
        };
        Ok(R2SyncConfig {
            endpoint: self.config.r2_endpoint.clone(),
            bucket: self.config.r2_bucket.clone(),
            region: self.config.r2_region.clone(),
            prefix: self.config.r2_prefix.clone(),
            access_key_id: access_key,
            secret_access_key: secret_key,
        })
    }

    pub fn start_r2_test(&mut self) {
        if self.r2_sync_in_progress {
            return;
        }
        let cfg = match self.resolve_r2_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                self.r2_test_status = Some(Err(err.clone()));
                self.status_message = Some(err);
                return;
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);
        self.r2_sync_in_progress = true;
        self.r2_test_status = None;
        self.status_message = Some("Testing Cloudflare R2 connection...".to_string());
        let repaint = self.repaint_ctx.clone();
        std::thread::spawn(move || {
            let res = test_r2_connection(&cfg);
            let _ = tx.send(SyncTaskOutcome::TestDone(res));
            if let Some(ctx) = repaint {
                ctx.request_repaint();
            }
        });
    }

    pub fn start_r2_sync(&mut self) {
        if self.r2_sync_in_progress {
            return;
        }
        if self.workspace.focused_pane().active().kind.is_dirty() {
            self.save_active_file();
        }
        let Some(ref vault) = self.vault else {
            self.status_message = Some("Open a vault before syncing".to_string());
            return;
        };
        let vault_root = vault.root().to_path_buf();
        let cfg = match self.resolve_r2_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                self.status_message = Some(err);
                return;
            }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);
        self.r2_sync_in_progress = true;
        self.status_message = Some("Syncing with Cloudflare R2...".to_string());
        let repaint = self.repaint_ctx.clone();
        std::thread::spawn(move || {
            let res = Vault::open(&vault_root)
                .map_err(|e| e.to_string())
                .and_then(|v| sync_vault_with_r2(&v, &cfg));
            let _ = tx.send(SyncTaskOutcome::SyncDone(res));
            if let Some(ctx) = repaint {
                ctx.request_repaint();
            }
        });
    }

    pub fn poll_sync_tasks(&mut self, ctx: &egui::Context) {
        let Some(ref rx) = self.sync_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(outcome) => {
                self.sync_rx = None;
                self.r2_sync_in_progress = false;
                match outcome {
                    SyncTaskOutcome::TestDone(Ok(count)) => {
                        let msg = format!("Connected to R2 bucket ({count} objects visible)");
                        self.r2_test_status = Some(Ok(msg.clone()));
                        self.status_message = Some(msg);
                    }
                    SyncTaskOutcome::TestDone(Err(err)) => {
                        self.r2_test_status = Some(Err(err.clone()));
                        self.status_message = Some(format!("R2 test failed: {err}"));
                    }
                    SyncTaskOutcome::SyncDone(Ok(report)) => {
                        self.status_message = Some(format!(
                            "R2 synced: {} up, {} down, {} del, {} conflicts",
                            report.uploaded.len(),
                            report.downloaded.len(),
                            report.deleted.len(),
                            report.conflicts.len()
                        ));
                        let updated_paths: Vec<String> = report.downloaded.clone();
                        self.last_sync_report = Some(report);
                        self.reindex_vault();
                        for path in updated_paths {
                            self.reload_open_tab_if_unchanged(&path);
                        }
                    }
                    SyncTaskOutcome::SyncDone(Err(err)) => {
                        self.status_message = Some(format!("R2 sync failed: {err}"));
                    }
                }
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.sync_rx = None;
                self.r2_sync_in_progress = false;
            }
        }
    }

    fn reload_open_tab_if_unchanged(&mut self, rel_path: &str) {
        let Some(ref vault) = self.vault else {
            return;
        };
        let Ok(disk_text) = vault.read_to_string(rel_path) else {
            return;
        };
        for pane in &mut self.workspace.panes {
            for tab in &mut pane.tabs {
                if let TabKind::Note {
                    path,
                    editor_buffer,
                    saved_buffer,
                    ..
                } = &mut tab.kind
                {
                    if path == rel_path && editor_buffer == saved_buffer {
                        *editor_buffer = disk_text.clone();
                        *saved_buffer = disk_text.clone();
                    }
                }
            }
        }
    }

    pub fn refresh_search(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_results.clear();
        } else {
            self.search_results = self.search_index.search(&self.search_query, 80);
        }
    }

    pub fn active_parsed(&self) -> Option<ParsedNote> {
        match &self.workspace.focused_pane().active().kind {
            TabKind::Note {
                path,
                editor_buffer,
                saved_buffer,
                ..
            } => {
                if editor_buffer != saved_buffer {
                    Some(parse_note(editor_buffer))
                } else {
                    self.parsed_notes.get(path).cloned()
                }
            }
            _ => None,
        }
    }

    pub fn quick_switcher_matches(&self) -> Vec<&VaultFile> {
        let q = self.quick_switcher_query.trim();
        if q.is_empty() {
            let mut items: Vec<&VaultFile> = self.files.iter().collect();
            items.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
            items.truncate(30);
            return items;
        }
        let mut scored: Vec<(i32, &VaultFile)> = self
            .files
            .iter()
            .filter_map(|f| {
                let mut best = fuzzy_match(q, &f.stem)
                    .map(|m| m.score + 30)
                    .into_iter()
                    .chain(fuzzy_match(q, &f.relative_path).map(|m| m.score))
                    .max();
                if let Some(parsed) = self.parsed_notes.get(&f.relative_path) {
                    for alias in &parsed.aliases {
                        if let Some(m) = fuzzy_match(q, alias) {
                            best = Some(best.map_or(m.score + 20, |prev| prev.max(m.score + 20)));
                        }
                    }
                }
                best.map(|score| (score, f))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.relative_path.cmp(&b.1.relative_path))
        });
        scored.truncate(30);
        scored.into_iter().map(|(_, f)| f).collect()
    }

    pub fn active_note_word_count(&self) -> (usize, usize) {
        match &self.workspace.focused_pane().active().kind {
            TabKind::Note { editor_buffer, .. } => {
                let words = editor_buffer.split_whitespace().count();
                let chars = editor_buffer.chars().count();
                (words, chars)
            }
            _ => (0, 0),
        }
    }

    fn mark_self_written(&mut self, rel_path: &str) {
        self.self_written_paths
            .insert(rel_path.to_string(), Instant::now());
    }
}

pub fn resolve_relative_in_files(
    files: &[VaultFile],
    source_path: Option<&str>,
    href: &str,
) -> Option<String> {
    let vault_path = resolve_relative_link(source_path?, href)?;
    resolve_link_in_files(files, &vault_path)
        .filter(|resolved| resolved.eq_ignore_ascii_case(&vault_path))
}

pub fn resolve_link_in_files(files: &[VaultFile], target: &str) -> Option<String> {
    let key = target.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    for f in files {
        let rel = f.relative_path.to_ascii_lowercase();
        if rel == key || rel.strip_suffix(".md") == Some(key.as_str()) {
            return Some(f.relative_path.clone());
        }
    }
    for f in files {
        if f.stem.to_ascii_lowercase() == key {
            return Some(f.relative_path.clone());
        }
    }
    None
}

pub fn move_selection(current: usize, step: isize, entry_count: usize) -> usize {
    if entry_count == 0 {
        return 0;
    }
    let last_index = entry_count - 1;
    current.saturating_add_signed(step).min(last_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_selection_clamps_at_both_ends() {
        assert_eq!(move_selection(0, -1, 5), 0);
        assert_eq!(move_selection(4, 1, 5), 4);
        assert_eq!(move_selection(2, 1, 5), 3);
        assert_eq!(move_selection(2, -1, 5), 1);
    }

    #[test]
    fn move_selection_with_no_entries_stays_at_zero() {
        assert_eq!(move_selection(3, 1, 0), 0);
    }

    fn note_file(relative_path: &str) -> VaultFile {
        VaultFile {
            relative_path: relative_path.to_string(),
            stem: relative_path
                .rsplit('/')
                .next()
                .unwrap_or(relative_path)
                .trim_end_matches(".md")
                .to_string(),
            extension: Some("md".to_string()),
            kind: EntryKind::Markdown,
            size_bytes: 1,
            modified: None,
            created: None,
        }
    }

    #[test]
    fn relative_links_resolve_only_to_the_exact_vault_path() {
        let files = vec![
            note_file("docs/sprint_36/docs/CRMMS-1/README.md"),
            note_file("_library/repos/zenith.md"),
            note_file("other/zenith.md"),
        ];
        let source = Some("docs/sprint_36/docs/CRMMS-1/README.md");
        assert_eq!(
            resolve_relative_in_files(&files, source, "../../../../_library/repos/zenith.md")
                .as_deref(),
            Some("_library/repos/zenith.md")
        );
        assert_eq!(resolve_relative_in_files(&files, source, "zenith.md"), None);
        assert_eq!(resolve_relative_in_files(&files, None, "_library/repos/zenith.md"), None);
    }
}
