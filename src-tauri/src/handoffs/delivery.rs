//! Delivery of hand-offs (ADR 0022): after a task or a reply is committed, the agent it is for is nudged, in its session, with a
//! fixed sentence that names the hand-off. The task and the reply stay in the store; the agent reads them with a tool call.
//!
//! One thread does it all, so the order is plain. A session takes a message only when it is idle (ADR 0017), so a nudge waits for
//! the session's turn to end; nudges to one agent that are waiting together go as one message. A target that has no session is
//! started; a suspended one is resumed. A hand-off fails, with the reason, when its target cannot be started, when its session ends
//! or breaks while the hand-off is delivered, or when the turn it was delivered in ends with no reply; its sender is nudged about that
//! too. This module does not import `supervisor` but for the event and state types it reads, and the supervisor is reached through
//! `DeliveryHost`, which the app implements.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use super::tools::{Notifier, Roster};
use super::{Handoff, HandoffStore, Status, MAX_REASON};
use crate::supervisor::protocol::{Event, EventKind, SessionState};

/// Who a nudge says it is from, in the session's log.
pub const FROM: &str = "dream-command";
/// How many times a message that was refused after the session said it was idle is tried again before the hand-off fails.
const MAX_SEND_TRIES: u32 = 5;
const TICK: Duration = Duration::from_millis(100);

/// What delivery needs of the app's supervisor.
pub trait DeliveryHost: Send + Sync {
    /// The session of `agent` that is not ended, and its state.
    fn session_of(&self, agent: &str) -> Option<(String, SessionState)>;
    /// The agent a session is, if it is one.
    fn agent_of(&self, session: &str) -> Option<String>;
    /// Starts a session as `agent`; its name, or why not.
    fn start(&self, agent: &str) -> Result<String, String>;
    fn resume(&self, session: &str) -> Result<(), String>;
    fn send(&self, session: &str, text: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Task,
    Replied,
    Failed,
}

struct Nudge {
    handoff: String,
    kind: Kind,
    /// The agent the nudge is for.
    to: String,
    tries: u32,
}

/// Queues the nudges and does them from a thread of its own, once `attach`ed to the supervisor.
pub struct Delivery {
    queue: Mutex<Sender<Nudge>>,
    inbox: Mutex<Option<Receiver<Nudge>>>,
    store: Arc<Mutex<HandoffStore>>,
    roster: Arc<dyn Roster>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Delivery {
    pub fn new(store: Arc<Mutex<HandoffStore>>, roster: Arc<dyn Roster>) -> Arc<Delivery> {
        let (tx, rx) = channel();
        Arc::new(Delivery { queue: Mutex::new(tx), inbox: Mutex::new(Some(rx)), store, roster, stop: Arc::new(AtomicBool::new(false)), thread: Mutex::new(None) })
    }

    fn push(&self, handoff: &Handoff, kind: Kind, to: &str) {
        let tx = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let _ = tx.send(Nudge { handoff: handoff.id.clone(), kind, to: to.to_string(), tries: 0 });
    }

    /// Starts delivering: nudges are done against `host`, and `events` (the supervisor's, from now on) say when a turn ends or a
    /// session breaks. Once. The thread ends when the host is gone, or on `stop`.
    pub fn attach(&self, host: Weak<dyn DeliveryHost>, events: Receiver<Event>) {
        let Some(inbox) = self.inbox.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        let worker = Worker { inbox, events, host, store: self.store.clone(), roster: self.roster.clone(), requeue: self.queue.lock().unwrap_or_else(|e| e.into_inner()).clone(), pending: Vec::new() };
        let stop = self.stop.clone();
        let spawned = std::thread::Builder::new().name("handoff-delivery".to_string()).spawn(move || worker.run(&stop));
        *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = spawned.ok();
    }

    /// The owner stops an open hand-off. Its target is not told (a task that was never said is dropped when the thread reaches it);
    /// its sender is, as for any failure.
    pub fn cancel(&self, id: &str) -> Result<Handoff, super::HandoffError> {
        let cancelled = self.store.lock().unwrap_or_else(|e| e.into_inner()).cancel(id)?;
        self.push(&cancelled, Kind::Failed, &cancelled.sender_id);
        Ok(cancelled)
    }

    /// The owner puts a failed hand-off to its target again: it is `sent` once more and the target is nudged as for a new task.
    pub fn retry(&self, id: &str) -> Result<Handoff, super::HandoffError> {
        let retried = self.store.lock().unwrap_or_else(|e| e.into_inner()).retry(id)?;
        self.push(&retried, Kind::Task, &retried.target_id);
        Ok(retried)
    }

    /// Whether the thread is there and has not ended.
    pub fn running(&self) -> bool {
        self.thread.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Ends the thread, and returns when it has ended.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = thread.join();
        }
    }
}

impl Notifier for Delivery {
    fn handoff_sent(&self, handoff: &Handoff) {
        self.push(handoff, Kind::Task, &handoff.target_id);
    }

