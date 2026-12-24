use crate::{
    cli_args::LoggingArgs,
    server::{Connect, Server},
    server_socket::ServerSocket,
};
use anyhow::{Context, Error as AnyhowError, bail};
use camino::Utf8Path;
use crossterm::event::EventStream as CrosstermEventStream;
use futures::{SinkExt, StreamExt};
use mkutils::{Output, Screen, Socket, Utils};
use std::{
    io::{ErrorKind, Write},
    process::{Command, Stdio},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, BufReader};

#[mkutils::empty(pub)]
impl Client {
    const MOUSE_CAPTURE_ENABLED: bool = true;
    const BRACKETED_PASTE_ENABLED: bool = true;
    const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
    const LINE_WRAP_DISABLED: bool = false;

    async fn run(connect: Connect, mut socket: Socket) -> Output<(), AnyhowError> {
        let mut screen = Screen::config()
            .with_mouse_capture(Self::MOUSE_CAPTURE_ENABLED)
            .with_bracketed_paste(Self::BRACKETED_PASTE_ENABLED)
            .with_line_wrap_disabled(Self::LINE_WRAP_DISABLED)
            .build()?;
        let mut crossterm_event_stream = CrosstermEventStream::new();

        socket.send(connect).await?;

        mkutils::loop_select! {
          crossterm_event_res_opt = crossterm_event_stream.next() => socket.send(crossterm_event_res_opt.check_next()??).await?,
          bytes_output = socket.recv::<Vec<u8>>() => screen.stdout_mut().write_all_then(&bytes_output?)?.flush()?,
        }
    }

    async fn start_server(
        path: &Utf8Path,
        config_filepath: Option<&Utf8Path>,
        logging_args: &LoggingArgs,
    ) -> Result<Socket, AnyhowError> {
        let mut command = Command::new(std::env::current_exe()?);

        if let Some(config) = config_filepath {
            command.arg("--config-file").arg(config);
        }
        logging_args.configure_server_process(&mut command)?;
        command
            .args(["serve", "--notify-ready"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = tokio::process::Command::from(command).spawn()?;
        let stdout = child.stdout.take().context("missing server readiness pipe")?;
        let ready = tokio::time::timeout(Self::STARTUP_TIMEOUT, BufReader::new(stdout).lines().next_line())
            .await
            .context("timed out waiting for server startup")??;

        if let Some(message) = ready {
            anyhow::ensure!(
                message == Server::READY,
                "unexpected server readiness message: {message}"
            );
        } else {
            let output = child.wait_with_output().await?;

            // A concurrent starter may have bound the endpoint first.
            if let Ok(socket) = ServerSocket::connect(path).await {
                return socket.ok();
            }
            bail!(
                "server startup failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }

        ServerSocket::connect(path).await?.ok()
    }

    pub async fn connect(
        connect: Connect,
        config_filepath: Option<&Utf8Path>,
        logging_args: &LoggingArgs,
    ) -> Output<(), AnyhowError> {
        let path = ServerSocket::filepath()?;
        let socket = match ServerSocket::connect(&path).await {
            Ok(socket) => socket,
            Err(error) if matches!(error.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => {
                Self::start_server(&path, config_filepath, logging_args).await?
            }
            Err(error) => return Output::EndErr(error.into()),
        };

        Self::run(connect, socket).await
    }
}
