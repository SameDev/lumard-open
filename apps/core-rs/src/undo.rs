use lumard_language::tr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

const MAX_ENTRIES: usize = 100;
const MAX_AGE_DAYS: i64 = 7;
const MAX_FILE_BYTES: u64 = 20_000_000;
const MAX_TOTAL_BYTES: u64 = 200_000_000;

static STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Error)]
pub enum UndoError {
    #[error(
        "{}",
        tr(
            "Não há alteração do Lumard para desfazer.",
            "There is no Lumard change to undo."
        )
    )]
    NotFound,
    #[error("{}", tr("O arquivo mudou depois dessa alteração. Se o Lumard mexeu nele de novo, desfaça a alteração mais nova primeiro.", "The file changed after that change. If Lumard touched it again, undo the newest change first."))]
    Changed,
    #[error(
        "{}",
        tr(
            "O arquivo atual é grande demais para guardar uma cópia; nada foi escrito.",
            "The current file is too large to keep a copy; nothing was written."
        )
    )]
    TooLarge,
    #[error(
        "{}",
        tr(
            "O caminho não é um arquivo comum; nada foi escrito.",
            "The path is not a regular file; nothing was written."
        )
    )]
    NotAFile,
    #[error(
        "{}",
        tr(
            "Falha ao acessar o arquivo ou a cópia de segurança.",
            "Could not access the file or its backup copy."
        )
    )]
    Io(#[from] io::Error),
}

impl UndoError {
    pub fn code(&self) -> &'static str {
        match self {
            UndoError::NotFound => "UNDO_NOT_FOUND",
            UndoError::Changed => "UNDO_FILE_CHANGED",
            UndoError::TooLarge => "UNDO_FILE_TOO_LARGE",
            UndoError::NotAFile => "UNDO_NOT_A_FILE",
            UndoError::Io(_) => "UNDO_IO_FAILED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: String,
    path: PathBuf,
    tool: String,
    created_at: DateTime<Utc>,
    created: bool,
    after_hash: String,
}

/// One file change Lumard made and can still take back.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub id: String,
    pub path: PathBuf,
    pub tool: String,
    pub created_at: DateTime<Utc>,
    pub created: bool,
}

impl From<Record> for FileChange {
    fn from(record: Record) -> Self {
        FileChange {
            id: record.id,
            path: record.path,
            tool: record.tool,
            created_at: record.created_at,
            created: record.created,
        }
    }
}

/// Copies of files as they were before Lumard changed them. They can hold
/// private content, so they stay in the data dir (0700/0600) and expire.
#[derive(Debug, Clone)]
pub struct UndoStore {
    dir: PathBuf,
}

impl UndoStore {
    pub fn new(data_dir: &Path) -> Self {
        UndoStore {
            dir: data_dir.join("undo"),
        }
    }

    /// Writes `content` to `path`, keeping what was there before. If the copy
    /// can't be kept, the file is left untouched.
    pub async fn write(
        &self,
        tool: &'static str,
        path: &Path,
        content: &str,
    ) -> Result<(), UndoError> {
        let (store, path, content) = (self.clone(), path.to_path_buf(), content.to_string());
        blocking(move || store.write_now(tool, &path, content.as_bytes())).await
    }

    pub async fn list(&self) -> Result<Vec<FileChange>, UndoError> {
        let store = self.clone();
        blocking(move || {
            let _guard = lock();
            store.prune()?;
            Ok(store.records()?.into_iter().map(Into::into).collect())
        })
        .await
    }

    /// Takes back the change with this id, or the most recent one.
    pub async fn revert(&self, id: Option<&str>) -> Result<FileChange, UndoError> {
        let (store, id) = (self.clone(), id.map(str::to_string));
        blocking(move || store.revert_now(id.as_deref())).await
    }

