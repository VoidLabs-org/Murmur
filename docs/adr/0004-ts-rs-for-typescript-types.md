# ts-rs generates the TypeScript types

`crates/protocol` is the only place where REST and WebSocket types are written. `ts-rs` generates the TypeScript from it, the output is committed, and CI fails when it is out of date.

## Considered options

- **specta**: integrates closely with Tauri commands, but our types cross HTTP and WebSocket rather than Tauri's bridge.
