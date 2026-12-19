# Glossary

The words we use in code, issues and docs. Use these and not the alternatives listed.

| Term                | Meaning                                                                                                                      | Avoid            |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| **Server**          | A community with its own channels, members and roles. For the programs we run, say the service name: API, gateway or worker. | guild, workspace |
| **Channel**         | A stream of messages. Its type is text, DM or thread.                                                                        | room             |
| **DM**              | A channel between users that belongs to no server.                                                                           | private chat     |
| **Member**          | A user's membership of one server. A user is a member of many servers.                                                       | participant      |
| **Username**        | A user's unique handle. Upper and lower case count as the same. Login uses the email address instead.                        | handle, login    |
| **Display name**    | The name people see in chat. Two users can have the same one.                                                                | full name        |
| **Read state**      | The last message a user has read in a channel, and their unread mention count.                                               | unread marker    |
| **Gateway**         | The service that holds WebSocket connections and pushes live events.                                                         | socket server    |
| **Session**         | A login, kept alive by a refresh token.                                                                                      |                  |
| **Gateway session** | One client's connection state on the gateway. It survives a short disconnect.                                                | connection       |
| **Resume**          | Reconnecting to a gateway session and receiving the events missed while away.                                                | reconnect        |