    fn handoff_replied(&self, handoff: &Handoff) {
        self.push(handoff, Kind::Replied, &handoff.sender_id);
    }
}

/// `text` cut to at most `max` bytes, on a character boundary.
fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

struct Worker {
    inbox: Receiver<Nudge>,
    events: Receiver<Event>,
    host: Weak<dyn DeliveryHost>,
    store: Arc<Mutex<HandoffStore>>,
    roster: Arc<dyn Roster>,
    /// To nudge a sender that a hand-off failed.
    requeue: Sender<Nudge>,
    pending: Vec<Nudge>,
}

impl Worker {
    fn run(mut self, stop: &AtomicBool) {
        self.resume_unfinished();
        while !stop.load(Ordering::SeqCst) {
            let Some(host) = self.host.upgrade() else { return };
            match self.inbox.recv_timeout(TICK) {
                Ok(nudge) => self.pending.push(nudge),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(nudge) = self.inbox.try_recv() {
                self.pending.push(nudge);
            }
            self.drain_events(&*host);
            self.deliver(&*host);
        }
    }

    /// What the last run of the app left open. A task that was only written is put to its agent now. One that was delivered had a
    /// session that is gone with the app, and no answer will come: it fails, with that reason, and its sender is told.
    fn resume_unfinished(&mut self) {
        let open = self.lock().open_all().unwrap_or_default();
        for h in open {
            match h.status {
                Status::Sent => self.pending.push(Nudge { handoff: h.id, kind: Kind::Task, to: h.target_id, tries: 0 }),
                Status::Delivered => self.fail(&h.id, "the app was closed before the agent answered"),
                _ => {}
            }
        }
    }

    fn drain_events(&mut self, host: &dyn DeliveryHost) {
        while let Ok(event) = self.events.try_recv() {
            self.on_event(host, &event);
        }
        // a hand-off that failed has a nudge for its sender waiting in the inbox
        while let Ok(nudge) = self.inbox.try_recv() {
            self.pending.push(nudge);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HandoffStore> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn name_of(&self, agent: &str) -> String {
        self.roster.get(agent).map(|a| a.name).unwrap_or_else(|| format!("an agent that no longer exists ({agent})"))
    }

    /// A hand-off that cannot be done: it fails with the reason, and its sender is told.
    fn fail(&self, id: &str, reason: &str) {
        // a reason longer than the store takes (a failed turn's own text, clipped by the CLI side to 1000 bytes, and then wrapped in
        // a sentence) is clipped here: a hand-off must not stay open because its reason was refused
        let failed = self.lock().fail(id, &clip(reason, MAX_REASON));
        if let Ok(h) = failed {
            let _ = self.requeue.send(Nudge { handoff: h.id.clone(), kind: Kind::Failed, to: h.sender_id.clone(), tries: 0 });
        }
    }

    /// The hand-offs delivered to `agent` that it has not answered fail, for `why`.
    fn fail_delivered_to(&self, agent: &str, why: &str) {
        let open = self.lock().open_for(agent).unwrap_or_default();
        for h in open.into_iter().filter(|h| h.status == Status::Delivered) {
            self.fail(&h.id, why);
        }
    }

    fn on_event(&mut self, host: &dyn DeliveryHost, event: &Event) {
        let why = match &event.kind {
            EventKind::TurnEnded { ok: true, .. } => "the agent ended its turn without answering".to_string(),
            EventKind::TurnEnded { ok: false, reason } => format!("the agent's turn failed without an answer ({})", reason.as_deref().unwrap_or("no reason given")),
            EventKind::BackendFailed { reason } => format!("the agent's session broke before it answered ({reason})"),
            EventKind::SessionEnded { reason } => format!("the agent's session ended before it answered ({reason})"),
            _ => return,
        };
        if let Some(agent) = host.agent_of(&event.session_id) {
            self.fail_delivered_to(&agent, &why);
        }
    }

    /// The sentence that names a hand-off to the agent it is for. Never the task or the reply.
    fn sentence(&self, nudge: &Nudge) -> Option<String> {
        let h = self.lock().get(&nudge.handoff).ok().flatten()?;
        // a task that was answered or failed while it waited (the target answers a hand-off still `sent`) is not put to the agent
        if nudge.kind == Kind::Task && !h.status.is_open() {
            return None;
        }
        Some(match nudge.kind {
            Kind::Task => format!(
                "Hand-off {id} from {from:?} is waiting for you. Call read_handoff with the id \"{id}\" to read it, do it, and answer with reply and the same id.",
                id = h.id,
                from = self.name_of(&h.sender_id)
            ),
            Kind::Replied => format!("Hand-off {id} to {to:?} was answered. Call read_handoff with the id \"{id}\" to read the reply.", id = h.id, to = self.name_of(&h.target_id)),
            Kind::Failed => format!(
                "Hand-off {id} to {to:?} failed. Call read_handoff with the id \"{id}\" to see why.",
                id = h.id,
                to = self.name_of(&h.target_id)
            ),
        })
    }

    /// Tries every waiting nudge once, agent by agent.
    fn deliver(&mut self, host: &dyn DeliveryHost) {
        let mut agents: Vec<String> = Vec::new();
        for n in &self.pending {
            if !agents.contains(&n.to) {
                agents.push(n.to.clone());
            }
        }
        for agent in agents {
            let mine = self.pending.iter().any(|n| n.to == agent && n.kind == Kind::Task);
            match host.session_of(&agent) {
                None => {
                    if mine {
                        match host.start(&agent) {
                            // the next pass finds the session and says it
                            Ok(_) => continue,
                            Err(why) => {
                                self.give_up(&agent, &format!("the agent's session could not be started: {why}"));
                                continue;
                            }
                        }
                    }
                    // a reply to a sender that has no session is not worth starting one for: it is in the store, and check_replies lists it
                    self.pending.retain(|n| n.to != agent);
                }
                Some((session, SessionState::Suspended)) => {
                    if let Err(why) = host.resume(&session) {
                        self.give_up(&agent, &format!("the agent's session could not be resumed: {why}"));
                    }
                }
                Some((session, SessionState::Idle)) => {
                    // The session is idle because its turn ended, and the event that said so is already here: it is read before anything
                    // is delivered in this idle, so it cannot be taken for the end of the turn this nudge begins.
                    self.drain_events(host);
                    self.say(host, &agent, &session);
                }
                // running, or waiting for the owner's answer to an approval: the turn has to end first
                Some(_) => {}
            }
        }
    }

    /// Every nudge waiting for `agent` goes in one message.
    fn say(&mut self, host: &dyn DeliveryHost, agent: &str, session: &str) {
        let (mut mine, others): (Vec<Nudge>, Vec<Nudge>) = std::mem::take(&mut self.pending).into_iter().partition(|n| n.to == agent);
        self.pending = others;
        // one sentence for one hand-off, however many times it was queued (a hand-off found at the start that was also queued by a call)
        let mut seen: Vec<(String, Kind)> = Vec::new();
        mine.retain(|n| {
            let key = (n.handoff.clone(), n.kind);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        });
        let lines: Vec<String> = mine.iter().filter_map(|n| self.sentence(n)).collect();
        // what was written down is the order the agent reads them in: the oldest first
        if lines.is_empty() {
            return;
        }
        match host.send(session, &lines.join("\n")) {
            // Delivered means the session took the message, so it is written down only now. A target that is quick may answer before
            // this thread has written it: a reply to a hand-off still `sent` is allowed, and the note that follows is then refused and
            // changes nothing. An event that ends the turn is read by this thread after this returns, so it cannot come first.
            Ok(()) => {
                for n in mine.iter().filter(|n| n.kind == Kind::Task) {
                    let _ = self.lock().mark_delivered(&n.handoff);
                }
            }
            Err(why) => {
                for n in mine.drain(..) {
                    if n.tries + 1 >= MAX_SEND_TRIES {
                        if n.kind == Kind::Task {
                            self.fail(&n.handoff, &format!("the agent's session would not take the message ({why})"));
                        }
                    } else {
                        self.pending.push(Nudge { tries: n.tries + 1, ..n });
                    }
                }
            }
        }
    }

    /// The nudges for `agent` cannot be done: its tasks fail with `why`, and its other nudges are dropped.
    fn give_up(&mut self, agent: &str, why: &str) {
        let (mine, others): (Vec<Nudge>, Vec<Nudge>) = std::mem::take(&mut self.pending).into_iter().partition(|n| n.to == agent);
        self.pending = others;
        for n in mine.into_iter().filter(|n| n.kind == Kind::Task) {
            self.fail(&n.handoff, why);
        }
    }
}
