use anyhow::{Error as AnyhowError, ensure};
use camino::Utf8Path;
use mkutils::{PointUsize, Rope, Utils};
use std::{fs::Metadata, os::unix::fs::MetadataExt, time::SystemTime};
use tokio::{fs::OpenOptions, io::AsyncWriteExt};
use ulid::Ulid;

#[derive(Eq, PartialEq)]
pub struct FileVersion {
    device: u64,
    inode: u64,
    len: u64,
    modified: SystemTime,
}

impl FileVersion {
    pub fn from_metadata(metadata: &Metadata) -> Result<Self, AnyhowError> {
        ensure!(metadata.is_file(), "not a regular file");

        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            len: metadata.len(),
            modified: metadata.modified()?,
        }
        .ok()
    }
}

pub struct Buffer {
    buffer_id: Ulid,
    rope: Rope,
    file_version: Option<FileVersion>,
}

impl Buffer {
    pub fn new() -> Self {
        let buffer_id = Ulid::new();

        Self {
            buffer_id,
            rope: Rope::new(),
            file_version: None,
        }
    }

    pub const fn is_loaded(&self) -> bool {
        self.file_version.is_some()
    }

    pub async fn save(&mut self, filepath: &Utf8Path) -> Result<(), AnyhowError> {
        let Some(version) = &self.file_version else { anyhow::bail!("buffer has not finished loading") };
        let mut file = OpenOptions::open(OpenOptions::new().read(true).write(true), filepath).await?;
        let current_version = FileVersion::from_metadata(&file.metadata().await?)?;

        ensure!(*version == current_version, "file has changed on disk");

        // Write through the checked handle to preserve hard links. Only shorten after all bytes were written.
        let text = self.rope.to_string();

        file.write_all(text.as_bytes()).await?;
        file.flush().await?;
        file.set_len(u64::try_from(text.len())?).await?;
        file.sync_data().await?;
        self.file_version = FileVersion::from_metadata(&file.metadata().await?)?.some();

        ().ok()
    }

    pub const fn buffer_id(&self) -> Ulid {
        self.buffer_id
    }

    pub const fn rope(&self) -> &Rope {
        &self.rope
    }

    pub const fn rope_mut(&mut self) -> &mut Rope {
        &mut self.rope
    }

    pub fn content_size(&self) -> PointUsize {
        let mut size = self.rope.size();

        size.y.increment();

        size
    }

    pub fn finish_loading(&mut self, rope: Rope, version: FileVersion) {
        self.rope = rope;
        self.file_version = version.some();
    }
}
