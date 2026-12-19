# Tauri for the desktop client

The client is a Tauri 2 app with a React UI, because rich text, emoji and embeds are well served by proven web libraries. A webview uses more memory than a native toolkit, so the client follows the memory rules in the project plan and publishes its measurements.

## Considered options

- **Slint**: lower memory use, but rich message content would have to be built by hand. It stays the fallback if measured memory use is unacceptable.
