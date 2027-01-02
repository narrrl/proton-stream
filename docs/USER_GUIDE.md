# User guide

This page describes the desktop app. The Android and iOS apps have the same pages as tabs at the
bottom of the screen; [Android and iOS](MOBILE.md) covers what is different there.

The app uses a violet–pink play prism with a narrow metallic copper edge. The same
mark appears in the launcher and desktop notifications, with a white silhouette
for Android status-bar notifications and themed launcher icons.

The app has five pages, in the bar at the top: **Library**, **History**, **Shares**,
**Downloads** and **Settings**. **Ctrl+1** to **Ctrl+5** open them.

## Library

<img src="../images/desktop-library.png" alt="The whole library, filtered and sorted" width="820">

The library shows every title from every share in one place. Two shares that hold the same show
show it once.

On a computer the library has two views, picked with **Home** and **All titles** after the
tabs at the top (under them in a narrow window). **Home** has the banner, Continue watching and the shelves, and ends with a button to
every title. **All titles** opens straight on the grid, with the count, filters, sort order and
grouping above the grid. In narrow windows, the active page opens a navigation menu
and the filters collapse into a dropdown. **Reset** shows every
title again in the default order. **Grid** and **List** at the end of the line switch between
covers and a list with one line per title: a small cover, the name, how many episodes and how far
you are. The list shows many more titles at once, for finding one by name. The library opens on
the view you used last.

<img src="../images/desktop-list.png" alt="All titles as a list, one line per title" width="820">

A search lists
what it finds under the bar in either view. Before you have anything to resume and before any
shelf appears, the library shows every title and offers no switch.

- **The banner** across the top shows the title you watched last first, with **Resume**, how far
  into it you are, **More info** and **My List**. It then turns through up to four more titles that have a wide
  picture, a different set each day, moving on every eight seconds. It holds still while the
  pointer is over it; on a phone, swipe it or tap a dot under it to move on yourself. On a
  phone or tablet it does not turn by itself while animations are off (**Reduce Motion** on an
  iPhone or iPad, **Remove animations** on Android), while VoiceOver or TalkBack is on, or while
  the app is in the background. Its shading
  takes on the colours of the picture behind it, and so does the top of a title's page.
  When you have something to resume, the banner is only as tall as leaves room for a whole
  **Continue watching** row under it, so on a phone that row sits above the bottom bar without a
  scroll. In a short window on a computer it becomes a strip with the name, **Resume** and how
  far you are, without the synopsis.
- **Continue watching** has the episode you stopped in for each show, or the next one when you
  finished an episode. To take a show off this row, right-click it and choose **Remove from
  Continue watching**.
- **New episodes** has the shows you are watching that got episodes since you last watched them.
  Their tiles say how many, for example **3 new**.
- **My List** has the titles you put aside to watch, the last one added first.
- **Recently added** has the titles that arrived in the last two weeks and that you have not
  started. Their tiles say **New**. What was already there when you added a share is not new.
- **Because you watched Frieren** has titles like the last one you watched to the end, that you
  have not started. It needs posters and descriptions.
- **Shelves** such as **Airing now**, **Directed by Satoshi Kon** or **From MADHOUSE** appear when
  posters and descriptions are on. The app shows at most four, and only for a director, studio or
  genre with at least three titles. On a shelf, a show that is still airing says when its next
  episode is out, for example **Ep 8 · in 2 d**.
- **All titles** is the full grid. Choose a filter and a sort order above it. On a phone, tablet
  or TV it also follows the shelves on Home. To skip the shelves, use the library icon beside
  Search on Android or the grid icon on iPhone and iPad. The house icon brings Home back.
  On Android TV, choose **All titles** in the side menu. The filled filter shows the current
  category, and the outline shows where the remote will act.

On a TV, the poster with the focus shows its whole name, and under it the year and the number of
episodes, so two titles with nearly the same name can be told apart.

Rows that run past the window fade out at the edge. Point at a row to show the arrows at its
ends, which move it along by a page.

| Filters | Sort orders |
|---|---|
| All, My List, Series, Films, Watching, Not started, Downloaded | A – Z, Recently watched, Recently added, Newest, Highest rated, Most popular |

**My List** is a list of titles to watch later. Add a title with **My List** on its page or on
the banner, or right-click its tile and choose **Add to My List**. Choose the button again, or
**Remove from My List**, to take it off. When you are signed in, the list syncs to your other
devices ([Account and sync](ACCOUNT_AND_SYNC.md)).

**Group franchises** folds a series and its films, specials and spin-offs into one tile with a
**+N** badge.
It is on by default, and needs posters and descriptions to know what belongs together.

