use crate::buffer::Buffer;
use anyhow::{Context, Error as AnyhowError};
use camino::{Utf8Path, Utf8PathBuf};
use mkutils::Utils;
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    os::unix::fs::MetadataExt,
};
use ulid::Ulid;

#[derive(Hash, PartialEq, Eq)]
pub enum FileIdentity {
    Existing { device: u64, inode: u64 },
    Missing(Utf8PathBuf),
}

#[derive(Default)]
pub struct BufferMap {
    buffer_map: HashMap<Ulid, Buffer>,
    buffer_ids: HashMap<FileIdentity, Ulid>,
}

impl BufferMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_mut(&mut self, buffer_id: &Ulid) -> Option<&mut Buffer> {
        self.buffer_map.get_mut(buffer_id)
    }

    pub fn retain_used(&mut self, used: &HashSet<Ulid>) {
        self.buffer_map.retain(|id, _| used.contains(id));
        self.buffer_ids.retain(|_, id| used.contains(id));
    }

    pub fn get_or_insert(&mut self, identity: FileIdentity) -> (Ulid, bool) {
        if let Some(id) = self.buffer_ids.get(&identity) {
            return (*id, false);
        }

        let should_load = matches!(identity, FileIdentity::Existing { .. });
        let buffer = Buffer::new();
        let id = buffer.buffer_id();

        self.buffer_map.insert(id, buffer);
        self.buffer_ids.insert(identity, id);
        (id, should_load)
    }

    pub async fn get_or_insert_from_filepath(&mut self, filepath: &Utf8Path) -> Result<(Ulid, bool), AnyhowError> {
        let identity = match filepath.metadata_async().await {
            Ok(metadata) => FileIdentity::Existing {
                device: metadata.dev(),
                inode: metadata.ino(),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => {
                // Canonicalize the longest existing prefix so aliases through parent symlinks
                // identify the same new file, even when some directories are also missing.
                let absolute = filepath.as_str().absolute_utf8_path_buf()?;
                let mut ancestor = absolute.as_path();
                let canonical = loop {
                    ancestor = ancestor.parent().context("missing parent directory")?;
                    match tokio::fs::canonicalize(ancestor).await {
                        Ok(path) => break Utf8PathBuf::try_from(path)?,
                        Err(error) if error.kind() == ErrorKind::NotFound => (),
                        Err(error) => return Err(error.into()),
                    }
                };

                FileIdentity::Missing(canonical.join(absolute.strip_prefix(ancestor)?))
            }
            Err(error) => return Err(error).with_context(|| format!("get metadata for {filepath}")),
        };

        self.get_or_insert(identity).ok()
    }
}
