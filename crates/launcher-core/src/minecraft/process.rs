use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, Mutex, RwLock};
use uuid::Uuid;

use crate::error::{LauncherError, Result};
use crate::minecraft::launch::LaunchCommandSpec;

const MAX_LOG_LINES: usize = 500;

/// Lifecycle state of a launched Minecraft process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum GameProcessState {
    Running,
    ExitedCleanly { exit_code: i32 },
    Crashed { exit_code: i32 },
    Terminated,
}

/// Real-time log line emitted by a running Minecraft child process.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLogEvent {
    pub run_id: String,
    pub stream: String,
    pub line: String,
    pub timestamp: String,
}

/// Public snapshot of a running or recently exited game instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameProcessSummary {
    pub run_id: String,
    pub version_id: String,
    pub pid: Option<u32>,
    pub started_at: String,
    pub status: GameProcessState,
    pub recent_logs: Vec<String>,
}

/// Unified event emitted by the process supervisor to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GameEvent {
    Log(GameLogEvent),
    Status(GameProcessSummary),
}

struct ManagedProcess {
    summary: GameProcessSummary,
    logs: Arc<Mutex<VecDeque<String>>>,
    child: Arc<Mutex<Option<Child>>>,
    /// Set by [`ProcessManager::stop`] so the exit watcher reports `Terminated`
    /// instead of mistaking the killed process for a crash.
    stop_requested: Arc<AtomicBool>,
}

/// Tracks multiple concurrent Minecraft processes, captures logs, and detects crashes.
#[derive(Clone, Default)]
pub struct ProcessManager {
    processes: Arc<RwLock<HashMap<String, Arc<ManagedProcess>>>>,
}

impl ProcessManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spawns a Minecraft JVM process and begins streaming stdout/stderr + exit detection.
    pub async fn spawn(
        &self,
        version_id: impl Into<String>,
        spec: LaunchCommandSpec,
        event_tx: Option<mpsc::UnboundedSender<GameEvent>>,
    ) -> Result<GameProcessSummary> {
        tokio::fs::create_dir_all(&spec.working_dir).await?;

        let mut cmd = Command::new(&spec.java_executable);
        cmd.args(&spec.args)
            .current_dir(&spec.working_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| LauncherError::Process(format!("Failed to start Java process: {e}")))?;

        let pid = child.id();
        let run_id = Uuid::new_v4().to_string();
        let started_at = Utc::now().to_rfc3339();
        let version_id = version_id.into();

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let summary = GameProcessSummary {
            run_id: run_id.clone(),
            version_id,
            pid,
            started_at,
            status: GameProcessState::Running,
            recent_logs: Vec::new(),
        };

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
        let child_slot = Arc::new(Mutex::new(Some(child)));
        let stop_requested = Arc::new(AtomicBool::new(false));
        let managed = Arc::new(ManagedProcess {
            summary: summary.clone(),
            logs: Arc::clone(&logs),
            child: Arc::clone(&child_slot),
            stop_requested: Arc::clone(&stop_requested),
        });

        self.processes
            .write()
            .await
            .insert(run_id.clone(), Arc::clone(&managed));

        if let Some(tx) = &event_tx {
            let _ = tx.send(GameEvent::Status(summary.clone()));
        }

        if let Some(out) = stdout {
            spawn_log_reader(
                run_id.clone(),
                "stdout",
                out,
                Arc::clone(&logs),
                event_tx.clone(),
            );
        }
        if let Some(err) = stderr {
            spawn_log_reader(
                run_id.clone(),
                "stderr",
                err,
                Arc::clone(&logs),
                event_tx.clone(),
            );
        }

        let processes_ref = Arc::clone(&self.processes);
        let run_id_wait = run_id.clone();
        tokio::spawn(async move {
            let exit_status = loop {
                let maybe_status = {
                    let mut guard = child_slot.lock().await;
                    match guard.as_mut() {
                        Some(child) => match child.try_wait() {
                            Ok(Some(status)) => Some(Ok(status)),
                            Ok(None) => None,
                            Err(e) => Some(Err(e)),
                        },
                        None => break None,
                    }
                };

                match maybe_status {
                    Some(Ok(status)) => break Some(status),
                    Some(Err(err)) => {
                        tracing::error!(run_id = %run_id_wait, error = %err, "Failed polling game exit");
                        break None;
                    }
                    None => tokio::time::sleep(std::time::Duration::from_millis(250)).await,
                }
            };

            *child_slot.lock().await = None;

            let new_state = if stop_requested.load(Ordering::SeqCst) {
                GameProcessState::Terminated
            } else {
                match exit_status {
                    Some(status) => {
                        let code = status.code().unwrap_or(-1);
                        if status.success() {
                            GameProcessState::ExitedCleanly { exit_code: code }
                        } else {
                            GameProcessState::Crashed { exit_code: code }
                        }
                    }
                    None => GameProcessState::Terminated,
                }
            };

            let recent: Vec<String> = logs.lock().await.iter().cloned().collect();
            let mut map = processes_ref.write().await;
            if let Some(existing) = map.get(&run_id_wait) {
                let updated_summary = GameProcessSummary {
                    run_id: existing.summary.run_id.clone(),
                    version_id: existing.summary.version_id.clone(),
                    pid: existing.summary.pid,
                    started_at: existing.summary.started_at.clone(),
                    status: new_state,
                    recent_logs: recent,
                };
                let replacement = Arc::new(ManagedProcess {
                    summary: updated_summary.clone(),
                    logs: Arc::clone(&existing.logs),
                    child: Arc::clone(&existing.child),
                    stop_requested: Arc::clone(&existing.stop_requested),
                });
                map.insert(run_id_wait.clone(), replacement);

                if let Some(tx) = event_tx {
                    let _ = tx.send(GameEvent::Status(updated_summary));
                }
            }
        });

        Ok(summary)
    }

    /// Lists all active and recently completed game processes with recent log lines.
    pub async fn list(&self) -> Vec<GameProcessSummary> {
        let entries: Vec<Arc<ManagedProcess>> =
            self.processes.read().await.values().cloned().collect();
        let mut out = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut s = entry.summary.clone();
            s.recent_logs = entry.logs.lock().await.iter().cloned().collect();
            out.push(s);
        }
        out.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        out
    }

    /// Terminates a running Minecraft process by `run_id`.
    pub async fn stop(&self, run_id: &str) -> Result<()> {
        let entry = self
            .processes
            .read()
            .await
            .get(run_id)
            .cloned()
            .ok_or_else(|| LauncherError::NotFound(format!("Running game {run_id}")))?;

        let mut guard = entry.child.lock().await;
        if let Some(child) = guard.as_mut() {
            // Flag the stop before killing so the exit watcher classifies the
            // signal-death exit as an intentional termination, not a crash.
            entry.stop_requested.store(true, Ordering::SeqCst);
            child.kill().await?;
        }
        Ok(())
    }
}

