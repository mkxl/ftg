mod buffer_map;
mod config;
mod server_socket;
mod task_queue;
mod view;
mod window;

use camino::Utf8PathBuf;
use mkutils::Utils;
use ulid::Ulid;

struct TmpDir(Utf8PathBuf);

impl TmpDir {
    fn new(prefix: &str) -> Self {
        let dirpath =
            std::format!("{prefix}-{ulid}", ulid = Ulid::new()).join_path_to(Utf8PathBuf::tmp_dirpath().unwrap());

        std::fs::create_dir(&dirpath).unwrap();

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
