use std::collections::VecDeque;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    Waiting,
    Running,
    Finished,
    Failed,
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Waiting => "Waiting",
            TaskStatus::Running => "Running",
            TaskStatus::Finished => "Finished",
            TaskStatus::Failed => "Failed",
            TaskStatus::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskInfo {
    pub id: String,
    pub user: String,
    pub name: String,
    pub message: String,
    pub status: TaskStatus,
    pub progress: u8,
    pub start_time: DateTime<Utc>,
    pub end_time: Option<DateTime<Utc>>,
}

/// Thread-safe background task tracker mirroring `cps/services/worker.py`.
#[derive(Clone, Default)]
pub struct TaskWorker {
    tasks: Arc<Mutex<VecDeque<TaskInfo>>>,
}

const MAX_HISTORY: usize = 100;

impl TaskWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&self, user: &str, name: &str, message: &str) -> String {
        let id = Uuid::new_v4().to_string();
        let info = TaskInfo {
            id: id.clone(),
            user: user.to_string(),
            name: name.to_string(),
            message: message.to_string(),
            status: TaskStatus::Waiting,
            progress: 0,
            start_time: Utc::now(),
            end_time: None,
        };
        let mut q = self.tasks.lock();
        q.push_front(info);
        if q.len() > MAX_HISTORY {
            q.pop_back();
        }
        id
    }

    pub fn mark_running(&self, id: &str, progress: u8) {
        let mut q = self.tasks.lock();
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            t.status = TaskStatus::Running;
            t.progress = progress.min(100);
        }
    }

    pub fn is_cancelled(&self, id: &str) -> bool {
        let q = self.tasks.lock();
        q.iter()
            .find(|t| t.id == id)
            .map(|t| t.status == TaskStatus::Cancelled)
            .unwrap_or(false)
    }

    pub fn mark_finished(&self, id: &str, message: &str) {
        let mut q = self.tasks.lock();
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            t.status = TaskStatus::Finished;
            t.progress = 100;
            t.message = message.to_string();
            t.end_time = Some(Utc::now());
        }
    }

    pub fn mark_failed(&self, id: &str, message: &str) {
        let mut q = self.tasks.lock();
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            t.status = TaskStatus::Failed;
            t.message = message.to_string();
            t.end_time = Some(Utc::now());
        }
    }

    pub fn cancel(&self, id: &str) -> bool {
        let mut q = self.tasks.lock();
        if let Some(t) = q.iter_mut().find(|t| t.id == id) {
            if matches!(t.status, TaskStatus::Waiting | TaskStatus::Running) {
                t.status = TaskStatus::Cancelled;
                t.end_time = Some(Utc::now());
                return true;
            }
        }
        false
    }

    pub fn list(&self) -> Vec<TaskInfo> {
        self.tasks.lock().iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_task_worker_lifecycle() {
        let w = TaskWorker::new();
        let id = w.enqueue("admin", "Convert", "Dune.epub -> pdf");
        w.mark_running(&id, 50);
        assert_eq!(w.list()[0].status, TaskStatus::Running);
        assert_eq!(w.list()[0].progress, 50);
        w.mark_finished(&id, "Done");
        assert_eq!(w.list()[0].status, TaskStatus::Finished);
    }
}
