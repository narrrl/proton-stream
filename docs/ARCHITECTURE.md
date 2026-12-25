# Architecture

## The problem

A Proton Drive public link is normally a download link. This app turns one into a
streamable library.

Nothing about the crypto prevents that: a file's content blocks are each a
self-contained PGP SEIPD packet decrypted under one shared session key, so there
is no sequential streaming session to resume and seeking costs exactly the blocks
the seek lands on. What was missing was plumbing — `RevisionReader`, the SDK's
random-access reader, was welded to the *authenticated* client. Undoing that weld
(`proton-sdk-rs` 0.3.3, `transport.rs`) is what made this app possible.

## Crates

```mermaid
graph TD
    APP["pstr-app: desktop (bin proton-stream)"]
    AND["pstr-android: UniFFI for Android and iOS"]
    CLI["pstr-cli (bin pstr)"]
    PLAYER["pstr-player: libmpv"]
    STREAM["pstr-stream: seekable bytes"]
    META["pstr-meta: titles and artwork"]
    CORE["pstr-core: shares, catalog, crawl, sync"]
    SHARED["proton-media-rs, proton-drive-tree-rs, proton-auth-rs, proton-base-rs"]
    SDK["proton-drive-rs, proton-sdk"]

    APP --> PLAYER & META
    CLI --> PLAYER & META
    AND --> STREAM & META
    PLAYER --> STREAM
    STREAM --> CORE
    META --> CORE
    CORE --> SHARED --> SDK
```

An arrow means "depends on". Where a crate also depends on one further down, the arrow is left out.

- **`pstr-core`** — the share list and its secrets, the catalog database, the
  filename parser, and the crawl. Knows nothing about playback or pixels.
