//! A synchronous client for elyra's RPC mode (`elyra --mode rpc`).
//!
//! Architecture mirrors [`e-dap`](../../e-dap): spawn the process, one background
//! reader thread turns stdout JSONL into [`AgentEvent`]s on a channel, and
//! commands are written to stdin as JSON lines. The reader loop is factored out
//! as [`pump`] so it can be exercised with an in-memory reader in tests.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result};
use crossbeam_channel::{unbounded, Receiver, Sender};
use serde_json::{json, Value};

use crate::protocol::{parse_event, AgentEvent};

/// How a queued message should be delivered while the agent is streaming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Streaming {
    /// Deliver after the current turn's tool calls, before the next LLM call.
    Steer,
    /// Deliver only once the agent goes idle.
    FollowUp,
}

impl Streaming {
    fn as_str(self) -> &'static str {
        match self {
            Streaming::Steer => "steer",
            Streaming::FollowUp => "followUp",
        }
    }
}

/// A handle to a running elyra RPC process.
pub struct AgentClient {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<ChildStdin>>,
    /// Set when the agent speaks ACP rather than Elyra's RPC.
    acp: Option<Arc<crate::acp::Acp>>,
    closed: Arc<AtomicBool>,
}

/// Start `cmd` in a process group of its own, so that [`AgentClient::shutdown`]
/// reaches what it starts: under `npx` the agent is a child of the child.
fn own_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

