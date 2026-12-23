# Privacy

proton-stream has no server and no account with its developer. Each app talks to Proton directly,
and to nothing else unless you turn on posters and descriptions. This page lists what goes where.

## What the app sends, and to whom

| To | What | When |
|---|---|---|
| Proton | Requests for the shares you added and, if you signed in, your account's Drive | Always |
| AniList and ani.zip, or TMDB | The names of the titles in your library, and the ids of matched titles | Only with **Posters and descriptions** on |
| TVmaze | With AniList chosen: the names of the titles AniList has no match for, and the ids of those TVmaze matched | Only with **Posters and descriptions** on |
| TMDB, with AniList chosen | The TMDB ids of matched titles that have no wide picture or logo yet. Never a title's name | Only with **Posters and descriptions** on and a TMDB key saved |
| AniSkip | The MyAnimeList id and episode number of what you play, and the file's length. Never a name | Only with **Posters and descriptions** on, when you play an episode whose file does not mark its opening and ending |

Adding a share to a TV from a phone (**Add share** on a TV) is the one time the app listens on
your network. The TV serves a single page, on its own address, under a random path that the QR
code carries, and stops after ten minutes or once a share is added. The phone sends the link to
the TV over plain HTTP: a TV cannot hold a certificate a phone would trust for a home address, so
anyone who can read the traffic on your home network could read the link. If you do not trust
that network, choose **Type it instead**.

On a TV, **Continue watching** is also handed to the TV's own home screen, the Android TV or
Google TV launcher, as its **Play Next** row: the show's name, the episode's name and number,
how far you got, a synopsis and the provider's artwork. Never a file name or a share. What the
launcher does with it is up to the launcher. **Settings → Playback → Continue watching on the
home screen** turns it off and removes the row. Voice search goes through the TV's own speech
input; the app receives the words and searches the library on the TV.

Nothing else leaves your device. There is no telemetry, no crash reporting and no update check.

**Posters and descriptions** are off by default. When they are on, the provider learns the names
of the titles in your library. It does not learn your files, your watch history or your shares.
Turning them off deletes every stored answer.

With posters and descriptions off, or for a title without a match, the app shows what your own
files contain: a picture or `.nfo` file beside the video, the cover and tags inside it, or a frame
of it. The app reads them from Proton like the video itself and keeps them on your device. Nobody
else is asked or told anything.

**Trailer** on a title's page opens the trailer's YouTube or Dailymotion page in your web
browser. The app sends nothing there itself; your browser loads the page as it would any link.

## Secrets

- **The part of a share link after `#`** is the key that decrypts the share. The app treats it as
  a password.
- **A link's own password**, if it has one.
- **Your Proton session**, if you signed in. The app keeps the session, not your password.

All of these go into the system's credential store, never into a config file:

| Platform | Store |
|---|---|
| Linux | Secret Service (GNOME Keyring, KWallet, KeePassXC) |
| Windows | Credential Manager |
| Android | App storage, encrypted with a key in the Android Keystore |
| iOS | Keychain, this device only |

If you sign in, your shares, with their links and passwords, also sync through your own Drive.
Like every file there, they are end-to-end encrypted. See [Account and sync](ACCOUNT_AND_SYNC.md).

## How the player gets the video

The player is fed through a callback inside the app's own process. There is no local web server,
so there is no port another program on the computer could ask for the decrypted video. The
player is handed an opaque token, not a link, so no secret ends up in its log or window title.

## What stays on your device

| What | Where on Linux |
|---|---|
| Settings, the share list (without secrets), My List and your last eight searches (`recent-searches.json`) | `~/.config/proton-stream/` |
| The library and watch history (`catalog.db`) and downloads (`offline/`) | `~/.local/share/proton-stream/` |
| Streamed video (`blocks/`), thumbnails and posters | `~/.cache/proton-stream/` |

On Windows the same folders are under `%APPDATA%\narl\proton-stream\` and
`%LOCALAPPDATA%\narl\proton-stream\`. On macOS they are under `~/Library/Application Support/`
and `~/Library/Caches/`, in `io.narl.proton-stream`.

**The streaming cache and downloads hold decrypted video.** Anyone who can read your user's files
can play them. Empty the cache in **Settings → Storage**, and delete downloads on the
**Downloads** page.

The library database holds file names and your watch history, in plain text. It holds no
secrets.

Recent searches are saved only when you open something a search found, are never synced, and
**Clear recent searches** under the empty search box deletes them.

## Other people on the same computer

- A share link given on the command line, as in `proton-stream 'https://…#key'`, is visible in
  the process list while the command runs, and may land in your shell history. Paste links into
  the window instead.
- Your desktop's media controls are given the title, the episode and a picture already on disk.
  They are never given a provider link, so the desktop does not contact a provider by itself.
