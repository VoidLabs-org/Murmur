//! Gateway sessions, which outlive their connection for a while so that a client can resume.
//!
//! One task holds a gateway session at a time: the one that serves its connection or, after a drop,
//! one that keeps recording events. Resuming moves it to the new connection, so no event can be
//! lost or repeated at the switch.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use murmur_common::events::{Event, EventsLost, Listener, Topic};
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

use crate::{AppState, Settings};

/// `READY` is the first event of a gateway session.
pub const READY_SEQ: u64 = 1;

/// Where the holder of a gateway session sends it, to a connection that resumes it.
type Handover = oneshot::Sender<GatewaySession>;

/// How to reach the holder of every gateway session on this gateway.
#[derive(Default)]
pub struct GatewaySessions {
    lists: Mutex<Lists>,
}

#[derive(Default)]
struct Lists {
    holders: HashMap<Uuid, Holder>,
    /// The gateway sessions of each user that have no connection, the first to drop first.
    kept: HashMap<Uuid, VecDeque<Uuid>>,
}

impl Lists {
    fn stop_keeping(&mut self, user_id: Uuid, id: Uuid) {
        if let Some(kept) = self.kept.get_mut(&user_id) {
            kept.retain(|other| *other != id);
            if kept.is_empty() {
                self.kept.remove(&user_id);
            }
        }
    }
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
        self.lists().holders.insert(id, holder);
        let user_id = events.user_id;
        GatewaySession {
            events,
            handovers,
            registration: Registration {
                id,
                user_id,
                sessions: self.clone(),
            },
        }
    }

    /// Returns the session that started this gateway session.
    pub fn started_by(&self, id: Uuid) -> Option<Uuid> {
        self.lists()
            .holders
            .get(&id)
            .map(|holder| holder.session_id)
    }

    /// Takes a gateway session from its holder, which closes its connection if it still has one.
    /// Returns `None` if the gateway session is gone.
    pub async fn take(&self, id: Uuid) -> Option<GatewaySession> {
        let handovers = self.lists().holders.get(&id)?.handovers.clone();
        let (handover, session) = oneshot::channel();
        handovers.send(handover).await.ok()?;
        let session = session.await.ok()?;
        self.lists().stop_keeping(session.registration.user_id, id);
        Some(session)
    }

    fn lists(&self) -> MutexGuard<'_, Lists> {
        // Nothing that holds the lock can panic halfway through a change.
        self.lists.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One client's state. Dropping it forgets it.
pub struct GatewaySession {
    pub events: Events,
    /// Requests to hand this over. Its holder must listen to them once the client
    /// knows the ID.
    pub handovers: mpsc::Receiver<Handover>,
    registration: Registration,
}

/// Removes a gateway session from the lists once it is dropped.
struct Registration {
    id: Uuid,
    user_id: Uuid,
    sessions: Arc<GatewaySessions>,
}

