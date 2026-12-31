use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt::{self, Display, Formatter},
    future::pending,
    sync::Arc,
    time::Duration,
};

use anyhow::anyhow;
use futures_util::StreamExt;
use murmur_protocol::GatewayOp;
use redis::{
    Msg, Value,
    aio::{PubSubSink, PubSubStream},
};
use tokio::{
    sync::{
        Notify,
        mpsc::{self, error::TryRecvError},
        oneshot,
    },
    time::{MissedTickBehavior, interval},
};
use uuid::Uuid;

use super::Topic;
use crate::{
    config::RedisSettings,
    redis_connection::{client, in_time},
};

/// How long Redis may take to answer before the connection counts as lost. It is longer than for a
/// request, because losing this connection disconnects every client of the gateway.
const ANSWER_LIMIT: Duration = Duration::from_secs(3);

/// How many waiting commands are carried out together.
const MAX_BATCH: usize = 1024;

/// Receives events from Redis for everyone on this gateway.
///
/// One task holds one Redis connection. It subscribes to a topic when the first listener follows
/// it and unsubscribes when the last one stops, however many there are in between.
pub struct Subscriber {
    commands: mpsc::UnboundedSender<Command>,
}

impl Subscriber {
    /// Starts the task, so call it inside a Tokio runtime. It connects on first use, and stops once
    /// this and every listener are dropped. It checks every `check_interval` that Redis still answers.
    pub fn new(settings: &RedisSettings, check_interval: Duration) -> anyhow::Result<Self> {
        let (commands, receiver) = mpsc::unbounded_channel();
        let task = SubscriberTask {
            commands: receiver,
            client: client(settings)?,
            key_prefix: settings.key_prefix.clone(),
            connection: None,
            failing: false,
            listeners: HashMap::new(),
            followers: HashMap::new(),
        };
        tokio::spawn(task.run(check_interval));
        Ok(Self { commands })
    }

    /// Returns a listener that follows nothing yet.
    pub fn listen(&self) -> Listener {
        let id = Uuid::now_v7();
        // Has no limit of its own, so that no event is lost and nobody else has to wait. Whoever
        // cannot empty it in time watches it with `Listener::reached`.
        let (sender, events) = mpsc::unbounded_channel();
        let arrived = Arc::new(Notify::new());
        // The task outlives this subscriber, so sending a command cannot fail.
        let _ = self.commands.send(Command::Listen {
            id,
            events: sender,
            arrived: arrived.clone(),
        });
        Listener {
            id,
            topics: HashSet::new(),
            events,
            arrived,
            commands: self.commands.clone(),
        }
    }
}

/// The connection to Redis failed, so live events may be missing.
///
/// The [`Subscriber`] logs this once for everyone, so whoever gets this need not log it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventsLost;

impl Display for EventsLost {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("live events were lost")
    }
}

impl Error for EventsLost {}

/// Receives the events of the topics it follows, in the order Redis delivered them.
pub struct Listener {
    id: Uuid,
    topics: HashSet<Topic>,
    events: mpsc::UnboundedReceiver<Event>,
    /// Told about every new event.
    arrived: Arc<Notify>,
    commands: mpsc::UnboundedSender<Command>,
}

impl Listener {
    /// Follows exactly these topics from now on. Once this returns, no event of theirs is missed,
    /// and none of any other topic is returned.
    ///
    /// After an error the listener is of no more use.
    pub async fn follow(&mut self, topics: HashSet<Topic>) -> Result<(), EventsLost> {
        let (done, answer) = oneshot::channel();
        let _ = self.commands.send(Command::Follow {
            id: self.id,
            topics: topics.clone(),
            done,
        });
        answer.await.map_err(|_| EventsLost)?;
        self.topics = topics;
        Ok(())
    }

    /// The topics it follows.
    pub fn topics(&self) -> &HashSet<Topic> {
        &self.topics
    }

    /// Waits for the next event. Dropping the future loses nothing.
    pub async fn next(&mut self) -> Result<Event, EventsLost> {
        loop {
            let event = self.events.recv().await.ok_or(EventsLost)?;
            // Events of a topic that is no longer followed can still be waiting.
            if self.topics.contains(&event.topic) {
                return Ok(event);
            }
        }
    }