fn spawn_log_reader<R>(
    run_id: String,
    stream: &'static str,
    reader: R,
    logs: Arc<Mutex<VecDeque<String>>>,
    event_tx: Option<mpsc::UnboundedSender<GameEvent>>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let formatted = format!("[{stream}] {line}");
            {
                let mut guard = logs.lock().await;
                if guard.len() >= MAX_LOG_LINES {
                    guard.pop_front();
                }
                guard.push_back(formatted.clone());
            }
            if let Some(tx) = &event_tx {
                let _ = tx.send(GameEvent::Log(GameLogEvent {
                    run_id: run_id.clone(),
                    stream: stream.to_string(),
                    line: formatted,
                    timestamp: Utc::now().to_rfc3339(),
                }));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[tokio::test]
    async fn captures_output_and_detects_nonzero_crash_exit() {
        let tmp = tempdir().unwrap();
        let manager = ProcessManager::new();
        let (tx, mut rx) = mpsc::unbounded_channel();

        let (exe, args) = if cfg!(windows) {
            (
                PathBuf::from("cmd"),
                vec!["/C".into(), "echo crash-line && exit /B 2".into()],
            )
        } else {
            (
                PathBuf::from("sh"),
                vec!["-c".into(), "echo crash-line && exit 2".into()],
            )
        };

        let summary = manager
            .spawn(
                "test-1.21",
                LaunchCommandSpec {
                    java_executable: exe,
                    working_dir: tmp.path().to_path_buf(),
                    args,
                },
                Some(tx),
            )
            .await
            .unwrap();

        let mut final_state = None;
        while let Some(ev) = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .ok()
            .flatten()
        {
            if let GameEvent::Status(s) = ev {
                if s.run_id == summary.run_id && s.status != GameProcessState::Running {
                    final_state = Some(s);
                    break;
                }
            }
        }

        let finished = final_state.expect("expected exit status event");
        assert_eq!(finished.status, GameProcessState::Crashed { exit_code: 2 });
        assert!(finished
            .recent_logs
            .iter()
            .any(|l| l.contains("crash-line")));
    }

    #[tokio::test]
    async fn stopping_a_running_process_reports_terminated_not_crashed() {
        let tmp = tempdir().unwrap();
        let manager = ProcessManager::new();
        let (tx, mut rx) = mpsc::unbounded_channel();

        let (exe, args) = if cfg!(windows) {
            (
                PathBuf::from("cmd"),
                vec!["/C".into(), "ping -n 30 127.0.0.1 > NUL".into()],
            )
        } else {
            (PathBuf::from("sh"), vec!["-c".into(), "sleep 30".into()])
        };

        let summary = manager
            .spawn(
                "test-stop",
                LaunchCommandSpec {
                    java_executable: exe,
                    working_dir: tmp.path().to_path_buf(),
                    args,
                },
                Some(tx),
            )
            .await
            .unwrap();

        manager.stop(&summary.run_id).await.unwrap();

        let mut final_state = None;
        while let Some(ev) = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .ok()
            .flatten()
        {
            if let GameEvent::Status(s) = ev {
                if s.run_id == summary.run_id && s.status != GameProcessState::Running {
                    final_state = Some(s);
                    break;
                }
            }
        }

        let finished = final_state.expect("expected exit status event after stop");
        assert_eq!(finished.status, GameProcessState::Terminated);
    }
}
