use std::{
    collections::{HashMap, HashSet},
    future::pending,
    sync::Arc,
};

use anyhow::Context;
use futures_util::StreamExt;
use murmur_protocol::GatewayOp;
use redis::{
    Msg,
    aio::{PubSubSink, PubSubStream},
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::Topic;
use crate::{
    config::RedisSettings,
    redis_connection::{client, in_time},
};

/// Receives events from Redis for everyone on this gateway.
///
/// One task holds one Redis connection. It subscribes to a topic when the first listener follows
/// it and unsubscribes when the last one stops, however many there are in between.
pub struct Subscriber {
    commands: mpsc::UnboundedSender<Command>,
}

impl Subscriber {
    /// Starts the task, so call it inside a Tokio runtime. It connects on first use, and stops once
    /// this and every listener are dropped.
    pub fn new(settings: &RedisSettings) -> anyhow::Result<Self> {
        let (commands, receiver) = mpsc::unbounded_channel();
        let task = SubscriberTask {
            client: client(settings)?,
            key_prefix: settings.key_prefix.clone(),
            connection: None,
            listeners: HashMap::new(),
            followers: HashMap::new(),
        };
        tokio::spawn(task.run(receiver));
        Ok(Self { commands })
    }

    /// Returns a listener that follows nothing yet.
    pub fn listen(&self) -> Listener {
        let id = Uuid::now_v7();
        // Has no limit yet. A client that stops reading also stops its heartbeats from being
        // answered, which closes its connection and drops the listener.
        let (sender, events) = mpsc::unbounded_channel();
        // The task outlives this subscriber, so sending a command cannot fail.
        let _ = self.commands.send(Command::Listen { id, events: sender });
        Listener {
            id,
            topics: HashSet::new(),
            events,
            commands: self.commands.clone(),
        }
    }
}

/// Receives the events of the topics it follows, in the order Redis delivered them.
pub struct Listener {
    id: Uuid,
    topics: HashSet<Topic>,
    events: mpsc::UnboundedReceiver<Arc<Event>>,
    commands: mpsc::UnboundedSender<Command>,
}

impl Listener {
    /// Follows exactly these topics from now on. Once this returns, no event of theirs is missed,
    /// and none of any other topic is returned.
    ///
    /// After an error the listener is of no more use.
    pub async fn follow(&mut self, topics: HashSet<Topic>) -> anyhow::Result<()> {
        let (done, answer) = oneshot::channel();
        let _ = self.commands.send(Command::Follow {
            id: self.id,
            topics: topics.clone(),
            done,
        });
        answer
            .await
            .context("the connection to Redis was lost")?
            .context("cannot subscribe to live events")?;
        self.topics = topics;
        Ok(())
    }

    /// Waits for the next event. `None` means that the connection to Redis was lost, so events may
    /// be missing. Dropping the future loses nothing.
    pub async fn next(&mut self) -> Option<GatewayOp> {
        loop {
            let event = self.events.recv().await?;
            // Events of a topic that is no longer followed can still be waiting.
            if self.topics.contains(&event.topic) {
                return Some(event.op.clone());
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Leave { id: self.id });
    }
}

/// Every listener shares one copy.
struct Event {
    topic: Topic,
    op: GatewayOp,
}

enum Command {
    Listen {
        id: Uuid,
        events: mpsc::UnboundedSender<Arc<Event>>,
    },
    Follow {
        id: Uuid,
        topics: HashSet<Topic>,
        done: oneshot::Sender<anyhow::Result<()>>,
    },
    Leave {
        id: Uuid,
    },
}

/// The task behind a [`Subscriber`]. It does one thing at a time, so subscribing and unsubscribing
/// can never overtake each other.
struct SubscriberTask {
    client: redis::Client,
    key_prefix: String,
    /// Empty until the first listener follows something or after a failure.
    connection: Option<Connection>,
    listeners: HashMap<Uuid, ListenerEntry>,
    /// Who follows each topic. Redis is subscribed to exactly these topics.
    followers: HashMap<Topic, HashSet<Uuid>>,
}

struct Connection {
    sink: PubSubSink,
    messages: PubSubStream,
}

/// What the task knows about one [`Listener`].
struct ListenerEntry {
    events: mpsc::UnboundedSender<Arc<Event>>,
    topics: HashSet<Topic>,
}

impl SubscriberTask {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.handle(command).await,
                    None => return,
                },
                message = next_message(&mut self.connection) => match message {
                    Some(message) => self.deliver(&message),
                    None => {
                        tracing::error!("lost the connection to Redis, so events may be missing");
                        self.disconnect();
                    }
                },
            }
        }
    }

    async fn handle(&mut self, command: Command) {
        match command {
            Command::Listen { id, events } => {
                let topics = HashSet::new();
                self.listeners.insert(id, ListenerEntry { events, topics });
            }
            Command::Follow { id, topics, done } => {
                // Whoever asked may have given up, or lost its events while this was waiting.
                // Dropping `done` tells it.
                if done.is_closed() || !self.listeners.contains_key(&id) {
                    return;
                }
                let result = self.follow(id, topics).await;
                if result.is_err() {
                    self.disconnect();
                }
                let _ = done.send(result);
            }
            Command::Leave { id } => {
                let left = self.change_topics(id, HashSet::new()).await;
                self.listeners.remove(&id);
                if let Err(error) = left {
                    tracing::error!("cannot unsubscribe from live events: {error:#}");
                    self.disconnect();
                }
            }
        }
    }

    async fn follow(&mut self, id: Uuid, topics: HashSet<Topic>) -> anyhow::Result<()> {
        // Even for no topics, so that nobody relies on events that cannot arrive.
        if self.connection.is_none() {
            let connection = in_time(self.client.get_async_pubsub()).await?;
            let (sink, messages) = connection.split();
            self.connection = Some(Connection { sink, messages });
        }
        self.change_topics(id, topics).await
    }

    /// Makes a listener follow exactly these topics, and changes the subscriptions to match.
    async fn change_topics(&mut self, id: Uuid, topics: HashSet<Topic>) -> anyhow::Result<()> {
        let (Some(connection), Some(listener)) =
            (&mut self.connection, self.listeners.get_mut(&id))
        else {
            // Without a connection, nobody follows anything.
            return Ok(());
        };

        let mut subscribe = Vec::new();
        for topic in topics.difference(&listener.topics) {
            let followers = self.followers.entry(*topic).or_default();
            if followers.is_empty() {
                subscribe.push(topic.redis_name(&self.key_prefix));
            }
            followers.insert(id);
        }
        let mut unsubscribe = Vec::new();
        for topic in listener.topics.difference(&topics) {
            if let Some(followers) = self.followers.get_mut(topic) {
                followers.remove(&id);
                if followers.is_empty() {
                    self.followers.remove(topic);
                    unsubscribe.push(topic.redis_name(&self.key_prefix));
                }
            }
        }
        listener.topics = topics;

        // Redis refuses either command without a topic.
        if !subscribe.is_empty() {
            in_time(connection.sink.subscribe(subscribe)).await?;
        }
        if !unsubscribe.is_empty() {
            in_time(connection.sink.unsubscribe(unsubscribe)).await?;
        }
        Ok(())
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
        let event = Arc::new(Event { topic, op });
        for listener in followers.iter().filter_map(|id| self.listeners.get(id)) {
            // It fails only for a listener that is already gone.
            let _ = listener.events.send(event.clone());
        }
    }

    /// Forgets the connection and every listener, whose [`Listener::next`] then returns `None`.
    fn disconnect(&mut self) {
        self.connection = None;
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
