use crate::{
    client::Client,
    server::{Connect, Server},
    server_socket::ServerSocket,
};
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use clap::{Args, Parser, Subcommand};
use derive_more::From;
use mkutils::{LogStore, Logging, Screen, Utils};
use std::{fs::File, io::Error as IoError, process::Command};
use tracing_subscriber::fmt::writer::MakeWriterExt;

#[derive(Args)]
struct Serve {
    #[arg(long, hide = true)]
    notify_ready: bool,
}

#[derive(From, Subcommand)]
enum CliCommand {
    Connect(Connect),
    Serve(Serve),
}

#[derive(Args, Debug)]
pub struct LoggingArgs {
    #[arg(long = "log-file")]
    log_filepath: Option<Utf8PathBuf>,

    #[arg(long = "tokio-console")]
    tokio_console_enabled: bool,

    #[arg(default_value_t = Logging::DEFAULT_TOKIO_CONSOLE_PORT, long = "tokio-console-port")]
    tokio_console_port: u16,
}

impl LoggingArgs {
    const LOGGING_JSON_ENABLED: bool = true;

    pub fn get_log_file_or_else<E>(
        &self,
        get_default_log_file: impl FnOnce() -> Result<File, E>,
    ) -> Result<File, AnyhowError>
    where
        AnyhowError: From<E>,
    {
        if let Some(log_filepath) = self.log_filepath.as_deref() {
            log_filepath.create()?
        } else {
            get_default_log_file()?
        }
        .ok()
    }

    pub fn configure_server_process(&self, command: &mut Command) -> Result<(), AnyhowError> {
        let log_path = if let Some(path) = &self.log_filepath {
            path.clone()
        } else {
            Utf8PathBuf::tmp_dirpath()?.join(format!("ftg-{}.log", ulid::Ulid::new()))
        };

        command.arg("--log-file").arg(log_path);
        if self.tokio_console_enabled {
            command.arg("--tokio-console");
        }
        command
            .arg("--tokio-console-port")
            .arg(self.tokio_console_port.to_string());
        ().ok()
    }

    pub fn init_logging(&self, log_file: File, log_store_limit: usize) -> LogStore {
        let [writer_log_store, reader_log_store] = LogStore::new(log_store_limit).repeated();
        let writer = log_file.and(writer_log_store);
        let logging = Logging::default()
            .with_json_enabled(Self::LOGGING_JSON_ENABLED)
            .with_tokio_console_port(self.tokio_console_port)
            .with_tokio_console_enabled(self.tokio_console_enabled)
            .with_writer(writer);

        logging.init();

        reader_log_store
    }
}

#[derive(Parser)]
pub struct CliArgs {
    #[arg(long = "config-file")]
    config_filepath: Option<Utf8PathBuf>,

    #[command(flatten)]
    logging_args: LoggingArgs,

    #[command(subcommand)]
    cli_command: Option<CliCommand>,

    #[command(flatten)]
    connect: Connect,
}

impl CliArgs {
    async fn connect(self, mut connect: Connect) -> Result<(), AnyhowError> {
        connect.size = Screen::size()?;

        Client::connect(connect, self.config_filepath.as_deref(), &self.logging_args)
            .await
            .into_result()
    }

    fn get_default_log_file() -> Result<File, IoError> {
        std::io::stderr().to_file()
    }

    async fn serve(&self, notify_ready: bool) -> Result<(), AnyhowError> {
        if notify_ready {
            rustix::process::setsid()?;
        }

        let socket = ServerSocket::bind(&ServerSocket::filepath()?).await?;
        let log_file = self.logging_args.get_log_file_or_else(Self::get_default_log_file)?;

        Server::serve(
            socket,
            notify_ready,
            self.config_filepath.as_deref(),
            &self.logging_args,
            log_file,
        )
        .await
    }

    fn take_cli_command(&mut self) -> CliCommand {
        if let Some(cli_command) = self.cli_command.take() {
            cli_command
        } else {
            self.connect.mem_take().into()
        }
    }

    pub async fn run(mut self) -> Result<(), AnyhowError> {
        match self.take_cli_command() {
            CliCommand::Connect(connect) => self.connect(connect).await,
            CliCommand::Serve(serve) => self.serve(serve.notify_ready).await,
        }
    }
}
