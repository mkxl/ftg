use camino::Utf8PathBuf;
use crossterm::event::Event;
use futures::SinkExt;
use mkutils::{Output, PointU16, Socket};
use std::{
    fs::{self, DirBuilder},
    io::{self, ErrorKind},
    os::unix::fs::DirBuilderExt,
    process::Stdio,
    time::Duration,
};
use tokio::{
    process::Command,
    time::{sleep, timeout},
};
use ulid::Ulid;

struct RuntimeDir(Utf8PathBuf);

impl Drop for RuntimeDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn headless_server_survives_loss_of_launcher_and_first_window() {
    let path = Utf8PathBuf::try_from(std::env::temp_dir())
        .unwrap()
        .join(format!("ftg-{}", Ulid::new()));

    DirBuilder::create(DirBuilder::new().mode(0o700), &path).unwrap();

    let runtime = RuntimeDir(path);
    let endpoint = runtime.0.join("ftg/server.socket");
    let (readiness_reader, readiness_writer) = io::pipe().unwrap();

    drop(readiness_reader);

    let mut server = Command::new(env!("CARGO_BIN_EXE_ftg"))
        .arg("--log-file")
        .arg(runtime.0.join("server.log"))
        .args(["serve", "--notify-ready"])
        .env("XDG_RUNTIME_DIR", &runtime.0)
        .stdin(Stdio::null())
        .stdout(readiness_writer)
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    timeout(Duration::from_secs(10), async {
        let mut first = loop {
            match Socket::connect(endpoint.as_std_path()).await {
                Ok(socket) => break socket,
                Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                    assert!(server.try_wait().unwrap().is_none(), "server exited during startup");
                    sleep(Duration::from_millis(10)).await;
                }
                Err(error) => panic!("connect: {error}"),
            }
        };
        open_window(&mut first).await;

        let mut second = Socket::connect(endpoint.as_std_path()).await.unwrap();

        open_window(&mut second).await;
        drop(first);
        second.send(Event::Resize(100, 30)).await.unwrap();
        assert!(matches!(second.recv::<Vec<u8>>().await, Output::Ok(frame) if !frame.is_empty()));
    })
    .await
    .unwrap();
    server.kill().await.unwrap();
}

async fn open_window(socket: &mut Socket) {
    socket
        .send((Vec::<Utf8PathBuf>::new(), PointU16::new(80, 24)))
        .await
        .unwrap();
    assert!(matches!(socket.recv::<Vec<u8>>().await, Output::Ok(frame) if !frame.is_empty()));
}
