use crate::{
    buffer_map::BufferMap,
    cli_args::LoggingArgs,
    config::Config,
    task::{LoadBuffer, TaskOutput},
    task_queue::TaskQueue,
    window::{Window, WindowCrosstermEvent, WindowOutput},
    window_map::WindowMap,
};
use anyhow::{Context, Error as AnyhowError};
use camino::{Utf8Path, Utf8PathBuf};
use clap::Args;
use mkutils::{LogStore, Output, PointU16, Screen, Socket, Utils};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Error as IoError,
    ops::BitOrAssign,
    time::{Duration, Instant},
};
use tokio::{
    net::{UnixListener, UnixStream, unix::SocketAddr},
    time::{Interval, MissedTickBehavior},
};
use ulid::Ulid;

#[derive(Args, Default, Deserialize, Serialize)]
pub struct Connect {
    #[arg(value_name = "path", value_parser = Utils::absolute_utf8_path_buf)]
    abs_paths: Vec<Utf8PathBuf>,

    #[arg(skip = Screen::size().unwrap())]
    size: PointU16,
}

pub struct Server {
    log_store: LogStore,
    unix_listener: UnixListener,
    tick_interval: Interval,
    config: Config,
    buffer_map: BufferMap,
    window_map: WindowMap,
    task_queue: TaskQueue,
    next_log_refresh: Instant,
}

impl Server {
    const CONTEXT_TOP_LEVEL: &str = "error in server top-level loop";
    const CONTEXT_NEW_VIEW: &str = "unable to create new view";
    const TICK_PERIOD_DURATION: Duration = Duration::from_millis(15);
    const LOG_REFRESH_PERIOD: Duration = Duration::from_millis(100);

    fn new(
        config_filepath: Option<&Utf8Path>,
        logging_args: &LoggingArgs,
        log_file: File,
    ) -> Result<Self, AnyhowError> {
        let config = Self::get_config(config_filepath)?;
        let log_store = logging_args.init_logging(log_file, config.log_store_limit);
        let unix_listener = Self::get_unix_listener()?;
        let buffer_map = BufferMap::new();
        let tick_interval = Self::get_tick_interval();
        let window_map = WindowMap::new();
        let task_queue = TaskQueue::new(config.max_concurrency);
        let next_log_refresh = Instant::now();
        let server = Self {
            log_store,
            unix_listener,
            tick_interval,
            config,
            buffer_map,
            window_map,
            task_queue,
            next_log_refresh,
        };

        server.ok()
    }

    pub fn get_unix_listener() -> Result<UnixListener, AnyhowError> {
        let socket_filepath = Self::socket_filepath();

        if socket_filepath.try_exists()? {
            socket_filepath.remove_file()?;
        }

        UnixListener::bind(socket_filepath)?.ok()
    }

    pub fn get_tick_interval() -> Interval {
        let mut tick_interval = Self::TICK_PERIOD_DURATION.into_interval();

        tick_interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

        tick_interval
    }

