use crate::buffer::Buffer;
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use derive_more::{Constructor, From};
use mkutils::{Rope, Utils};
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
    async fn on_load_buffer(load_buffer: LoadBuffer) -> Result<BufferLoaded, AnyhowError> {
        let rope = Buffer::rope_from_filepath(&load_buffer.abs_filepath).await?;
        let task_output = BufferLoaded::new(load_buffer.buffer_id, rope);

        task_output.ok()
    }

    // TODO: is there a cleaner way than explicitly converting each branch output to a [TaskOutput]
    pub async fn into_task_output(self) -> Result<TaskOutput, AnyhowError> {
        match self {
            Self::LoadBuffer(load_buffer) => Self::on_load_buffer(load_buffer).await?.convert::<TaskOutput>(),
        }
        .ok()
    }
}
