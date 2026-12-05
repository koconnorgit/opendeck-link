# OpenDeck Link

A browser control point for [OpenDeck](https://github.com/nekename/OpenDeck) plugins.

OpenDeck Link is a small Firefox extension plus a helper program. Together they give plugins running on the same computer a way to see and steer the browser: which tabs are open, which one just started playing audio, and the ability to mute a tab or bring it to the front. Plugins talk to it over a local socket; nothing leaves the machine.

Plugins that use it:

- [Stream Mixer](https://github.com/koconnorgit/opendeck-stream-mixer) ties each browser audio stream to its tab, so every YouTube, Twitch and Kick tab is identified by its own address.
- [Scene Switcher](https://github.com/koconnorgit/scene-switcher) stores and recalls which tab is showing and which videos are popped out.

It is optional for both: without it they fall back to what they can work out on their own.

## Install

Requirements: Firefox 128 or newer, a Rust toolchain, Linux.

```sh
./install.sh
```

This builds the helper, copies it to `~/.local/share/opendeck-link/` and registers it with Firefox.

Then load the extension from `extension/`:

- **To try it:** open `about:debugging#/runtime/this-firefox`, choose "Load Temporary Add-on" and pick `extension/manifest.json`. A temporary add-on is removed when Firefox restarts.
- **To keep it:** sign it (`npm install && npm run sign` in `extension/`, with your Mozilla API keys) and install the resulting file.

The extension asks for two permissions: reading tab addresses and titles, and talking to the helper program. It cannot read page contents.

## How it fits together

```
Firefox extension  <-- native messaging -->  opendeck-link-host  <-- Unix socket -->  plugins
```

Firefox starts the helper when the extension loads. The helper opens one socket per Firefox process:

```
$XDG_RUNTIME_DIR/opendeck-link/firefox-<pid>.sock
```

`<pid>` is the Firefox process ID, which is also the process ID on that browser's audio streams, so a plugin can tell which browser a stream belongs to. The socket disappears when Firefox exits; a leftover one refuses connections.

## Protocol

Version 1. Each message is one line of JSON. A plugin sends a request and reads one reply:

```json
{"op": "list_tabs"}
{"ok": true, "result": [{"id": 7, "window_id": 1, "url": "https://www.twitch.tv/ludwig", "title": "Ludwig - Twitch", "active": true, "audible": true, "muted": false}]}
```

A failed request answers `{"ok": false, "error": "…"}`.

### Requests

| `op` | Arguments | Result |
|---|---|---|
| `hello` | | `{protocol, host, extension, extension_protocol}`: the protocol number and versions. Check `protocol` before anything else. |
| `subscribe` | | `null`. From now on this connection also receives events. |
| `list_tabs` | | Every open tab. |
| `set_muted` | `tab_id`, `muted` | Sets Firefox's own tab mute. |
| `activate_tab` | `tab_id` | Makes the tab the showing one in its window. |
| `focus_tab` | `tab_id`, `token` | Shows the tab and prefixes its window's title with `token`, so the caller can find the window on the desktop. Returns `{window_id, previous_tab_id}`. |
| `release_window` | `window_id`, `tab_id` | Undoes `focus_tab`: clears the title prefix and shows `tab_id` again. |

### Events

Sent to subscribed connections as they happen. `at` is when the browser reported the change, in milliseconds since the Unix epoch.

| `event` | Fields | When |
|---|---|---|
| `tab` | `at`, `changed`, `tab` | A tab's address, title, audible state or mute changed. `changed` lists which. |
| `tab_removed` | `at`, `tab_id` | A tab was closed. |
| `hello` | `at`, `protocol`, `version` | The extension (re)connected. |

On a subscribed connection replies and events share the stream: a reply has `ok`, an event has `event`.

### Notes for plugin authors

- A tab's `audible` turning true arrives within about 10 ms of that tab's audio stream starting, which is how Stream Mixer pairs streams with tabs.
- Firefox reports a tab as silent about 3 seconds after its audio stops, so `audible` turning false is late. A tab muted and unmuted faster than that produces no `audible` change at all.
- Firefox's tab mute (`set_muted`) destroys the tab's audio stream and creates a new one on unmute. Per-stream volume and mute set in the system mixer do not survive that.
- The protocol number changes only when an existing plugin would break. New requests and new fields do not change it.

## Development

```sh
cargo build --manifest-path host/Cargo.toml
cd extension && npm install && npm run lint
```
