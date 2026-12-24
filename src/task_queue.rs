use crate::task::{Task, TaskOutput};
use anyhow::Error as AnyhowError;
use mkutils::Utils;
use num::traits::ConstOne;
use std::collections::VecDeque;
use tokio::task::JoinSet;

pub struct TaskQueue {
    max_concurrency: usize,
    tasks: VecDeque<Task>,
    task_output_res_join_set: JoinSet<Result<TaskOutput, AnyhowError>>,
}

impl TaskQueue {
    pub fn new(max_concurrency: usize) -> Self {
        let max_concurrency = max_concurrency.max(usize::ONE);
        let tasks = VecDeque::new();
        let task_output_res_join_set = JoinSet::new();

        Self {
            max_concurrency,
            tasks,
            task_output_res_join_set,
        }
    }

    fn can_spawn_task(&self) -> bool {
        self.task_output_res_join_set.len() < self.max_concurrency
    }

    // TODO: come up with a better name; conflicts with [mkutils::Utils::spawn_task]
    fn spawn_a_task(&mut self, task: Task) {
        self.task_output_res_join_set.spawn(task.into_task_output());
    }

    fn try_spawning_tasks(&mut self) {
        while self.can_spawn_task() {
            let Some(task) = self.tasks.pop_front() else { break };

            self.spawn_a_task(task);
        }
    }

    pub fn push_task(&mut self, task: Task) {
        if self.can_spawn_task() {
            self.spawn_a_task(task);
        } else {
            self.tasks.push_back(task);
        }
    }

    pub async fn get_next_task_output(&mut self) -> Result<TaskOutput, AnyhowError> {
        let task_output_res_res = self
            .task_output_res_join_set
            .join_next()
            .wait_then_unwrap_or_pending()
            .await;

        // NOTE: try spawning more tasks before propagating the [JoinError]
        self.try_spawning_tasks();

        task_output_res_res?
    }

    #[cfg(test)]
    pub fn num_running_tasks(&self) -> usize {
        self.task_output_res_join_set.len()
    }

    #[cfg(test)]
    pub const fn num_pending_tasks(&self) -> usize {
        self.tasks.len()
    }
}
