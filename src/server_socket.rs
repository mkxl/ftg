use anyhow::{Context, Error as AnyhowError, ensure};
use camino::{Utf8Path, Utf8PathBuf};
use mkutils::{Socket, Utils};
use rustix::process::geteuid;
use std::{
    env,
    fs::{DirBuilder, File},
    io::{Error as IoError, ErrorKind},
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt},
};
use tokio::net::{UnixListener, UnixStream};

pub struct ServerSocket {
    pub listener: UnixListener,
    path: Utf8PathBuf,
    identity: (u64, u64),
}

impl ServerSocket {
    pub fn filepath() -> Result<Utf8PathBuf, AnyhowError> {
        let uid = geteuid().as_raw();
        let directory = match env::var_os("XDG_RUNTIME_DIR") {
            Some(path) => {
                let runtime = Utf8PathBuf::try_from(std::path::PathBuf::from(path))?;

                Self::check_directory(&runtime)?;
                runtime.join("ftg")
            }
            None => Utf8PathBuf::from(format!("/tmp/ftg-{uid}")),
        };

        match DirBuilder::create(DirBuilder::new().mode(0o700), &directory) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
            _ => (),
        }

        Self::check_directory(&directory)?;
        directory.join("server.socket").ok()
    }

    fn check_directory(directory: &Utf8Path) -> Result<(), AnyhowError> {
        let metadata = directory.symlink_metadata()?;

        ensure!(
            directory.is_absolute()
                && metadata.is_dir()
                && metadata.uid() == geteuid().as_raw()
                && metadata.mode() & 0o777 == 0o700,
            "{directory} must be a private absolute directory owned by the current user"
        );
        ().ok()
    }

    fn check_socket(path: &Utf8Path) -> Result<(), IoError> {
        let metadata = path.symlink_metadata()?;

        if metadata.file_type().is_socket() && metadata.uid() == geteuid().as_raw() {
            ().ok()
        } else {
            Err(IoError::new(
                ErrorKind::PermissionDenied,
                format!("refusing non-socket or foreign endpoint: {path}"),
            ))
        }
    }

    pub async fn connect(path: &Utf8Path) -> Result<Socket, IoError> {
        Self::check_socket(path)?;
        Socket::connect(path.as_std_path()).await
    }

    // Serialize stale-socket recovery with other ftg starters. The directory is private and
    // stable; locking it avoids both lock-file substitution and unlink/recreate races.
    pub async fn bind(path: &Utf8Path) -> Result<Self, AnyhowError> {
        let directory = File::open(path.parent().context("missing socket directory")?)?;

        let _directory_lock = tokio::task::spawn_blocking(move || {
            directory.lock()?;
            Ok::<_, IoError>(directory)
        })
        .await??;

        let listener = match UnixListener::bind(path) {
            Ok(listener) => listener,
            Err(error) if error.kind() == ErrorKind::AddrInUse => {
                Self::check_socket(path)?;
                match UnixStream::connect(path).await {
                    Err(probe) if probe.kind() == ErrorKind::ConnectionRefused => path.remove_file()?,
                    Ok(_) => return Err(error.into()),
                    Err(probe) => return Err(probe.into()),
                }

                UnixListener::bind(path)?
            }
            Err(error) => return Err(error.into()),
        };
        let metadata = path.symlink_metadata()?;

        Self {
            listener,
            path: path.to_owned(),
            identity: (metadata.dev(), metadata.ino()),
        }
        .ok()
    }
}

impl Drop for ServerSocket {
    fn drop(&mut self) {
        if let Ok(metadata) = self.path.symlink_metadata()
            && (metadata.dev(), metadata.ino()) == self.identity
        {
            let _ = self.path.remove_file();
        }
    }
}
