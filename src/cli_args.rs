use crate::{
    client::Client,
    log_store::LogStore,
    server::{Connect, Server},
};
use anyhow::Error as AnyhowError;
use camino::Utf8PathBuf;
use clap::{Args, Parser, Subcommand};
use console_subscriber::ConsoleLayer;
use derive_more::From;
use mkutils::{Logging, Utils};
use std::{fs::File, io::Error as IoError};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Args)]
struct Serve;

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

    pub fn init_logging(&self, log_file: File, log_store_limit: usize) -> LogStore {
        let log_store = LogStore::new(log_store_limit);
        let subscriber = tracing_subscriber::registry().with(log_store.file_layer(log_file));
        let console_layer = self.tokio_console_enabled.then(|| {
            ConsoleLayer::builder()
                .server_addr((Logging::DEFAULT_TOKIO_CONSOLE_IP_ADDR, self.tokio_console_port))
                .spawn()
        });

        subscriber.with(console_layer).init();

        log_store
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
    async fn connect(self, connect: Connect) -> Result<(), AnyhowError> {
        Client::connect(connect, self.config_filepath.as_deref(), &self.logging_args)
            .await
            .into_result()
    }

    fn get_default_log_file() -> Result<File, IoError> {
        std::io::stderr().to_file()
    }

    async fn serve(&self) -> Result<(), AnyhowError> {
        let log_file = self.logging_args.get_log_file_or_else(Self::get_default_log_file)?;

        Server::serve(self.config_filepath.as_deref(), &self.logging_args, log_file).await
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
            CliCommand::Serve(_serve) => self.serve().await,
        }
    }
}
