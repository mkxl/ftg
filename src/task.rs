use crate::buffer::FileVersion;
use anyhow::{Error as AnyhowError, ensure};
use camino::Utf8PathBuf;
use derive_more::{Constructor, From};
use mkutils::{Rope, Utils};
use tokio::io::AsyncReadExt;
use ulid::Ulid;

#[derive(Constructor)]
pub struct LoadBuffer {
    buffer_id: Ulid,
    abs_filepath: Utf8PathBuf,
}

#[derive(Constructor)]
pub struct BufferLoaded {
    pub buffer_id: Ulid,
    pub rope: Rope,
    pub file_version: FileVersion,
}

#[derive(From)]
pub enum TaskOutput {
    BufferLoaded(BufferLoaded),
}

#[derive(From)]
pub enum Task {
    LoadBuffer(LoadBuffer),
}

impl Task {
    async fn on_load_buffer(load_buffer: &LoadBuffer) -> Result<BufferLoaded, AnyhowError> {
        let mut file = load_buffer.abs_filepath.open_async().await?;
        let version = FileVersion::from_metadata(&file.metadata().await?)?;
        let mut text = String::new();

        file.read_to_string(&mut text).await?;
        ensure!(
            version == FileVersion::from_metadata(&file.metadata().await?)?,
            "file changed while loading"
        );

        BufferLoaded::new(load_buffer.buffer_id, Rope::from(text.as_str()), version).ok()
    }

    // TODO: is there a cleaner way than explicitly converting each branch output to a [TaskOutput]
    pub async fn into_task_output(self) -> Result<TaskOutput, AnyhowError> {
        match self {
            Self::LoadBuffer(load_buffer) => Self::on_load_buffer(&load_buffer)
                .await
                .context_path("read filepath text", &load_buffer.abs_filepath)?
                .convert::<TaskOutput>(),
        }
        .ok()
    }
}
