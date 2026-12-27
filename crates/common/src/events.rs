//! Live events on their way from the API to every gateway, through Redis pub/sub.
//!
//! Redis delivers an event at most once, and only to who is subscribed at that moment.

mod publisher;
mod subscriber;

use uuid::Uuid;

pub use publisher::Publisher;
pub use subscriber::{Event, EventsLost, Listener, Subscriber};

/// What an event is about, which decides who receives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    /// The messages of a channel, for everyone who can read it.
    Channel(Uuid),
    /// Changes to a server, such as its channels, for every member.
    Server(Uuid),
    /// Changes to one user's own servers, such as one they created or joined, for every connection
    /// of that user.
    User(Uuid),
}

impl Topic {
    /// The Redis channel that carries this topic.
    fn redis_name(self, key_prefix: &str) -> String {
        match self {
            Self::Channel(id) => format!("{key_prefix}events:channel:{id}"),
            Self::Server(id) => format!("{key_prefix}events:server:{id}"),
            Self::User(id) => format!("{key_prefix}events:user:{id}"),
        }
    }

    fn from_redis_name(name: &str, key_prefix: &str) -> Option<Self> {
        let (kind, id) = name
            .strip_prefix(key_prefix)?
            .strip_prefix("events:")?
            .split_once(':')?;
        match kind {
            "channel" => Some(Self::Channel(id.parse().ok()?)),
            "server" => Some(Self::Server(id.parse().ok()?)),
            "user" => Some(Self::User(id.parse().ok()?)),
            _ => None,
        }
    }
}
