use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod plugins;
pub mod r2_sync;
mod scope;
pub mod secrets;
pub mod sync;
pub mod uri;
pub mod watcher;
pub mod workflow;

pub use plugins::{
    discover_plugins, install_sample_plugin, PluginCapability, PluginCommand, PluginError,
    PluginManifest, PluginRunOutcome, WasmPluginRuntime,
};
pub use r2_sync::{sync_vault_with_r2, test_r2_connection, R2SyncConfig};
pub use scope::{VaultScope, SCOPE_FILE_NAME};
pub use secrets::{MemorySecretStore, OsKeychainStore, SecretBackend};
pub use sync::{decrypt_payload, encrypt_payload, sync_vault_with_remote, EncryptedBlob, SyncReport};
pub use uri::{parse_cotton_uri, CottonUri};
pub use watcher::{VaultEvent, VaultWatcher};
pub use workflow::{
    daily_note_path, extract_to_note, list_recovery_snapshots, merge_notes,
    read_recovery_snapshot, render_template, save_recovery_snapshot, unique_note_path,
    RecoverySnapshot,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Markdown,
    Canvas,
    Base,
    Pdf,
    Attachment,
}

impl EntryKind {
    pub fn from_extension(ext: Option<&str>) -> Self {
        match ext.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("md") | Some("markdown") => Self::Markdown,
            Some("canvas") => Self::Canvas,
            Some("base") => Self::Base,
            Some("pdf") => Self::Pdf,
            _ => Self::Attachment,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFile {
    pub relative_path: String,
    pub stem: String,
    pub extension: Option<String>,
    pub kind: EntryKind,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

#[derive(Debug, Clone)]
pub struct Vault {
    root: PathBuf,
    config_dir: String,
}

impl Vault {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let canonical = fs::canonicalize(root.as_ref())?;
        if !canonical.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "vault root must be a directory",
            ));
        }
        Ok(Self {
            root: canonical,
            config_dir: ".cottonmd".to_string(),
        })
    }

    pub fn with_config_dir(mut self, config_dir: impl Into<String>) -> Self {
        self.config_dir = config_dir.into();
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_dir(&self) -> &str {
        &self.config_dir
    }

    pub fn scope(&self) -> io::Result<VaultScope> {
        VaultScope::load(&self.root.join(&self.config_dir))
    }

    pub fn list_files(&self) -> io::Result<Vec<VaultFile>> {
        let scope = self.scope()?;
        let mut entries = Vec::new();
        self.walk(&self.root, &scope, &mut entries)?;
        entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        Ok(entries)
    }

    pub fn list_folders(&self) -> io::Result<Vec<String>> {
        let scope = self.scope()?;
        let mut folders = Vec::new();
        self.walk_folders(&self.root, &scope, &mut folders)?;
        folders.sort();
        Ok(folders)
    }

    pub fn read_to_string(&self, relative_path: &str) -> io::Result<String> {
        let full = self.resolve_checked(relative_path)?;
        fs::read_to_string(full)
    }

    pub fn write_string(&self, relative_path: &str, content: &str) -> io::Result<()> {
        let full = self.resolve_checked(relative_path)?;
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(full, content)
    }

    pub fn write_binary(&self, relative_path: &str, bytes: &[u8]) -> io::Result<()> {
        let full = self.resolve_checked(relative_path)?;
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(full, bytes)
    }

    pub fn stat_file(&self, relative_path: &str) -> io::Result<VaultFile> {
        let full = self.resolve_checked(relative_path)?;
        let meta = fs::metadata(&full)?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path is not a file",
            ));
        }
        let normalized = relative_path.replace('\\', "/");
        let ext = full
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_string);
        let stem = full
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        Ok(VaultFile {
            relative_path: normalized,
            stem,
            kind: EntryKind::from_extension(ext.as_deref()),
            extension: ext,
            size_bytes: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
        })
    }

    pub fn create_folder(&self, relative_path: &str) -> io::Result<()> {
        let trimmed = relative_path.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "folder path cannot be empty",
            ));
        }
        let full = self.resolve_checked(trimmed)?;
        fs::create_dir_all(full)
    }

    pub fn rename_path(&self, from_rel: &str, to_rel: &str) -> io::Result<()> {
        let from_full = self.resolve_checked(from_rel)?;
        let to_full = self.resolve_checked(to_rel)?;
        if !from_full.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("source path not found: {from_rel}"),
            ));
        }
        if to_full.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("destination already exists: {to_rel}"),
            ));
        }
        if let Some(parent) = to_full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(from_full, to_full)
    }

    pub fn duplicate_file(&self, relative_path: &str) -> io::Result<String> {
        let src = self.resolve_checked(relative_path)?;
        if !src.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("file not found: {relative_path}"),
            ));
        }
        let normalized = relative_path.replace('\\', "/");
        let (parent, file_name) = match normalized.rsplit_once('/') {
            Some((p, n)) => (Some(p), n),
            None => (None, normalized.as_str()),
        };
        let (stem, ext) = match file_name.rsplit_once('.') {
            Some((s, e)) => (s, Some(e)),
            None => (file_name, None),
        };
        let mut attempt = 1usize;
        loop {
            let candidate_name = if attempt == 1 {
                match ext {
                    Some(e) => format!("{stem} copy.{e}"),
                    None => format!("{stem} copy"),
                }
            } else {
                match ext {
                    Some(e) => format!("{stem} copy {attempt}.{e}"),
                    None => format!("{stem} copy {attempt}"),
                }
            };
            let candidate_rel = match parent {
                Some(p) => format!("{p}/{candidate_name}"),
                None => candidate_name,
            };
            let dst = self.resolve_checked(&candidate_rel)?;
            if !dst.exists() {
                fs::copy(src, dst)?;
                return Ok(candidate_rel);
            }
            attempt += 1;
        }
    }

    pub fn delete_to_trash(&self, relative_path: &str) -> io::Result<PathBuf> {
        let src = self.resolve_checked(relative_path)?;
        if !src.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("path not found: {relative_path}"),
            ));
        }
        let trash_dir = self.root.join(&self.config_dir).join("trash");
        fs::create_dir_all(&trash_dir)?;
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let base_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item");
        let dst = trash_dir.join(format!("{millis}-{base_name}"));
        fs::rename(src, &dst)?;
        Ok(dst)
    }

    pub fn resolve_checked(&self, relative_path: &str) -> io::Result<PathBuf> {
        let candidate = Path::new(relative_path);
        if candidate.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "absolute paths are not permitted inside vault operations",
            ));
        }
        let mut normalized = self.root.clone();
        for comp in candidate.components() {
            match comp {
                std::path::Component::Normal(part) => normalized.push(part),
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "path traversal outside vault root is rejected",
                    ));
                }
            }
        }
        Ok(normalized)
    }

    fn walk(&self, dir: &Path, scope: &VaultScope, out: &mut Vec<VaultFile>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_name = entry.file_name();
            let name_str = file_name.to_string_lossy();
            if name_str.starts_with('.') || name_str == self.config_dir {
                continue;
            }
            let meta = entry.metadata()?;
            let rel = path
                .strip_prefix(&self.root)
                .map_err(io::Error::other)?
                .to_string_lossy()
                .replace('\\', "/");
            if meta.is_dir() {
                if scope.should_enter_directory(&rel, &name_str) {
                    self.walk(&path, scope, out)?;
                }
            } else if meta.is_file() && scope.should_index_file(&rel) {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_string());
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                out.push(VaultFile {
                    relative_path: rel,
                    stem,
                    kind: EntryKind::from_extension(ext.as_deref()),
                    extension: ext,
                    size_bytes: meta.len(),
                    modified: meta.modified().ok(),
                    created: meta.created().ok(),
                });
            }
        }
        Ok(())
    }

    fn walk_folders(&self, dir: &Path, scope: &VaultScope, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_name = entry.file_name();
            let name_str = file_name.to_string_lossy();
            if name_str.starts_with('.') || name_str == self.config_dir {
                continue;
            }
            if entry.metadata()?.is_dir() {
                let rel = path
                    .strip_prefix(&self.root)
                    .map_err(io::Error::other)?
                    .to_string_lossy()
                    .replace('\\', "/");
                if scope.should_enter_directory(&rel, &name_str) {
                    out.push(rel);
                    self.walk_folders(&path, scope, out)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        let dir = std::env::temp_dir().join("cottonmd_vault_test_traversal");
        let _ = fs::create_dir_all(&dir);
        let vault = Vault::open(&dir).expect("open temp vault");
        assert!(vault.resolve_checked("../etc/passwd").is_err());
        assert!(vault.resolve_checked("/etc/passwd").is_err());
        assert!(vault.resolve_checked("notes/hello.md").is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn classifies_vault_extensions() {
        assert_eq!(EntryKind::from_extension(Some("md")), EntryKind::Markdown);
        assert_eq!(EntryKind::from_extension(Some("canvas")), EntryKind::Canvas);
        assert_eq!(EntryKind::from_extension(Some("base")), EntryKind::Base);
        assert_eq!(EntryKind::from_extension(Some("PDF")), EntryKind::Pdf);
        assert_eq!(EntryKind::from_extension(Some("png")), EntryKind::Attachment);
    }

    #[test]
    fn file_mutations_work_and_trash_stays_hidden() {
        let dir = std::env::temp_dir().join("cottonmd_vault_test_mutations");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let vault = Vault::open(&dir).unwrap();

        vault.create_folder("notes/sub").unwrap();
        vault.write_string("notes/a.md", "# A").unwrap();
        let stat = vault.stat_file("notes/a.md").unwrap();
        assert_eq!(stat.stem, "a");

        let copy1 = vault.duplicate_file("notes/a.md").unwrap();
        assert_eq!(copy1, "notes/a copy.md");
        let copy2 = vault.duplicate_file("notes/a.md").unwrap();
        assert_eq!(copy2, "notes/a copy 2.md");

        vault.rename_path("notes/a.md", "notes/sub/b.md").unwrap();
        assert!(vault.rename_path(&copy1, "notes/sub/b.md").is_err());
        assert!(vault.rename_path("notes/sub/b.md", "../outside.md").is_err());

        let trashed = vault.delete_to_trash("notes/sub/b.md").unwrap();
        assert!(trashed.exists());
        let listed: Vec<String> = vault
            .list_files()
            .unwrap()
            .into_iter()
            .map(|f| f.relative_path)
            .collect();
        assert_eq!(listed, vec!["notes/a copy 2.md", "notes/a copy.md"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_folders_includes_empty_nested_folders() {
        let dir = std::env::temp_dir().join("cottonmd_vault_test_empty_folders");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let vault = Vault::open(&dir).unwrap();

        vault.create_folder("EmptyDir/Nested").unwrap();
        let folders = vault.list_folders().unwrap();
        assert_eq!(folders, vec!["EmptyDir", "EmptyDir/Nested"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