**Search** with **Ctrl+F** or **/**. It matches every name a title has: the English one, the
romaji one and the name of its folder. With posters and descriptions on, it also finds:

- **People and studios**: directors and studios whose names match. Choose one to see all their
  titles.
- **Genres** whose names match.
- **Episodes** whose names match. Choose one to play it.

The titles it finds come after these. Click the empty search box to see your last eight
searches. A search is kept only when you open something it found. **Clear recent searches**
removes the list. The list stays on this device and does not sync.

**Refresh**, the round arrow at the top right (or **F5**), reads every share again. While it reads, a pill left of the search box on desktop
says how far it has got, and its **✕** stops the reading; shares it already read stay. The
app also does this by itself when a share
has not been read for 6 hours. A folder from your own Drive is read again sooner: while the app
is open it checks whether anything in the folder changed, every 2 minutes on desktop and every 5
on Android and iOS, so a new episode shows up a few minutes after it is uploaded. Public links
have no such check and wait for the 6 hours.

### How the library reads your folders

The folder decides which show a file belongs to. The file name gives the season and episode.

| Layout | Read as |
|---|---|
| `Frieren/Season 01/S01E05.mkv` | Frieren, season 1, episode 5 |
| `Frieren/S01E05 - The Hero's Statue.mkv` | The same, with the episode title |
| `Bocchi the Rock/[Group] Bocchi the Rock - 07 [1080p].mkv` | Bocchi the Rock, episode 7 |
| `Spy x Family/Season 2 - 06.mkv` | Spy x Family, season 2, episode 6 |
| `Akira (1988).mkv` | A film, from 1988 |
| `Rebuild of Evangelion/Evangelion - 1.11 You Are (Not) Alone.mkv` and three more | Four films, one title each |

- Season folders can be called `Season 01`, `Season 1`, `S01` or `3rd Season`.
- Episodes that state no season, as in `Harbor - 01.mkv`, are season 1 when the show has later seasons
  and no other first one.
- Folders such as `Specials`, `Extras`, `OVA`, `NCOP` or `Subs` are not taken as a show's name;
  the folder above them is. What lies in them is listed under **Specials**, behind the seasons,
  unless the file name states a season and an episode. So is a file called `S01SP1`.
- An episode title is read only after a dash, as in `S01E01 - Name`.
- A file with no episode number is a film. A folder of such files, each with a different name, is
  one title per film.

With posters and descriptions on, AniList then decides which folders are one show. Seasons in
folders of their own, such as `Mushishi`, `Mushishi Zoku Shou` and `Mushishi Zoku Shou 2`, become
one title with its seasons in order:

- A season has the number AniList gives it. The second half of a season goes in with the first
  half when its files count on from there. An arc that is no numbered season shows its own name.
- Films, specials and shows that continue under another name stay titles of their own. They stand
  between the seasons in the [watch order](#watch-order) on each title's page.
- A folder whose episode numbers are already taken, such as a second copy of a season, stays a
  title of its own.
- Your files and folders in Drive are not changed, and what you have watched stays watched.
- After an update from a version before 2.12, the folders come together the next time the app
  looks up posters and descriptions. **Match the library** in the settings does it at once.

The app plays `mkv`, `mp4`, `m4v`, `avi`, `mov`, `webm`, `ts`, `m2ts` and most other common video
containers.

## A title's page

<img src="../images/desktop-title.png" alt="A title's page" width="820">

Click a title to open its page. **Esc** goes back. On a phone, the picture at the top slides
away more slowly than the page, and once it has gone a bar with the title's name stays at the
top.

- **Resume S01E03 · 12:04** continues where you stopped. **Start over** plays the episode from
  the beginning.
- **Download show** (**Download film** on a film) keeps every episode on this device. See [Downloads](#downloads).
- **More** holds **Change match…** (or **Match…**), **Trailer** and **More on AniList** (or
  TVmaze, or TMDB). **Change match…** opens the matcher, where you choose which AniList, TVmaze
  or TMDB entry the title is. Each result names the site it came from. Use it when the app
  guessed wrong or did not guess at all. A match you pick is never replaced. A show made of
  several folders has one match for each: choose the **Folder** first. **More on AniList** opens
  the title's page there.
- In a window about 1,150 points wide or wider, the page is two columns: the picture, the name,
  the buttons, the description and the cast on the left, and the watch order and the episodes on
  the right. Each column scrolls on its own, and the list opens on the episode that plays next.
  The watch order stays at the top of the list while it scrolls. In a narrower window it is one
  page, as before.
- Each season has **Mark season watched** and **Download season**. A film, or any title that is
  a single file, has neither: the buttons under its name do the same.
- With posters and descriptions on, a chip under the name says where the show stands: **Airing**
  with the day the next episode comes out, **Finished**, **Upcoming**, **On hiatus** or
  **Cancelled**. For an anime whose seasons AniList lists separately, this is the latest season
  in your library, not the first.
- Keep each season in its own folder (`Season 2`, `2nd Season`, `S03`), or in a folder named
  after the season, and the app still shows one title. When AniList lists a season as an entry of its own, picking that season shows its
  own poster, name and description.
- Each episode shows a tick when you have watched it, at the end of its row and in the corner of
  its picture. Right-click an episode and choose **Mark
  watched up to here** to tick it and every episode before it.
- **More like this**, under the episodes, lists titles in your library that share the most with
  this one: its director, studio, genres, tags and format. It leaves out the title's own
  franchise, and shows one title from each other franchise. It needs posters and descriptions.
- The genre chips under the description open a page with every title of that genre in your
  library. So do the **Studio** and **Director** chips. Back, or **Esc**, returns to the title.
- **Cast** lists the main characters and who voices them in Japanese. Click one to see every title
  in your library with that voice actor. Search finds voice actors too.
- **Trailer**, under **More**, opens the title's trailer in your web browser. The app does not
  play it or load it itself.
- Titles matched before this version get their cast and trailer by themselves the next time the
  app looks up posters and descriptions.
- With posters and descriptions on, a show's logo takes the place of its name at the top of the
  page and on the library's banner, and each episode says how long it runs. A film says how long
  it runs in the line under its name.
- A title with no wide picture shows its poster blurred across the top of the page instead, and
  on the library's banner the poster itself beside it.
- Small marks under the name say what most of the files are, when their names say it: **4K**,
  **1080p**, **HDR**, **10-bit** or **Dual audio**.

### Watch order

<img src="../images/desktop-watch-order.png" alt="The watch order on a film's page: the series and the films in one numbered row" width="820">

A title that is part of something larger has a **Watch order** row over its episodes: every season,
film and special of the franchise that is in your library, in the order they came out. It is the
same row on every title's page, on the desktop, the phone, the TV and iOS, and the only place to
change season.

- Each card has its own poster, its place in the order, its name without the part all of them
  share, and what it is: **Season 2**, **Film**, **OVA** or **Special**, with the year.
- The card you are on is marked **Here** and the one to go on to **Next**. **Next** passes over a
  recap or a side story while you follow the main story.
- **Side story**, **Spin-off**, **Recap** and **Retelling** mark what stands beside the main story,
  as AniList has it. Titles matched before this version get these words the next time the app looks
  up posters and descriptions.
- A bar shows how much of a part you have watched, and a tick that you have watched all of it.
- Choosing a season of the title you are on changes the episodes under the row. Choosing anything
  else opens its page.
- A title that stands alone has no such row. Without posters and descriptions, only the seasons of
  one show are known to belong together, so the row holds those.

### Titles without a match

A title still gets a picture and details when posters and descriptions are off, or when nobody had
an answer for it. The app takes them from your own files:

- **Pictures and `.nfo` files beside the video**, named as Kodi, Jellyfin and Plex name them:
  `poster.jpg`, `fanart.jpg`, `tvshow.nfo`, or `Holiday-poster.jpg`, `Holiday-thumb.jpg` and
  `Holiday.nfo` for a video called `Holiday.mkv`.
- **The video itself:** its cover, name, description, date, running time, and the languages of its
  audio and subtitles.
- **A frame of the video**, when there is no other picture.

A match always comes first; your files only fill what it leaves empty. Reading a video downloads
about 4 to 16 MB of it, once, and only for titles you look at. A phone or a TV waits for an
unmetered connection. **Use what the videos contain** in **Settings → Posters and descriptions**
turns it off; on a phone it is under **Settings → Metadata**.

### On a phone or tablet

The page opens on the episodes, so the next one is on the first screen.

- The play button says what it plays and, for an episode you stopped part way, how much is
  left: **Resume S02E04 · 18 min left**.
- Under it are **My List**, **Download** and **More**. **More** has **Start over**, **Change
  match**, **Trailer** and the provider's page.
- A title with other parts, such as more seasons or a film, has the [watch order](#watch-order)
  under the buttons. Tap a card to go to it.
- **Episodes** and **About** sit under that. **About** has the full description, the
  genres, studio and director, and the cast. Before you start a show, the first two lines of its
  description show above the tabs; tap them to open **About**.
- The tabs, and the buttons for the whole season, stay at the top of the screen while you scroll a
  long season.
- Each episode row shows its number and name, how long it runs and how much is left. Tap the
  row to play it. The **⋮** button, or a long press, has **Mark watched**, **Mark watched up to
  here** and **Show details**, which adds the air date, the file size and the episode's
  description.
- A film has no tabs: its description and its one file are on the page itself.
- On an iPhone or iPad, **About** is a button beside **My List** and **Download** rather than a
  tab, and opens a sheet over the page.
- On a tablet held wide enough, the title's page opens beside the library rather than over it.
  The tile of the open title has a ring in the accent colour, so you can see where you are in
  the library. Turning the tablet, or resizing the app beside another, keeps the library where it
  was scrolled.

An episode counts as watched once you have seen 90% of it.

## The player

The picture plays inside the app's window. Move the mouse to show the controls.

- **Skip opening** and **Skip ending** appear when the file's chapters mark an opening, an ending
  or a preview. For an anime whose file marks neither, the app asks AniSkip where they are, with
  **Posters and descriptions** on; they then show as chapters too. Turn on **Skip openings and
  credits** in Settings to skip them without asking.
- Some releases keep the opening and ending once, in files of their own named like `OP`, `ED2`
  or `NCOP1`, and have every episode play them from there ("ordered chapters"). Keep those files
  in the same folder as the episodes: the app finds the ones an episode uses and plays them in
  place. They do not show up as episodes of their own.
- **Up next** counts down 10 seconds when the credits start, then plays the next episode. Choose
  **Play now**, **Cancel** or **Watch till the end**.
- **Subtitles and audio**, **Speed**, **Chapters** and **Sleep timer** are buttons at the bottom
  right. Each opens a panel down the right of the picture; click the button again, or press Esc,
  to close it.
- **Subtitles and audio** remembers your choice for each show. The panel also has **Size** and
  **Position**, which are saved like the ones in Settings and change styled subtitles only when
  they are restyled, and **Delay**, which moves subtitles earlier or later for this file only.
- **Speed** goes from 0.5× to 3×, and stays for the next episode.
- **Sleep timer**, the moon, pauses after 30 or 60 minutes, or stops at the end of this episode
  instead of going on to the next.
- **Seeking and volume** show what they did in the middle of the picture. Several presses of ← or
  → add up, so three presses of → say "+ 90 s".
- **Paused** for 5 seconds with the mouse still, the picture dims and shows what you are watching:
  the show's logo or name, the episode, and what it is about. Move the mouse to get the controls
  back.
- **No longer in the library** shows for a few seconds on a phone, tablet or television when the
  episode you are watching is removed from its share while it plays. It keeps playing to the
  end, but on its own: there is no next or previous episode to go to.

### Keyboard

Press **?** anywhere to see this list in the app.

| Key | Anywhere |
|---|---|
| Ctrl+F or / | Search the library |
| F5 or Ctrl+R | Read every share again |
| Ctrl+1 – 5 | Library, History, Shares, Downloads, Settings |
| Ctrl+, | Settings |
| Ctrl+V | Paste a share link or an invite to add it |
| Tab or arrows | Move between titles and episodes |
| Enter | Open or play what is highlighted |
| Alt+← or mouse back | Back |

| Key | Playing |
|---|---|
| Space or K | Pause and play |
| ← / → | Back 10 s, forward 30 s |
| ↑ / ↓ | Volume |
| M | Mute |
| N / P | Next and previous episode |
| [ / ] | Slower and faster |
| S | Skip the opening or the credits |
| Z / X | Subtitles 0.1 s earlier and later |
| E | The list of episodes |
| F or double-click | Fullscreen |
| Ctrl+S | Save the frame to `Pictures/proton-stream` |
| Esc | Close a panel, leave fullscreen, then leave the player |

Media keys and your desktop's media controls work too.

### Subtitle files beside the video

The app picks up `.srt`, `.ass`, `.ssa` and `.vtt` files next to a video:

```text
Frieren/Season 01/
  S01E01.mkv
  S01E01.en.srt          English
  S01E01.en.forced.ass   English, "forced"
  Subs/
    S01E01/
      2_English.srt      English
```

A `Subs` folder beside the videos works, and so does any subtitle in a folder that holds a single
video. The language comes from the last word in the name that names one.

### Dialogue, not signs and songs

Many anime releases have two subtitle tracks in one language: the full dialogue, and a short
*Signs & Songs* track that only translates on-screen text. When a file would start on the short
track, the app switches to the full one in the same language.

## History

Everything you played, newest first, grouped by day. An entry says **Watched**, **Stopped at
12:04 of 24:00** or **Played**. Removing an entry marks a watched episode unwatched, or forgets
where you stopped in one you had not finished.

## Downloads

A download keeps a full copy of an episode on this device, to play without a connection. Start
one from a title's page: a whole show, a season or a single episode.

The **Downloads** page lists them with **Pause**, **Resume**, **Cancel**, **Retry**, **Play** and
**Delete**. Three run at a time. Downloads do not count against the streaming cache.

On a phone or tablet, each episode's row on the title page shows its download the same way the
**Downloads** page does: a ring of its progress with a pause button while it runs or waits, a
resume button once paused, a tick once saved, and a line saying how far it has got. A failed
download shows a warning instead; tap it to see why it stopped and to try again.

## Shares

The **Shares** page lists every share, with what it holds and when it was last read.

- **Crawl** reads the share again.
- **Rename** changes the name shown in the app.
- **Re-enter link** gives the app the link again, for a keyring that lost it or a password that
  changed. The library, history and downloads stay.
- **Remove** takes the share's titles out of the library, deletes its downloads and removes its
  link and password from the keyring.

### Inviting someone

The share icon on a share's row makes an **invite**: one `pstr://` link, shown as a QR code
too, that adds the share on another device running Proton Stream. With two or more shares,
**Share the whole library** makes one invite for all of them. **Copy link** puts it on the
clipboard; the link itself is never shown.

An invite carries each share's link and custom password, so anyone who has it can open what it
shares. Send it only to people you trust. Folders of your own Proton account are left out: they
have no link to pass on.

Opening an invite — clicking it, or pasting it anywhere in the window or into the Add form —
lists what it adds, with shares you already have greyed out. **Add** opens each share, stores
it and reads it. Clicking a `pstr://` link opens the app on Linux (the desktop entry registers
the scheme) and on Windows (the installer does). On macOS, paste it.

The **Proton account** section on this page is where you sign in. See
[Account and sync](ACCOUNT_AND_SYNC.md).

## Settings

**Appearance**

- **Palette:** Proton (the default, plum-black like Proton Drive and Proton Gallery), Proton
  Light, Catppuccin Latte, Frappé, Macchiato and Mocha.
- **Accent:** Mauve (the suite's violet), Pink, Sky, Pink → Sky, Lavender, Blue, Teal, Peach,
  Copper or Red. **Gradient accent** shades it darker across a button or a bar, and is off
  by default; only Pink → Sky runs from one colour into another.
- **Text size:** 90% to 150%. This one stays on this computer.
- **Library tiles:** posters or stills. **Title names:** as in the share, English or romaji.

**Playback**

- **Audio language** and **Subtitles:** the language to start in, or the file's own default.
- **Play the next episode** (on by default) and **Skip openings and credits** (off).
- **Hardware decoding** (on). Turn it off if the picture shows green blocks or stays black.

**Subtitles**

How subtitles look. A sample line at the top shows the style on a bright and a dark picture, and
a video that is playing changes at once.

- **Size** and **Position**: how big the line is and how far up the picture it sits.
- **Font**, **Bold** and **Italic**: any font installed on this computer. On Linux the sample
  line shows the font too; on Windows and macOS it is drawn in the app's own font, and only the
  video uses the one you chose.
- **Text colour**, and a **Background** of **Outline** or **Box**, each with its own colour. A
  colour's opacity sets how much of the picture shows through. Choose **Box** if text is hard to
  read on bright scenes.
- **Shadow** and **Blur**.
- **Restyle styled subtitles** (off). Plain subtitles (SRT) always take the whole style. Styled
  subtitles (ASS) keep the look, size and place their makers gave them unless this is on; they
  only move up while the player's controls are showing. Turned on, signs and songs can come out
  wrong.
- **Reset** goes back to the default look.

**Storage**

- **Streaming cache:** 1 to 16 GiB, 4 GiB by default. It keeps the parts of videos you streamed,
  so watching again needs no network. **Clear the streaming cache** empties it.

**Posters and descriptions**

- Off by default. When it is on, the app sends the names of your titles to the provider you pick:
  **AniList** (no key needed) or **TMDB** (needs a free API key). With AniList, a title it does
  not have, such as a live-action show, is looked up on **TVmaze** next, which needs no key
  either. See [Privacy](PRIVACY.md).
- **TMDB API key:** needed for TMDB, optional with AniList. With a key, films and shows that have
  no wide picture or logo get TMDB's, asked for by their TMDB id alone. After saving a key,
  **Match everything again** fetches them for titles already matched.
- **Match the library** looks up new titles now. **Match everything again** looks up every title,
  except those you matched by hand.