impl Registration {
    /// Counts this as kept without a connection. Beyond the limit, the one of this user that dropped
    /// first is forgotten: nobody can reach its holder any more, which ends it.
    fn keep(&self, limit: usize) {
        let mut lists = self.sessions.lists();
        let kept = lists.kept.entry(self.user_id).or_default();
        kept.push_back(self.id);
        if kept.len() > limit
            && let Some(oldest) = kept.pop_front()
        {
            lists.holders.remove(&oldest);
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let mut lists = self.sessions.lists();
        lists.holders.remove(&self.id);
        lists.stop_keeping(self.user_id, self.id);
    }
}

/// Keeps recording events after the connection dropped, until the client resumes or takes too long,
/// or too many others of its user dropped later.
pub async fn keep(state: Arc<AppState>, mut session: GatewaySession) {
    session
        .registration
        .keep(state.settings.kept_sessions_per_user);
    let expired = sleep(state.settings.resume_window);
    tokio::pin!(expired);
    loop {
        tokio::select! {
            () = &mut expired => return,
            handover = session.handovers.recv() => {
                // `None` means that it was forgotten.
                let Some(handover) = handover else { return };
                match handover.send(session) {
                    Ok(()) => return,
                    // Whoever asked has given up.
                    Err(kept) => session = kept,
                }
            }
            recorded = session.events.record_next(&state.db) => if let Err(error) = recorded {
                // Events may be missing now, so the client has to start again.
                if !error.is::<EventsLost>() {
                    tracing::error!("cannot keep a gateway session: {error:#}");
                }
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
    pending: Option<Event>,
    /// The number of the last recorded event.
    last_seq: u64,
    /// The last recorded events, without those the client confirmed. Gateway sessions share one
    /// copy of each. `None` is one that the user may no longer see.
    recent: VecDeque<Option<Event>>,
    /// How many recent events to keep.
    limit: usize,
    /// How many new events may wait while the client does not take in a frame.
    max_waiting: usize,
    /// How many of the waiting events do not count towards that, because the client is not to blame
    /// that they had to wait.
    excused: usize,
}

impl Events {
    /// Starts after `READY`, which is never replayed.
    pub fn new(user_id: Uuid, listener: Listener, settings: &Settings) -> Self {
        Self {
            user_id,
            listener,
            pending: None,
            last_seq: READY_SEQ,
            recent: VecDeque::new(),
            limit: settings.resume_events,
            max_waiting: settings.max_waiting_events,
            excused: 0,
        }
    }

    /// Whether every event after this one is still here.
    pub fn can_resume_after(&self, seq: u64) -> bool {
        (self.forgotten()..=self.last_seq).contains(&seq)
    }

    /// Returns the next event after this one that the user may see, if it was recorded.
    pub fn after(&self, seq: u64) -> Option<(u64, Arc<GatewayOp>)> {
        let known = usize::try_from(seq.checked_sub(self.forgotten())?).ok()?;
        (seq + 1..)
            .zip(self.recent.iter().skip(known))
            .find_map(|(seq, event)| Some((seq, event.as_ref()?.op.clone())))
    }

    /// Leaves out every event so far about something the user can no longer read, and stops
    /// following it. Call it before a replay, because access was checked when events were recorded.
    pub async fn check_access(&mut self, db: &PgPool) -> anyhow::Result<()> {
        // Every event here was recorded before this is read, so nothing that the user gained later
        // is left out.
        let readable = readable_topics(db, self.user_id).await?;
        let lost = |event: &mut Event| !readable.contains(&event.topic);
        self.pending.take_if(lost);
        for event in &mut self.recent {
            event.take_if(lost);
        }
        let followed = self.listener.topics();
        if !followed.is_subset(&readable) {
            // Those that still wait in the listener are then left out too.
            let topics = followed.intersection(&readable).copied().collect();
            self.listener.follow(topics).await?;
        }
        Ok(())
    }

    /// Forgets the events up to this one, because the client has them.
    pub fn confirm(&mut self, seq: u64) {
        while self.forgotten() < seq && self.recent.pop_front().is_some() {}
    }

    /// The number of the last event that is no longer here.
    fn forgotten(&self) -> u64 {
        self.last_seq - self.recent.len() as u64
    }

    /// Waits until too many new events are waiting to be recorded.
    pub async fn wait_until_too_many(&self) {
        self.listener.reached(self.max_waiting + self.excused).await;
    }

    /// Does not count the events that are waiting now. Call it when a connection starts to serve
    /// its client, which could not receive them before.
    pub fn excuse_waiting(&mut self) {
        self.excused = self.listener.waiting();
    }

    /// Makes room for the events that are waiting now on top of the usual limit. Otherwise a client
    /// that is disconnected because of them during a replay could no longer resume it.
    pub fn make_room_for_waiting(&mut self, usual_limit: usize) {
        self.limit = usual_limit + self.listener.waiting();
    }

    /// Waits for an event and records it.
    pub async fn record_next(&mut self, db: &PgPool) -> anyhow::Result<()> {
        self.wait().await?;
        self.record(db).await
    }

    /// Waits until there is an event to [record](Self::record).
    pub async fn wait(&mut self) -> Result<(), EventsLost> {
        if self.pending.is_none() {
            self.pending = Some(self.listener.next().await?);
            self.excused = self.excused.saturating_sub(1);
        }
        Ok(())
    }

    /// Records the event that [`Self::wait`] waited for.
    pub async fn record(&mut self, db: &PgPool) -> anyhow::Result<()> {
        let Some(mut event) = self.pending.clone() else {
            return Ok(());
        };
        let waiting = self.listener.waiting();
        // Follow what the user can read now, before the client hears of the change.
        // Messages sent between the commit and now are only in the history.
        match &*event.op {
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
                    event.op = Arc::new(GatewayOp::ServerCreate(fresh));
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
        self.recent.push_back(Some(event));
        self.last_seq += 1;
        // These came while the gateway was busy with this one.
        self.excused += self.listener.waiting().saturating_sub(waiting);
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
