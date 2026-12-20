# Missed events live in the gateway's memory

A gateway session keeps its recent events in the memory of the gateway that holds it, so a client can resume after a short disconnect. All sessions on a gateway can share one copy of an event, and sending a message costs no extra Redis write per recipient.

## Considered options

- **A buffer per gateway session in Redis**: a resume would work on any gateway and after a restart, but a message in a channel with 1,000 people online would cost 1,000 Redis writes.

## Consequences

A resume fails if the gateway restarted or the client reaches another instance. The client then identifies again and refetches over REST, so it loses no messages. With several gateways, a load balancer that sends a client back to the same instance avoids most of those refetches.

A gateway restart makes all its clients refetch at once, which the reconnect-storm benchmark should cover.