    fn write_now(&self, tool: &str, path: &Path, content: &[u8]) -> Result<(), UndoError> {
        let _guard = lock();
        let before = match fs::metadata(path) {
            Ok(metadata) if !metadata.is_file() => return Err(UndoError::NotAFile),
            Ok(metadata) if metadata.len() > MAX_FILE_BYTES => return Err(UndoError::TooLarge),
            Ok(_) => Some(fs::read(path)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if before.as_deref() == Some(content) {
            return Ok(());
        }
        let parent = path.parent().ok_or(UndoError::NotAFile)?;
        fs::create_dir_all(parent)?;
        let resolved = match before {
            Some(_) => fs::canonicalize(path)?,
            None => fs::canonicalize(parent)?.join(path.file_name().ok_or(UndoError::NotAFile)?),
        };
        let now = Utc::now();
        let mut record = Record {
            id: format!(
                "{:020}-{}",
                now.timestamp_nanos_opt().unwrap_or_default(),
                uuid::Uuid::new_v4().simple()
            ),
            path: resolved,
            tool: tool.to_string(),
            created_at: now,
            created: before.is_none(),
            after_hash: hash(content),
        };
        if let Err(error) = self.save(&record, before.as_deref()) {
            self.discard(&record.id);
            return Err(error);
        }
        if let Err(error) = fs::write(path, content) {
            let recovered = match &before {
                Some(bytes) => fs::write(path, bytes).is_ok(),
                None => remove_if_present(path).is_ok(),
            };
            if recovered {
                self.discard(&record.id);
            } else if let Ok(current) = fs::read(path) {
                record.after_hash = hash(&current);
                let _ = self.save_record(&record);
            }
            return Err(error.into());
        }
        if let Err(error) = self.prune() {
            tracing::warn!(%error, "could not prune old undo copies");
        }
        Ok(())
    }

    fn revert_now(&self, id: Option<&str>) -> Result<FileChange, UndoError> {
        let _guard = lock();
        self.prune()?;
        let record = self
            .records()?
            .into_iter()
            .find(|record| id.is_none_or(|id| record.id == id))
            .ok_or(UndoError::NotFound)?;
        let unchanged = fs::canonicalize(&record.path).is_ok_and(|path| path == record.path)
            && fs::metadata(&record.path)
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= MAX_FILE_BYTES)
            && fs::read(&record.path).is_ok_and(|current| hash(&current) == record.after_hash);
        if !unchanged {
            return Err(UndoError::Changed);
        }
        if record.created {
            fs::remove_file(&record.path)?;
        } else {
            let before = fs::read(self.copy_path(&record.id))?;
            fs::write(&record.path, before)?;
        }
        self.discard(&record.id);
        Ok(record.into())
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    fn copy_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.before"))
    }

    fn save(&self, record: &Record, before: Option<&[u8]>) -> Result<(), UndoError> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        if let Some(bytes) = before {
            write_private(&self.copy_path(&record.id), bytes)?;
        }
        self.save_record(record)
    }

    fn save_record(&self, record: &Record) -> Result<(), UndoError> {
        let json = serde_json::to_vec(record).map_err(io::Error::from)?;
        Ok(write_private(&self.record_path(&record.id), &json)?)
    }

    fn discard(&self, id: &str) {
        for path in [self.record_path(id), self.copy_path(id)] {
            if let Err(error) = remove_if_present(&path) {
                tracing::warn!(%error, "could not remove an undo copy");
            }
        }
    }

    /// Newest first.
    fn records(&self) -> Result<Vec<Record>, UndoError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut records: Vec<Record> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| serde_json::from_slice(&fs::read(path).ok()?).ok())
            .collect();
        records.sort_by(|left, right| right.id.cmp(&left.id));
        Ok(records)
    }

    fn prune(&self) -> Result<(), UndoError> {
        let oldest = Utc::now() - Duration::days(MAX_AGE_DAYS);
        let mut total = 0;
        for (index, record) in self.records()?.into_iter().enumerate() {
            total += fs::metadata(self.copy_path(&record.id)).map_or(0, |metadata| metadata.len());
            if index >= MAX_ENTRIES || total > MAX_TOTAL_BYTES || record.created_at < oldest {
                self.discard(&record.id);
            }
        }
        Ok(())
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, UndoError> + Send + 'static,
) -> Result<T, UndoError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(io::Error::other)?
}