- **`pstr-stream`** — `RevisionReader` to a seekable byte stream: reader LRU,
  in-memory block ring, forward read-ahead, optional on-disk block cache. Only
  its `reader` module touches the SDK; everything else runs against a
  `BlockSource` trait, which is what makes the caching and read-ahead testable
  with no account and no network. The block range math, the single-flight
  fetch and the disk cache come from `proton-media-rs` (shared with the other
  Proton apps); the cache keeps the layout earlier versions wrote. Its `files`
  module reads pictures and details out of the videos for titles no provider
  described; see [METADATA.md](METADATA.md#what-the-files-say-done).
- **`pstr-player`** — libmpv. Fed through a custom `pstr://` protocol registered
  with `mpv_stream_cb_add_ro`; rendered through `mpv_render_context_create` with
  `MPV_RENDER_API_TYPE_OPENGL` into eframe's glow context. The URL is an opaque
  token into a registry, never an identity: the caller opens the stream in async
  code where a failure can be reported, then publishes it. mpv's open callback is
  a hash lookup that cannot block and cannot leak a share secret into a log line.
  The protocol lives only inside mpv. The `pstr://add?…` links the OS hands the
  app are invites (`pstr-core::invite`), read before anything reaches mpv; mpv
  never sees one, and an invite never names a stream.
  Everything the callbacks decide lives in a safe, tested `StreamCursor`; the
  `unsafe` is confined to one module of pointer plumbing. What is inside the file
  — audio and subtitle tracks — is read from `track-list` one sub-property at a
  time (`tracks.rs`) and selected through `aid`/`sid`; the *language* of a choice
  is carried to the next file with `alang`/`slang`, which is what makes "Japanese
  audio" hold for the rest of a season.
- **`pstr-meta`** — what the providers say about a title, and the artwork.
- **`pstr-android`** — the interface the Android and iOS apps use, generated with
  UniFFI. The phones bring their own player; see [MOBILE.md](MOBILE.md).
- **`pstr-app`** — the egui UI. Three threads' worth of work kept apart: the UI
  thread only draws, an `Engine` runs everything with a network or a disk in it
  on the tokio runtime and answers with events, and a player thread owns mpv for
  the length of a file. Pages are pure functions of state that push `Action`s
  rather than mutating, which is what allows a click to change the page it was
  drawn on.
- **`pstr-cli`** — the headless front end, and the thing that tells you which
  layer is broken.

## Data flow, playing an episode

```
click                      egui
  │
  ▼
pstr://<share>/<link_id>   mpv opens the URL, calls back on its demuxer thread
  │
  ▼
VideoStream::read_at       pstr-stream: ring? disk cache? else fetch
  │
  ▼
RevisionReader::read_at    SDK: the blocks overlapping the range, 10 at a time
  │
  ▼
get_storage_blob           block storage, pm-storage-token, no session credential
  │
  ▼
ContentKey::decrypt_block  one PGP packet per block, on the blocking pool
```

The demuxer thread is allowed to block, so the `stream_cb` callbacks bridge into
a dedicated tokio runtime with `Handle::block_on`.

Two properties of that middle layer are load-bearing enough to state here, both
established by measurement rather than reasoning (`docs/TESTING.md`):

- **A seek cancels outstanding read-ahead before it fetches anything.** Otherwise
  the prefetches from the abandoned position hold the bandwidth the seek needs —
  worth 5x on worst-case seek latency.
- **Read-ahead never runs deeper than half the ring.** A window larger than the
  cache it lands in evicts its own blocks before the player reaches them.
- **How far to read ahead belongs to the consumer, not to the block layer.** mpv
  buffers ahead of the picture itself, so under mpv the block layer reads ahead
  *not at all*; a second speculative layer only takes bandwidth from the reads
  mpv is blocked on. A reader with no buffer of its own still wants twelve.

Every block is fetched exactly once no matter how many readers want it: the
open, and each block fetch, go through a single-flight keyed on the block. The
demand read and the prefetch racing for the same block is the normal case, not
an edge case.

## Trust and secrets

- The share URL fragment **is** the decryption password, and a custom-password
  link has a second secret. Both live in the OS credential store; `shares.json`
  holds only the id, display name and token.
- Nothing this app holds can write to the share: a viewer link grants
  `MemberRole::Viewer`, and the SDK's public-link write side is unported anyway.
- Signing in to a Proton account is optional (`pstr-core::account`). The
  sign-in steps (password, CAPTCHA retry, second factor, mailbox password,
  key unlock) are the SDK's `proton_sdk::login`, shared with Proton Gallery
  and proton-drive-linux; what is stored and its write-back stay here. The
  session — tokens, and per account key the passphrase that unlocks it,
  derived at sign-in — is one blob in the same credential store, under
  `proton-account`. The mailbox password itself is never stored. Only TOTP
  second factors are spoken; an account whose only one is a security key is
  refused with a reason before the code prompt. Refresh tokens are single-use, so
  every refresh is written back. On the desktop the blob can outgrow one
  credential entry — Windows caps one at 1280 UTF-16 units — so
  `keyring_secrets()` (`proton-auth-rs` `Chunked` over `KeyringStore`) splits a
  long value across `key#0`, `key#1`, … under a
  header in `key`. The account writes exactly one kind of thing: the
  watch-history files on its own `proton-stream` device (`pstr-core::sync`),
  including trashing the file of an installation quiet for 90 days once its
  history is merged into this one's. Folders of the account added as shares
  are only ever read.
- The same file carries the rest of what makes every device look alike
  (`pstr-core::profile`): the shares, with each link and custom password so
  another device can open them; the playback, appearance and metadata settings
  except volume and mute; the TMDB key; hand-picked matches; per-show track
  choices. Each is a register merged per key, newer wins, a removed share being
  a register with no value. `sync-state.json` holds the registers as last
  synced, and a sync stamps whatever differs from it, so nothing that writes a
  setting has to know about sync. A first sync stamps what it finds at zero, so
  a fresh install's defaults never outrank the library everyone else agreed on.
  Automatic matches are not synced: every device with enrichment on finds them
  again. The front end crawls what arrived (`uncrawled_shares` covers a sync
  that ran in the background) and drops what was removed with its files.
- A CAPTCHA in front of a sign-in is shown in a webview, because the page
  reports success by posting a message to its host. On the desktop that is a
  child process of the app (`pstr-app::verify`, wry): WebKitGTK on Linux,
  WebView2 on Windows. It may only navigate to `https://*.proton.me`. The
  page reports success through `window.AndroidInterface` if it finds one,
  else `window.chrome.webview` with an object, else `window.parent`; wry only
  reads WebView2 messages that are text, so under WebView2 the window offers
  `AndroidInterface`. The retry uses the method the page reports. When the
  window cannot start, the desktop app and `pstr login` open the full page in
  the browser and retry with the challenge token, as Proton Mail Bridge does.
- Signature verification is absent on the visitor path by design — an anonymous
  visitor cannot read `core/v4/keys/all` to resolve a signer. Decryption still
  proves the bytes were encrypted to the node key. Nodes come back with nothing
  *claimed* rather than a verification that silently passed.
- Metadata enrichment is off by default because enabling it sends the user's
  library titles to a third party.

## Persistence

| Store | Path | Rebuildable? |
|---|---|---|
| Share list | config dir, `shares.json` | **No** — atomic writes, never overwritten when unparseable |
| Share secrets | OS credential store | **No** |
| Catalog | data dir, `catalog.db` | Yes — recrawl |
| Watch state | same DB, own table | **No** — deliberately survives a recrawl and removing the share; with an account, mirrored to its Drive |
| Proton session | OS credential store, `proton-account` | No — sign in again |
| Sync identity | config dir, `sync.json` | A new id if missing — the old history file is still read |
| Sync state | config dir, `sync-state.json` | Yes — a missing one is a first sync, which takes everything other devices have |
| Watch history and profile in Drive | device `proton-stream`, `watch-history/<id>.json` | One file per installation; merged per episode and per register, newer wins. Holds share links and passwords, end-to-end encrypted by Drive. A file unwritten for 90 days is retired by the next installation to sync, after merging it; a live installation whose file was retired writes it again |
| Block cache | cache dir, `blocks/` | Yes — must work correctly after deletion |
| Pictures of the files | cache dir, `thumbnails/` (`proton-media-rs` `ImageCache`, 256 MiB) | Yes — found again per file, from a small decrypt to a few blocks of the video; stored scaled to 640 px |
| Provider artwork | cache dir, `artwork/` (`proton-media-rs` `ImageCache`, 256 MiB) | Yes — refetched by URL; stored scaled per use (tile, hero, logo, ambient) |
| Desktop-only settings | config dir, `desktop.json` | Defaults if missing — hardware decoding, cache budget; never overwritten when unparseable |
| Window size | config dir, `window.json` | Defaults if missing or implausible |
| Single-instance pipe key (Windows) | config dir, `instance.key` | Yes — regenerated if missing |
| Notification app id (Windows) | `HKCU\Software\Classes\AppUserModelId\io.narl.proton-stream`, icon in cache dir | Yes — written again the first time a session notifies |
