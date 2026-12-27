//! Gateway sessions, which outlive their connection for a while so that a client can resume.
//!
//! One task holds a gateway session at a time: the one that serves its connection or, after a drop,
//! one that keeps recording events. Resuming moves it to the new connection, so no event can be
//! lost or repeated at the switch.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use anyhow::Context;
use murmur_common::events::{Listener, Topic};
use murmur_db::{
    PgPool,
    permissions::{ChannelPermissions, ServerRole},
    servers,
};
use murmur_protocol::GatewayOp;
use tokio::{
    sync::{mpsc, oneshot},
    time::sleep,
};
use uuid::Uuid;

use crate::AppState;

/// `READY` is the first event of a gateway session.
pub const READY_SEQ: u64 = 1;

/// Where the holder of a gateway session sends it, to a connection that resumes it.
type Handover = oneshot::Sender<GatewaySession>;

/// How to reach the holder of every gateway session on this gateway.
#[derive(Default)]
pub struct GatewaySessions {
    holders: Mutex<HashMap<Uuid, Holder>>,
}

struct Holder {
    /// The session that started the gateway session.
    session_id: Uuid,
    handovers: mpsc::Sender<Handover>,
}

impl GatewaySessions {
    /// Makes a new gateway session available to resume until it is dropped.
    pub fn register(
        self: &Arc<Self>,
        id: Uuid,
        session_id: Uuid,
        events: Events,
    ) -> GatewaySession {
        let (sender, handovers) = mpsc::channel(1);
        let holder = Holder {
            session_id,
            handovers: sender,
        };
        self.holders().insert(id, holder);
        GatewaySession {
            events,
            handovers,
            _registration: Registration {
                id,
                sessions: self.clone(),
            },
        }
    }

    /// Returns the session that started this gateway session.
    pub fn started_by(&self, id: Uuid) -> Option<Uuid> {
        self.holders().get(&id).map(|holder| holder.session_id)
    }

    /// Takes a gateway session from its holder, which closes its connection if it still has one.
    /// Returns `None` if the gateway session is gone.
    pub async fn take(&self, id: Uuid) -> Option<GatewaySession> {
        let handovers = self.holders().get(&id)?.handovers.clone();
        let (handover, session) = oneshot::channel();
        handovers.send(handover).await.ok()?;
        session.await.ok()
    }

    fn holders(&self) -> MutexGuard<'_, HashMap<Uuid, Holder>> {
        // Every change is a single call, so a panic elsewhere cannot leave the map half changed.
        self.holders.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One client's state. Dropping it forgets it.
pub struct GatewaySession {
    pub events: Events,
    /// Requests to hand this over. Its holder must listen to them once the client
    /// knows the ID.
    pub handovers: mpsc::Receiver<Handover>,
    _registration: Registration,
}

/// Removes a gateway session from the list once it is dropped.
struct Registration {
    id: Uuid,
    sessions: Arc<GatewaySessions>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.sessions.holders().remove(&self.id);
    }
}

/// Keeps recording events after the connection dropped, until the client resumes or takes too long.
pub async fn keep(state: Arc<AppState>, mut session: GatewaySession) {
    let expired = sleep(state.settings.resume_window);
    tokio::pin!(expired);
    loop {
        tokio::select! {
            () = &mut expired => return,
            Some(handover) = session.handovers.recv() => match handover.send(session) {
                Ok(()) => return,
                // Whoever asked has given up.
                Err(kept) => session = kept,
            },
            recorded = session.events.record_next(&state.db) => if let Err(error) = recorded {
                // Events may be missing now, so the client has to start again.
                tracing::error!("cannot keep a gateway session: {error:#}");
                return;
            }
        }
    }
}

/// The events of one gateway session, numbered in the order its client receives them.
///
/// Dropping the future of any method loses nothing, but after an error events may be missing.
pub struct Events {
    user_id: Uuid,
    listener: Listener,
    /// Taken from the listener, but not recorded yet.
    pending: Option<Arc<GatewayOp>>,
    /// The number of the last recorded event.
    last_seq: u64,
    /// The last recorded events, without those the client confirmed. Gateway sessions share one
    /// copy of each.
    recent: VecDeque<Arc<GatewayOp>>,
    /// How many recent events to keep.
    limit: usize,
}