fn lock() -> MutexGuard<'static, ()> {
    STORE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: UndoStore,
        root: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        Fixture {
            store: UndoStore::new(&root.join("data")),
            root,
            _dir: dir,
        }
    }

    #[tokio::test]
    async fn restores_the_previous_content_and_keeps_the_file_mode() {
        let f = fixture();
        let file = f.root.join("run.sh");
        fs::write(&file, "antes").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();

        f.store.write("t", &file, "depois").await.unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "depois");
        let undone = f.store.revert(None).await.unwrap();

        assert_eq!(undone.path, file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "antes");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert!(f.store.list().await.unwrap().is_empty());
        assert_eq!(fs::read_dir(f.root.join("data/undo")).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn removes_a_file_that_did_not_exist_before() {
        let f = fixture();
        let file = f.root.join("sub/novo.md");
        f.store.write("t", &file, "novo").await.unwrap();
        assert!(f.store.revert(None).await.unwrap().created);
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn walks_back_several_changes_newest_first() {
        let f = fixture();
        let file = f.root.join("a.txt");
        fs::write(&file, "0").unwrap();
        f.store.write("t", &file, "1").await.unwrap();
        f.store.write("t", &file, "2").await.unwrap();
        let oldest = f.store.list().await.unwrap().pop().unwrap();

        assert!(matches!(
            f.store.revert(Some(&oldest.id)).await,
            Err(UndoError::Changed)
        ));
        f.store.revert(None).await.unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "1");
        f.store.revert(None).await.unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "0");
        assert!(matches!(
            f.store.revert(None).await,
            Err(UndoError::NotFound)
        ));
    }

    #[tokio::test]
    async fn never_overwrites_an_edit_made_by_someone_else() {
        let f = fixture();
        let file = f.root.join("a.txt");
        f.store.write("t", &file, "lumard").await.unwrap();
        fs::write(&file, "minha edição").unwrap();
        assert!(matches!(
            f.store.revert(None).await,
            Err(UndoError::Changed)
        ));
        assert_eq!(fs::read_to_string(&file).unwrap(), "minha edição");
        assert_eq!(f.store.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn refuses_a_path_later_swapped_for_a_symlink() {
        let f = fixture();
        let file = f.root.join("a.txt");
        let other = f.root.join("other.txt");
        fs::write(&file, "antes").unwrap();
        f.store.write("t", &file, "igual").await.unwrap();
        fs::write(&other, "igual").unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        assert!(matches!(
            f.store.revert(None).await,
            Err(UndoError::Changed)
        ));
        assert_eq!(fs::read_to_string(&other).unwrap(), "igual");
    }

    #[tokio::test]
    async fn leaves_the_file_alone_when_the_copy_cannot_be_kept() {
        let f = fixture();
        let file = f.root.join("a.txt");
        fs::write(&file, "antes").unwrap();
        fs::write(f.root.join("data"), "not a directory").unwrap();
        assert!(f.store.write("t", &file, "depois").await.is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "antes");
    }

    #[tokio::test]
    async fn copies_are_private_and_identical_writes_are_not_recorded() {
        let f = fixture();
        let file = f.root.join("a.txt");
        fs::write(&file, "antes").unwrap();
        f.store.write("t", &file, "antes").await.unwrap();
        assert!(f.store.list().await.unwrap().is_empty());

        f.store.write("t", &file, "depois").await.unwrap();
        let dir = f.root.join("data/undo");
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for entry in fs::read_dir(&dir).unwrap() {
            let mode = entry.unwrap().metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[tokio::test]
    async fn drops_expired_and_excess_copies() {
        let f = fixture();
        let file = f.root.join("a.txt");
        for index in 0..MAX_ENTRIES + 5 {
            f.store.write("t", &file, &index.to_string()).await.unwrap();
        }
        assert_eq!(f.store.list().await.unwrap().len(), MAX_ENTRIES);

        for mut record in f.store.records().unwrap().into_iter().skip(1) {
            record.created_at -= Duration::days(MAX_AGE_DAYS + 1);
            f.store.save_record(&record).unwrap();
        }
        assert_eq!(f.store.list().await.unwrap().len(), 1);
    }
}
