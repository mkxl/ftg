use crate::{
    task::{LoadBuffer, TaskOutput},
    task_queue::TaskQueue,
};
use camino::Utf8PathBuf;
use mkutils::Utils;
use std::collections::HashMap;
use ulid::Ulid;

struct TempDir(Utf8PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let dirpath = Utf8PathBuf::try_from(std::env::temp_dir())
            .unwrap()
            .join(std::format!("{prefix}-{}", Ulid::new()));

        std::fs::create_dir_all(&dirpath).unwrap();

        Self(dirpath)
    }

    fn join(&self, name: &str) -> Utf8PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).mem_drop();
    }
}

#[tokio::test]
async fn loads_buffers_within_concurrency_limit() {
    let temp_dir = TempDir::new("ftg-task-queue-test");
    let file_a = temp_dir.join("a.txt");
    let file_b = temp_dir.join("b.txt");
    let missing = temp_dir.join("missing.txt");

    std::fs::write(&file_a, "alpha").unwrap();
    std::fs::write(&file_b, "beta").unwrap();

    let id_a = Ulid::new();
    let id_b = Ulid::new();
    let id_missing = Ulid::new();

    // NOTE: max_concurrency = 0 should clamp to 1 instead of stalling
    let mut queue = TaskQueue::new(0);

    queue.push_task(LoadBuffer::new(id_a, file_a).into());
    queue.push_task(LoadBuffer::new(id_b, file_b).into());
    queue.push_task(LoadBuffer::new(id_missing, missing).into());

    assert_eq!(queue.num_running_tasks(), 1);
    assert_eq!(queue.num_pending_tasks(), 2);

    let mut loaded_texts = HashMap::new();
    let mut error_count = 0usize;

    for _ in 0..3 {
        match queue.get_next_task_output().await {
            Ok(TaskOutput::BufferLoaded(buffer_loaded)) => {
                loaded_texts.insert(buffer_loaded.buffer_id, buffer_loaded.rope.to_string());
            }
            Err(_error) => {
                error_count += 1;
            }
        }
    }

    assert_eq!(queue.num_running_tasks(), 0);
    assert_eq!(queue.num_pending_tasks(), 0);
    assert_eq!(loaded_texts.get(&id_a).map(String::as_str), Some("alpha"));
    assert_eq!(loaded_texts.get(&id_b).map(String::as_str), Some("beta"));
    assert!(!loaded_texts.contains_key(&id_missing));
    assert_eq!(error_count, 1);
}