    /// Returns the next event if one is waiting.
    pub fn try_next(&mut self) -> Result<Option<Event>, EventsLost> {
        loop {
            match self.events.try_recv() {
                Ok(event) if self.topics.contains(&event.topic) => return Ok(Some(event)),
                // Of a topic that is no longer followed.
                Ok(_) => {}
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err(EventsLost),
            }
        }
    }

    /// How many events are waiting.
    pub fn waiting(&self) -> usize {
        self.events.len()
    }

    /// Waits until at least this many events are waiting.
    pub async fn reached(&self, count: usize) {
        while self.waiting() < count {
            // An event that arrives before this line ends the wait at once.
            self.arrived.notified().await;
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Leave { id: self.id });
    }
}

/// An event and what it is about.
#[derive(Clone)]
pub struct Event {
    pub topic: Topic,
    /// Every listener shares one copy.
    pub op: Arc<GatewayOp>,
}

enum Command {
    Listen {
        id: Uuid,
        events: mpsc::UnboundedSender<Event>,
        arrived: Arc<Notify>,
    },
    Follow {
        id: Uuid,
        topics: HashSet<Topic>,
        /// Dropped if it fails.
        done: oneshot::Sender<()>,
    },
    Leave {
        id: Uuid,
    },
}

/// The task behind a [`Subscriber`]. It does one thing at a time, so subscribing and unsubscribing
/// can never overtake each other.
struct SubscriberTask {
    commands: mpsc::UnboundedReceiver<Command>,
    client: redis::Client,
    key_prefix: String,
    /// Empty until the first listener follows something or after a failure.
    connection: Option<Connection>,
    /// Whether the last attempt to reach Redis failed. Only the first failure in a row is logged.
    failing: bool,
    listeners: HashMap<Uuid, ListenerEntry>,
    /// Who follows each topic. A topic that nobody follows is not in here.
    followers: HashMap<Topic, HashSet<Uuid>>,
}

struct Connection {
    sink: PubSubSink,
    messages: PubSubStream,
    subscribed: HashSet<Topic>,
}

/// What the task knows about one [`Listener`].
struct ListenerEntry {
    events: mpsc::UnboundedSender<Event>,
    arrived: Arc<Notify>,
    topics: HashSet<Topic>,
}

impl SubscriberTask {
    async fn run(mut self, check_interval: Duration) {
        let mut checks = interval(check_interval);
        checks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut batch = Vec::new();
        loop {
            tokio::select! {
                count = self.commands.recv_many(&mut batch, MAX_BATCH) => {
                    if count == 0 {
                        return;
                    }
                    self.handle(batch.drain(..)).await;
                }
                message = next_message(&mut self.connection) => match message {
                    Some(message) => self.deliver(&message),
                    None => self.disconnect(&anyhow!("the connection was closed")),
                },
                _ = checks.tick() => self.check_connection().await,
            }
        }
    }

    /// Carries out every waiting command with at most one `SUBSCRIBE` and one `UNSUBSCRIBE`, so
    /// that many clients connecting at once do not wait for each other's answers from Redis.
    async fn handle(&mut self, commands: impl Iterator<Item = Command>) {
        let mut changed = HashSet::new();
        let mut waiting = Vec::new();
        for command in commands {
            match command {
                Command::Listen {
                    id,
                    events,
                    arrived,
                } => {
                    let entry = ListenerEntry {
                        events,
                        arrived,
                        topics: HashSet::new(),
                    };
                    self.listeners.insert(id, entry);
                }
                Command::Follow { id, topics, done } => {
                    // Whoever asked may have given up, or lost its events while this was waiting.
                    // Dropping `done` tells it.
                    if !done.is_closed() && self.listeners.contains_key(&id) {
                        self.change_topics(id, topics, &mut changed);
                        waiting.push(done);
                    }
                }
                Command::Leave { id } => {
                    self.change_topics(id, HashSet::new(), &mut changed);
                    self.listeners.remove(&id);
                }
            }
        }

        // Connects even to follow no topics, so that nobody relies on events that cannot arrive.
        if self.connection.is_none() && waiting.is_empty() {
            return;
        }
        match in_time(
            ANSWER_LIMIT,
            self.update_subscriptions(&changed, !waiting.is_empty()),
        )
        .await
        {
            Ok(()) => {
                if self.failing {
                    self.failing = false;
                    tracing::info!("receiving live events from Redis again");
                }
                for done in waiting {
                    let _ = done.send(());
                }
            }
            Err(error) => self.disconnect(&error),
        }
    }