impl Events {
    /// Starts after `READY`, which is never replayed.
    pub fn new(user_id: Uuid, listener: Listener, limit: usize) -> Self {
        Self {
            user_id,
            listener,
            pending: None,
            last_seq: READY_SEQ,
            recent: VecDeque::new(),
            limit,
        }
    }

    /// Whether every event after this one is still here.
    pub fn can_resume_after(&self, seq: u64) -> bool {
        (self.forgotten()..=self.last_seq).contains(&seq)
    }

    /// Returns the event that follows this one, if it was recorded.
    pub fn after(&self, seq: u64) -> Option<(u64, Arc<GatewayOp>)> {
        let index = seq.checked_sub(self.forgotten())?;
        let op = self.recent.get(usize::try_from(index).ok()?)?;
        Some((seq + 1, op.clone()))
    }

    /// Forgets the events up to this one, because the client has them.
    pub fn confirm(&mut self, seq: u64) {
        while self.forgotten() < seq && self.recent.pop_front().is_some() {}
    }

    /// The number of the last event that is no longer here.
    fn forgotten(&self) -> u64 {
        self.last_seq - self.recent.len() as u64
    }

    /// Waits for an event and records it.
    pub async fn record_next(&mut self, db: &PgPool) -> anyhow::Result<()> {
        self.wait().await?;
        self.record(db).await
    }

    /// Waits until there is an event to [record](Self::record).
    pub async fn wait(&mut self) -> anyhow::Result<()> {
        if self.pending.is_none() {
            let event = self.listener.next().await;
            self.pending = Some(event.context("live events were lost")?);
        }
        Ok(())
    }

    /// Records the event that [`Self::wait`] waited for.
    pub async fn record(&mut self, db: &PgPool) -> anyhow::Result<()> {
        let Some(mut event) = self.pending.clone() else {
            return Ok(());
        };
        // Follow what the user can read now, before the client hears of the change.
        // Messages sent between the commit and now are only in the history.
        match &*event {
            // The user created or joined a server. The database decides which channels to follow,
            // not the event.
            GatewayOp::ServerCreate(server) => {
                let topics = readable_topics(db, self.user_id).await?;
                self.listener.follow(topics).await?;
                // Its channels may have changed after the event was published and before this
                // gateway session followed the server. Read them again, now that no change can be
                // missed. A later event may then repeat a change that this already holds.
                let mut connection = db.acquire().await?;
                let fresh = servers::find_with_channels(&mut connection, server.server.id);
                if let Some(fresh) = fresh.await? {
                    event = Arc::new(GatewayOp::ServerCreate(fresh));
                }
            }
            // Only this channel changes, so only it is checked. Every member of a big server hears
            // of it at once, and reading all their channels again would flood the database.
            GatewayOp::ChannelCreate { channel, .. } => {
                let readable = ChannelPermissions::find(db, channel.id, self.user_id)
                    .await?
                    .is_some_and(ChannelPermissions::can_read_messages);
                if readable {
                    let mut topics = self.listener.topics().clone();
                    topics.insert(Topic::Channel(channel.id));
                    self.listener.follow(topics).await?;
                }
            }
            GatewayOp::ChannelDelete { channel_id, .. } => {
                let mut topics = self.listener.topics().clone();
                if topics.remove(&Topic::Channel(*channel_id)) {
                    self.listener.follow(topics).await?;
                }
            }
            _ => {}
        }
        // Nothing waits from here on, so the event is recorded exactly once.
        self.pending = None;
        if self.recent.len() >= self.limit {
            self.recent.pop_front();
        }
        self.recent.push_back(event);
        self.last_seq += 1;
        Ok(())
    }
}

/// Returns what the user may receive events about: their own, their servers, and the channels they
/// can read.
pub async fn readable_topics(db: &PgPool, user_id: Uuid) -> murmur_db::Result<HashSet<Topic>> {
    let servers = ServerRole::servers_of(db, user_id).await?;
    let channels = ChannelPermissions::readable_channels(db, user_id).await?;
    let mut topics: HashSet<_> = channels.into_iter().map(Topic::Channel).collect();
    topics.extend(servers.into_iter().map(Topic::Server));
    topics.insert(Topic::User(user_id));
    Ok(topics)
}