impl AgentClient {
    /// Spawn `program args...` in `cwd` with `env` overlaid, and return the
    /// client plus a receiver of decoded events. The caller is responsible for
    /// passing the RPC flags (e.g. `--mode rpc`) and, if the process must be
    /// found on the user's `PATH`, for invoking it through a login shell.
    pub fn spawn(
        program: &str,
        args: &[String],
        cwd: &std::path::Path,
        env: &[(String, String)],
    ) -> Result<(Self, Receiver<AgentEvent>)> {
        let mut cmd = Command::new(program);
        cmd.args(args);
        cmd.current_dir(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        own_group(&mut cmd);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn agent '{program}'"))?;
        let stdout = child.stdout.take().context("agent stdout missing")?;
        let stdin = child.stdin.take().context("agent stdin missing")?;

        let (tx, rx) = unbounded();
        thread::Builder::new()
            .name("e-agent-reader".into())
            .spawn(move || {
                pump(BufReader::new(stdout), &tx);
                // The reader only ends with the process, and a turn it was in
                // the middle of with it. Not installed, it ends here at once.
                let _ = tx.send(AgentEvent::Error {
                    message: "The agent has stopped. If it didn't start at all, check that \
                              it is installed and runs in a terminal."
                        .into(),
                });
            })
            .context("failed to start reader thread")?;

        Ok((
            Self {
                child: Arc::new(Mutex::new(child)),
                stdin: Arc::new(Mutex::new(stdin)),
                acp: None,
                closed: Arc::default(),
            },
            rx,
        ))
    }

    /// Spawn an agent that speaks the Agent Client Protocol (Claude Code's or
    /// Codex's adapter, `gemini --experimental-acp`, …) in `cwd`, and open a
    /// session there. Its events arrive on the receiver as Elyra's would.
    pub fn spawn_acp(
        program: &str,
        args: &[String],
        cwd: &std::path::Path,
        env: &[(String, String)],
    ) -> Result<(Self, Receiver<AgentEvent>)> {
        let mut cmd = Command::new(program);
        cmd.args(args);
        cmd.current_dir(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        own_group(&mut cmd);
        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn agent '{program}'"))?;
        let stdout = child.stdout.take().context("agent stdout missing")?;
        let stdin = Arc::new(Mutex::new(
            child.stdin.take().context("agent stdin missing")?,
        ));
        let (tx, rx) = unbounded();
        let acp = Arc::new(crate::acp::Acp::new(
            stdin.clone() as Arc<Mutex<dyn Write + Send>>,
            tx,
            cwd.to_string_lossy().into_owned(),
        ));
        let reader = acp.clone();
        thread::Builder::new()
            .name("e-agent-acp-reader".into())
            .spawn(move || crate::acp::pump(BufReader::new(stdout), &reader))
            .context("failed to start reader thread")?;
        acp.start();
        Ok((
            Self {
                child: Arc::new(Mutex::new(child)),
                stdin,
                acp: Some(acp),
                closed: Arc::default(),
            },
            rx,
        ))
    }

    /// Whether this agent speaks ACP (and so has no Elyra-only commands:
    /// models, thinking levels, compaction on request, steering).
    pub fn is_acp(&self) -> bool {
        self.acp.is_some()
    }

    /// Set one of an ACP agent's session options (its model, its mode) to
    /// `value`. Elyra's are set by their own commands.
    pub fn set_option(&self, id: &str, value: &str) {
        if let Some(acp) = &self.acp {
            acp.set_option(id, value);
        }
    }

    /// Answer the agent's permission request `request_id` with `choice`.
    pub fn answer_permission(&self, request_id: &str, choice: &str) {
        if let Some(acp) = &self.acp {
            acp.answer(request_id, choice);
        }
    }

    /// Send a user prompt. If the agent is already streaming, pass `streaming` to
    /// steer / follow-up rather than being rejected.
    pub fn prompt(&self, message: &str, streaming: Option<Streaming>) -> Result<()> {
        // ACP has no steering: a prompt sent while the agent works waits.
        if let Some(acp) = &self.acp {
            acp.prompt(message);
            return Ok(());
        }
        let mut cmd = json!({ "type": "prompt", "message": message });
        if let Some(s) = streaming {
            cmd["streamingBehavior"] = Value::String(s.as_str().to_string());
        }
        self.send(&cmd)
    }

    /// Queue a steering message while the agent runs.
    pub fn steer(&self, message: &str) -> Result<()> {
        if let Some(acp) = &self.acp {
            acp.prompt(message);
            return Ok(());
        }
        self.send(&json!({ "type": "steer", "message": message }))
    }

    /// Queue a follow-up message, delivered when the agent goes idle.
    pub fn follow_up(&self, message: &str) -> Result<()> {
        if let Some(acp) = &self.acp {
            acp.prompt(message);
            return Ok(());
        }
        self.send(&json!({ "type": "follow_up", "message": message }))
    }

    /// Abort the current operation.
    pub fn abort(&self) -> Result<()> {
        if let Some(acp) = &self.acp {
            acp.cancel();
            return Ok(());
        }
        self.send(&json!({ "type": "abort" }))
    }

    /// Start a fresh session.
    pub fn new_session(&self) -> Result<()> {
        if let Some(acp) = &self.acp {
            acp.new_session();
            return Ok(());
        }
        self.send(&json!({ "type": "new_session" }))
    }

    /// Switch model. The `set_model` response carries the full model object.
    pub fn set_model(&self, provider: &str, model_id: &str) -> Result<()> {
        self.send(&json!({ "type": "set_model", "provider": provider, "modelId": model_id }))
    }

    /// Set the thinking level (`off`, `minimal`, `low`, `medium`, `high`, `xhigh`).
    pub fn set_thinking_level(&self, level: &str) -> Result<()> {
        self.send(&json!({ "type": "set_thinking_level", "level": level }))
    }

    /// Ask for every model the agent can use; answered by a `response` whose
    /// data holds `models`.
    pub fn get_available_models(&self) -> Result<()> {
        self.send(&json!({ "type": "get_available_models" }))
    }

    /// Ask for the session state (current model, thinking level, session file).
    pub fn get_state(&self) -> Result<()> {
        self.send(&json!({ "type": "get_state" }))
    }

    /// Ask for the session's numbers: how full the context window is, and
    /// what the session has cost.
    pub fn get_session_stats(&self) -> Result<()> {
        self.send(&json!({ "type": "get_session_stats" }))
    }

    /// Ask for the conversation so far — how a resumed session is redrawn.
    pub fn get_messages(&self) -> Result<()> {
        self.send(&json!({ "type": "get_messages" }))
    }

    /// Compact the context now.
    pub fn compact(&self) -> Result<()> {
        self.send(&json!({ "type": "compact" }))
    }

    /// Serialize a command and write it as one `\n`-terminated line to stdin.
    /// For an ACP agent, an Elyra command (models, state, compaction) has no
    /// counterpart and is dropped.
    fn send(&self, cmd: &Value) -> Result<()> {
        if self.acp.is_some() {
            return Ok(());
        }
        let mut line = serde_json::to_string(cmd)?;
        line.push('\n');
        let mut stdin = self.stdin.lock().expect("agent stdin poisoned");
        stdin.write_all(line.as_bytes())?;
        stdin.flush()?;
        Ok(())
    }

    /// True from [`shutdown`](Self::shutdown) on: what the agent said last, its
    /// end among it, is then no longer for anyone.
    pub fn closed(&self) -> Arc<AtomicBool> {
        self.closed.clone()
    }

    /// Terminate the process and what it started (best-effort).
    pub fn shutdown(&self) {
        let again = self.closed.swap(true, Ordering::SeqCst);
        if let Ok(mut child) = self.child.lock() {
            // Once only: the number may be another group's after the wait.
            #[cfg(unix)]
            if !again {
                // SAFETY: a plain system call; the group is the child's own.
                unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
            }
            let _ = again;
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for AgentClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Read `\n`-delimited JSONL from `reader`, decode each line, and forward the
/// resulting [`AgentEvent`]s on `tx`. Returns when the stream ends (process exit)
/// or the receiver is gone. Strict LF framing: we split on `\n` only and strip a
/// trailing `\r`, matching elyra's RPC framing rules.
pub fn pump<R: BufRead>(mut reader: R, tx: &Sender<AgentEvent>) {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break, // EOF
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                if let Some(ev) = parse_event(&line) {
                    if tx.send(ev).is_err() {
                        break; // receiver dropped
                    }
                }
            }
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[cfg(unix)]
    #[test]
    fn an_agent_that_is_not_there_says_so() {
        let args = ["-c".to_string(), "exit 127".to_string()];
        let (_client, rx) =
            AgentClient::spawn("/bin/sh", &args, std::path::Path::new("/"), &[]).unwrap();
        let last = rx.recv_timeout(std::time::Duration::from_secs(5));
        assert!(matches!(last, Ok(AgentEvent::Error { .. })), "{last:?}");
    }

    /// As with `npx`, the agent is a child of what was started, holding the
    /// pipes; the events end when it does.
    #[cfg(unix)]
    #[test]
    fn shutting_down_reaches_the_agent_under_its_launcher() {
        let args = ["-c".to_string(), "sleep 30; true".to_string()];
        for acp in [false, true] {
            let spawn = if acp {
                AgentClient::spawn_acp
            } else {
                AgentClient::spawn
            };
            let (client, rx) = spawn("/bin/sh", &args, std::path::Path::new("/"), &[]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
            client.shutdown();
            assert!(client.closed().load(Ordering::SeqCst));
            let end = rx.recv_timeout(std::time::Duration::from_secs(5));
            assert!(matches!(end, Ok(AgentEvent::Error { .. })), "{end:?}");
        }
    }

    #[test]
    fn pump_decodes_jsonl_stream() {
        let data = concat!(
            "{\"type\":\"session\",\"id\":\"s1\",\"cwd\":\"/w\"}\n",
            "{\"type\":\"agent_start\"}\n",
            "{\"type\":\"message_update\",\"message\":{},\"assistantMessageEvent\":{\"type\":\"text_delta\",\"delta\":\"hi\"}}\n",
            "{\"type\":\"agent_end\"}\n",
        );
        let (tx, rx) = unbounded();
        pump(Cursor::new(data), &tx);
        drop(tx);
        let got: Vec<_> = rx.iter().collect();
        assert_eq!(got.len(), 4);
        assert_eq!(
            got[0],
            AgentEvent::Session {
                id: "s1".into(),
                cwd: "/w".into()
            }
        );
        assert_eq!(got[2], AgentEvent::TextDelta { delta: "hi".into() });
        assert_eq!(got[3], AgentEvent::AgentEnd);
    }

    #[test]
    fn pump_ignores_blank_and_noise_lines() {
        let data = "\n{\"type\":\"agent_start\"}\nnot json\n\n{\"type\":\"agent_end\"}\n";
        let (tx, rx) = unbounded();
        pump(Cursor::new(data), &tx);
        drop(tx);
        let got: Vec<_> = rx.iter().collect();
        assert_eq!(got, vec![AgentEvent::AgentStart, AgentEvent::AgentEnd]);
    }

    #[test]
    fn pump_handles_crlf_framing() {
        let data = "{\"type\":\"agent_start\"}\r\n{\"type\":\"agent_end\"}\r\n";
        let (tx, rx) = unbounded();
        pump(Cursor::new(data), &tx);
        drop(tx);
        let got: Vec<_> = rx.iter().collect();
        assert_eq!(got, vec![AgentEvent::AgentStart, AgentEvent::AgentEnd]);
    }
}