    /// Makes a listener follow exactly these topics, and adds those that it started or stopped
    /// following to `changed`.
    fn change_topics(&mut self, id: Uuid, topics: HashSet<Topic>, changed: &mut HashSet<Topic>) {
        let Some(listener) = self.listeners.get_mut(&id) else {
            return;
        };
        for topic in topics.difference(&listener.topics) {
            self.followers.entry(*topic).or_default().insert(id);
            changed.insert(*topic);
        }
        for topic in listener.topics.difference(&topics) {
            if let Some(followers) = self.followers.get_mut(topic) {
                followers.remove(&id);
                if followers.is_empty() {
                    self.followers.remove(topic);
                }
            }
            changed.insert(*topic);
        }
        listener.topics = topics;
    }

    /// Subscribes to those of the topics that someone follows, and unsubscribes from the others.
    /// With `confirm`, it succeeds only if Redis still answers, even if there is nothing to change.
    async fn update_subscriptions(
        &mut self,
        changed: &HashSet<Topic>,
        confirm: bool,
    ) -> anyhow::Result<()> {
        let connection = if let Some(connection) = &mut self.connection {
            connection
        } else {
            let connection = self.client.get_async_pubsub().await?;
            let (sink, messages) = connection.split();
            self.connection.insert(Connection {
                sink,
                messages,
                subscribed: HashSet::new(),
            })
        };

        let mut subscribe = Vec::new();
        let mut unsubscribe = Vec::new();
        for topic in changed {
            if self.followers.contains_key(topic) {
                if connection.subscribed.insert(*topic) {
                    subscribe.push(topic.redis_name(&self.key_prefix));
                }
            } else if connection.subscribed.remove(topic) {
                unsubscribe.push(topic.redis_name(&self.key_prefix));
            }
        }
        // Redis refuses either command without a topic.
        if !subscribe.is_empty() {
            connection.sink.subscribe(subscribe).await?;
        } else if confirm {
            connection.sink.ping::<Value>().await?;
        }
        if !unsubscribe.is_empty() {
            connection.sink.unsubscribe(unsubscribe).await?;
        }
        Ok(())
    }

    /// Notices a connection that died without being closed. It would otherwise look like one on
    /// which nothing happens.
    async fn check_connection(&mut self) {
        if let Some(connection) = &mut self.connection
            && let Err(error) = in_time(ANSWER_LIMIT, connection.sink.ping::<Value>()).await
        {
            self.disconnect(&error);
        }
    }

    fn deliver(&self, message: &Msg) {
        let name = message.get_channel_name();
        let Some(topic) = Topic::from_redis_name(name, &self.key_prefix) else {
            return;
        };
        let Some(followers) = self.followers.get(&topic) else {
            return;
        };
        let Ok(op) = serde_json::from_slice(message.get_payload_bytes()) else {
            // The parse error can quote the event, which may hold message text, so it is dropped.
            tracing::error!(?topic, "ignoring an event that this gateway cannot read");
            return;
        };
        let event = Event {
            topic,
            op: Arc::new(op),
        };
        for listener in followers.iter().filter_map(|id| self.listeners.get(id)) {
            // It fails only for a listener that is already gone.
            let _ = listener.events.send(event.clone());
            listener.arrived.notify_one();
        }
    }

    /// Forgets the connection and every listener, which then get [`EventsLost`].
    fn disconnect(&mut self, reason: &anyhow::Error) {
        if !self.failing {
            self.failing = true;
            tracing::error!(
                "lost the connection to Redis, so live events may be missing: {reason:#}"
            );
        }
        self.connection = None;
        // Whoever asked for something during this attempt fails with it. Otherwise they would wait
        // for the next one too, which can take as long again.
        while self.commands.try_recv().is_ok() {}
        self.listeners.clear();
        self.followers.clear();
    }
}

/// Waits for the next message, for ever if there is no connection. `None` means it was lost.
async fn next_message(connection: &mut Option<Connection>) -> Option<Msg> {
    match connection {
        Some(connection) => connection.messages.next().await,
        None => pending().await,
    }
}
