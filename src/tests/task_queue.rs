use crate::{
    task::{LoadBuffer, TaskOutput},
    task_queue::TaskQueue,
};
use camino::Utf8PathBuf;
use mkutils::Utils;
use std::collections::HashMap;
use ulid::Ulid;

struct TmpDir(Utf8PathBuf);

impl TmpDir {
    fn new(prefix: &str) -> Self {
        let dirpath =
            std::format!("{prefix}-{ulid}", ulid = Ulid::new()).join_path_to(Utf8PathBuf::tmp_dirpath().unwrap());

        std::fs::create_dir_all(&dirpath).unwrap();

        Self(dirpath)
    }

    fn join(&self, name: &str) -> Utf8PathBuf {
        self.0.join(name)
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).mem_drop();
    }
}

#[tokio::test]
async fn loads_buffers_within_concurrency_limit() {
    let tmp_dir = TmpDir::new("ftg-task-queue-test");
    let file_a = tmp_dir.join("a.txt");
    let file_b = tmp_dir.join("b.txt");
    let missing = tmp_dir.join("missing.txt");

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