    pub fn socket_filepath() -> &'static Utf8Path {
        Utf8Path::new("/tmp/ftg.socket")
    }

    fn get_config(config_filepath: Option<&Utf8Path>) -> Result<Config, AnyhowError> {
        let Some(config_filepath) = config_filepath else { return Config::try_default() };
        let config = config_filepath
            .open()?
            .buf_reader()
            .to_value_from_mkl_reader::<Config>()?;

        config.ok()
    }

    async fn get_or_insert_buffer_from_filepath(&mut self, abs_filepath: &Utf8Path) -> Result<Ulid, AnyhowError> {
        let (buffer_id, should_load_buffer) = self.buffer_map.get_or_insert_from_filepath(abs_filepath).await?;

        if should_load_buffer {
            let load_buffer = LoadBuffer::new(buffer_id, abs_filepath.to_owned());

            self.task_queue.push_task(load_buffer.into());
        }

        buffer_id.ok()
    }

    async fn new_window(&mut self, socket: Socket, connect: Connect) -> Result<Window, IoError> {
        let mut window = Window::new(socket, connect.size, &self.config.key_map)?;

        for abs_path in connect.abs_paths {
            match self.get_or_insert_buffer_from_filepath(&abs_path).await {
                Ok(buffer_id) => window.push(buffer_id, abs_path.some()),
                Err(error) => error.context(Self::CONTEXT_NEW_VIEW).log_error().mem_drop(),
            }
        }

        window.ok()
    }

    async fn on_unix_stream(&mut self, pair_res: Result<(UnixStream, SocketAddr), IoError>) -> Result<(), AnyhowError> {
        let (unix_stream, _socket_addr) = pair_res?;
        let mut socket = unix_stream.convert::<Socket>();
        let connect = socket.recv::<Connect>().await.into_option().check_next()??;
        let window = self.new_window(socket, connect).await?;

        self.window_map.insert(window);

        ().ok()
    }

    fn close_window(&mut self, window_id: &Ulid, unit_res: Result<(), AnyhowError>) {
        self.window_map.remove(window_id);

        mkutils::log!(
            level = unit_res.level(),
            status = %unit_res.status_display(),
            "terminated client"
        );
    }

    async fn on_window_crossterm_event(
        &mut self,
        window_crossterm_event: WindowCrosstermEvent,
    ) -> Result<(), AnyhowError> {
        let mut all_windows_should_be_redrawn = false;
        let window = self
            .window_map
            .get_mut(&window_crossterm_event.window_id)
            .check_present()?;
        let unit_output = match window_crossterm_event.crossterm_event {
            Output::Ok(crossterm_event) => {
                window
                    .on_crossterm_event(
                        &self.config,
                        self.buffer_map.ref_mut(),
                        crossterm_event,
                        all_windows_should_be_redrawn.ref_mut(),
                    )
                    .await
            }
            Output::EndOk => Output::EndOk,
            Output::EndErr(anyhow_error) => Output::EndErr(anyhow_error),
        };

        if all_windows_should_be_redrawn {
            self.window_map.mark_all_windows_should_be_redrawn();
        }

        if let Some(unit_res) = unit_output.into_end() {
            self.close_window(&window_crossterm_event.window_id, unit_res);
        }

        ().ok()
    }

    fn on_window_output(&mut self, window_output: WindowOutput) {
        if let Some(anyhow_res) = window_output.unit_output.into_end() {
            self.close_window(&window_output.window_id, anyhow_res);
        }
    }

    async fn on_tick(&mut self) -> Result<(), AnyhowError> {
        if self.next_log_refresh.has_happened() {
            self.next_log_refresh = Instant::now() + Self::LOG_REFRESH_PERIOD;
            self.window_map.refresh_logs(&self.log_store).await?;
        }

        let window_outputs = self.window_map.on_tick(&self.config, self.buffer_map.ref_mut()).await;
        let mut all_windows_should_be_redrawn = false;

        for window_output in window_outputs {
            all_windows_should_be_redrawn.bitor_assign(window_output.all_windows_should_be_redrawn);
            self.on_window_output(window_output);
        }

        if all_windows_should_be_redrawn {
            self.window_map.mark_all_windows_should_be_redrawn();
        }

        ().ok()
    }

    fn on_task_output(&mut self, task_output_res: Result<TaskOutput, AnyhowError>) -> Result<(), AnyhowError> {
        match task_output_res? {
            TaskOutput::BufferLoaded(buffer_loaded) => {
                self.buffer_map
                    .get_mut(&buffer_loaded.buffer_id)
                    .check_present()?
                    .set_rope(buffer_loaded.rope);
                self.window_map.mark_all_windows_should_be_redrawn();
            }
        }

        ().ok()
    }

    async fn step(&mut self) -> Result<(), AnyhowError> {
        tokio::select! {
            pair_res = self.unix_listener.accept() => self.on_unix_stream(pair_res).await,
            window_crossterm_event = self.window_map.next_window_crossterm_event() => {
                self.on_window_crossterm_event(window_crossterm_event).await
            },
            _instant = self.tick_interval.tick() => self.on_tick().await?.ok(),
            task_output_res = self.task_queue.get_next_task_output() => self.on_task_output(task_output_res)
        }
    }

    async fn run(mut self) {
        loop {
            self.step()
                .await
                .context(Self::CONTEXT_TOP_LEVEL)
                .log_if_error()
                .mem_drop();
        }
    }

    #[tracing::instrument(err)]
    pub async fn serve(
        config_filepath: Option<&Utf8Path>,
        logging_args: &LoggingArgs,
        log_file: File,
    ) -> Result<(), AnyhowError> {
        Self::new(config_filepath, logging_args, log_file)?.run().await.ok()
    }
}
