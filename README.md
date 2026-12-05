# OpenDeck Link

A browser control point for [OpenDeck](https://github.com/nekename/OpenDeck) plugins.

OpenDeck Link is a small Firefox extension plus a helper program. Together they give plugins running on the same computer a way to see and steer the browser: which tabs are open, which one just started playing audio, and the ability to mute a tab or bring it to the front. Plugins talk to it over a local socket; nothing leaves the machine.

Plugins that use it:

- [Stream Mixer](https://github.com/koconnorgit/opendeck-stream-mixer) ties each browser audio stream to its tab, so every YouTube, Twitch and Kick tab is identified by its own address.
- [Scene Switcher](https://github.com/koconnorgit/scene-switcher) stores and recalls which window each tab is in, which tab is showing and which videos are popped out.

It is optional for both: without it they fall back to what they can work out on their own.

## Install

Requirements: Firefox 128 or newer, Linux.

The install scripts of Stream Mixer and Scene Switcher already download the host and register it with Firefox. After running either, only step 3 below is left.

### From a release

1. From the [**Releases**](../../releases) page download `opendeck-link-<version>.xpi` and the host for your computer: `opendeck-link-host-x86_64-unknown-linux-gnu`, or `opendeck-link-host-aarch64-unknown-linux-gnu` on 64-bit ARM.
2. Put the host somewhere it can stay, make it runnable, and register it with Firefox:

   ```sh
   mkdir -p ~/.local/share/opendeck-link
   mv opendeck-link-host-*-unknown-linux-gnu ~/.local/share/opendeck-link/opendeck-link-host
   chmod +x ~/.local/share/opendeck-link/opendeck-link-host
   ~/.local/share/opendeck-link/opendeck-link-host install
   ```

3. Open the `.xpi` in Firefox (or `about:addons` → gear → *Install Add-on From File…*) and confirm the prompt. The build is signed, so it stays installed across restarts and updates itself when a new release ships.

The host is not updated by Firefox. When a release changes it, repeat step 2.

### From source

Needs a Rust toolchain.

```sh
./install.sh
```

This builds the host, copies it to `~/.local/share/opendeck-link/` and registers it with Firefox. Then load the extension from `extension/`: open `about:debugging#/runtime/this-firefox`, choose "Load Temporary Add-on" and pick `extension/manifest.json`. A temporary add-on is removed when Firefox restarts.

### Permissions

The extension asks for two: reading tab addresses and titles, and talking to the host program. It cannot read page contents, and nothing leaves the computer.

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
{"ok": true, "result": [{"id": 7, "window_id": 1, "index": 0, "url": "https://www.twitch.tv/ludwig", "title": "Ludwig - Twitch", "active": true, "audible": true, "muted": false}]}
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
| `release_window` | `window_id`, `tab_id` | Undoes `focus_tab` or `tag_window`: clears the title prefix and, if `tab_id` is given, shows that tab again. |
| `tag_window` | `window_id`, `token` | Prefixes the window's title with `token` like `focus_tab`, without changing which tab it shows. |
| `move_tab` | `tab_id`, `window_id`, `index` | Moves the tab to position `index` in that window (`-1` or left out: the end). The tab keeps its id. A window whose last tab is moved away closes. Returns the tab. |
| `open_window` | `tab_id` | Moves the tab into a new window of its own. Returns `{window_id}`. |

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
- `index` in a tab, and the `tag_window`, `move_tab` and `open_window` requests, were added in 0.4.0. An older extension leaves `index` out and answers the requests with `unknown op`.
- The protocol number changes only when an existing plugin would break. New requests and new fields do not change it.

## Development

```sh
cargo build --manifest-path host/Cargo.toml
cd extension
npm install
npm run lint     # web-ext lint
npm start        # run in a temporary Firefox profile
npm run build    # unsigned .zip in web-ext-artifacts/
```

Releases: bump `version` in `extension/manifest.json`, `extension/package.json` and `host/Cargo.toml` (they are released together and must match), then publish a GitHub Release tagged `vX.Y.Z`. The release workflow builds the host for x86_64 and aarch64 and attaches both; separately it signs the extension with addons.mozilla.org (unlisted) when the `WEB_EXT_API_KEY` and `WEB_EXT_API_SECRET` repository secrets are set, and attaches the `.xpi` and `updates.json`. The host does not wait for signing. A version number can only be signed once, so a failed signing cannot be retried by running the workflow again. Running it by hand with a tag attaches the host binaries to that existing release and signs nothing.

## License

[MIT](./LICENSE)
