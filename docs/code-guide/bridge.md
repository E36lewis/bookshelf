# Code guide: the bridge (bookshelf-ffi)

This guide is for people who are new to the code. It explains how the Mac
and Windows apps talk to the shared Rust core, and what each file of
`bookshelf-ffi` does. It was written from the comments that used to live
in the code. For the core itself, see [core.md](core.md).

## How it fits together

The Linux app is written in Rust and calls `bookshelf-core` directly. The
Mac app (Swift) and the Windows app (C#) can't, so `bookshelf-ffi` sits
between them and the core:

```
SwiftUI app ──► Swift bindings ─┐
                                ├──► bookshelf-ffi ──► bookshelf-core
WinUI app ───► C# bindings ─────┘
```

`bookshelf-ffi` uses [UniFFI](https://mozilla.github.io/uniffi-rs/). You
mark Rust functions, objects, records and enums for export, and UniFFI
generates matching Swift and C# code (the "bindings"). The apps then call
plain Swift and C# methods, and UniFFI moves the data across.

### Keep this layer thin

Logic belongs in `bookshelf-core`, where all three apps share it and it
is tested. What this layer adds is only the boundary:

- plain records and enums the apps can use,
- checks on what comes in from the apps (ids, dates, folders, sizes),
- errors as sentences ready to show.

### Conventions across the boundary

- **Text offsets are UTF-16 code units.** That is what NSTextView (Mac)
  and RichEditBox (Windows) count in. The core works in characters, so
  the FFI converts both ways. An emoji like 📚 is one character but two
  UTF-16 units, so offsets after it differ. An offset inside a surrogate
  pair counts as the start of that character, and offsets past the end
  count as the end.
- **Calendar dates are `YYYY-MM-DD` strings**, exactly (no time, no time
  zone, four-digit year).
- **Timestamps are Unix milliseconds** (`i64`).
- **Ids are strings.**
- **Line ends are stored as `\n`**, whatever the text view uses (`\r` in
  WinUI's RichEditBox, `\r\n` from a paste).
- **Time zones are passed in** as minutes east of UTC (UTC+2 is 120),
  together with today's date. The core never reads the clock for these,
  so a shelf drawn just before midnight and its refresh agree, and tests
  can pick the day.
- **Errors** are a `CoreError` with a `message` that is a sentence for
  people, ready to show as is ("That name is already taken.").

### Calls are synchronous: make them off the UI thread

Every call waits until it is done. Some wait on the network (searches,
covers, "Update from a source…") or on a slow drive (backups, export).
So the apps never call the core from their UI thread:

- **Mac**: the `JournalWorker` actor (in `BookshelfKit`).
- **Windows**: `JournalService` (in `Bookshelf.Core`), with a one-at-a-
  time queue.

Both run ordinary journal calls one at a time, in the order they were
made, so autosaves land in order. Calls that wait on the network or a
slow drive run beside that queue instead, so a slow source or an
unplugged USB stick never holds up an autosave.

On the Rust side, `Journal` keeps **one database connection behind a
lock**. The lock is only ever held for database steps. Network calls
happen before or after it, never under it. The slow file work (backups,
export) opens a short-lived connection of its own; WAL mode lets it run
next to the shared one.

### How the bindings are generated

Run `scripts/gen-bindings.sh` after changing anything exported from
`bookshelf-ffi` (any file, not just `lib.rs`), and commit what it
writes. CI has a job ("Bindings up to date") that fails if the committed
bindings are out of date.

The script:

1. builds `bookshelf-ffi` (on Linux or macOS; the output doesn't depend
   on the platform, because the generators read the compiled library),
2. runs the pinned Swift generator in `tools/uniffi-bindgen` and copies
   `bookshelf_ffi.swift` into `apple/BookshelfKit/Sources/BookshelfFFI/`,
   and the C header and module map into `apple/BookshelfKit/Headers/`
   (they go into the xcframework built by
   `apple/scripts/build-xcframework.sh`),
3. runs `uniffi-bindgen-cs`, installed once into `target/tools` at an
   exact commit, which writes `windows/Bookshelf.Core/Generated/
   bookshelf_ffi.cs`.

Never edit the generated files by hand. Doc comments on exported Rust
items used to flow into them; the Rust code no longer has those comments,
so the generated files have none either.

The crate is built three ways (`crate-type` in its `Cargo.toml`): `lib`
for the Rust tests, `staticlib` linked into the Mac app, and `cdylib`,
the Windows app's DLL and what the generators read.

**uniffi is pinned to exactly 0.31.0.** That is the version
`uniffi-bindgen-cs` (the C# generator) supports, and the Swift generator
in `tools/uniffi-bindgen` uses the same version. Don't bump it on its
own.

`uniffi.toml` sets the C# side: the namespace `Bookshelf.Ffi`, the
library name `bookshelf_ffi`, and `public` types, so the WinUI app
project can use them from `Bookshelf.Core`.

### Privacy

The same rules as the core apply here. The profile's contact email goes
only to Open Library; every other source is sent nothing but the search
(or an ISBN, a title and an author). The core never logs what anyone
wrote, so nothing personal reaches the apps' logs. An entry that was just
removed is kept inside the core as an opaque object, without a debug
print, so its text can't end up in a log by accident.

### Where to start reading

1. `lib.rs`: the module list, `CoreError` and the free functions.
2. `journal.rs`: the `Journal` object, which is most of the API.
3. `types.rs` and `books.rs`: the records the journal hands out.
4. `docs/api-issue-43.md`: the whole flow for searching sources, adding
   books by hand and editing book details, written for the app authors.

---

## bookshelf-ffi/src/books.rs

Books from many sources, and the user's own (issue #43): the records and
enums for searching the sources (the usual two, Open Library and
Inventaire, and the backups), adding a book by hand, editing a book, and
"Update from a source…". The calls themselves are on `Journal`.

Sources:

- `BookSource`: where a book's details came from: `OpenLibrary` (usual),
  `Inventaire` (usual; open data from Wikidata), `AddedByHand` (no
  source; the user entered the details; never searched),
  `LibraryOfCongress` (a backup: slow, no covers, no ISBN searches),
  `GermanNationalLibrary`, `FrenchNationalLibrary`, `Crossref` (academic
  and research books) and `HathiTrust` (ISBN searches only).
- `book_source_name`: its name for people ("Open Library", "Added by
  hand"). For the pill, use `book_source_pill`.
- `book_source_pill`: the pill's words: "From Open Library", or "Added by
  hand".
- `SourceMarker` / `book_source_marker`: how a source's results are
  marked beside the pill, so the two usual sources can be told apart
  without relying on colour: a filled dot (Open Library), a filled square
  (Inventaire), a ring (the backups), nothing (added by hand).
- `SourceInfo` / `book_sources`: every source to search, for the list of
  sources ("Advanced search", "Search these every time"): which one, its
  name, a line about it ("US library catalogue · slow, up to 30 s · no
  covers"), whether it is one of the `usual` ones (searched every time
  unless the profile picked others), and its marker. Usual ones first, in
  the order results are merged. "Added by hand" isn't listed, as it is no
  source.

Fields and the "edited" note:

- `BookField`: a detail the user can change: title, subtitle, author(s),
  publisher, year (`published_date`, free text, usually a year), pages,
  ISBN, description ("About this book"), cover.
- `book_field_label`: a field's name in a sentence, lowercase except
  "ISBN": "title", "year", "pages", "cover".
- Books are shared by every profile, so an edit shows for all of them,
  and the words name whose it is. Each edited detail belongs to whoever
  changed it last, so a book can have several editors
  (`BookInfo::editors`). Both functions below take the `BookInfo` and
  the id of the profile looking at it (`viewer_user_id`): that profile
  reads "you", another reads that profile's name, and a profile that
  isn't named (it was deleted) reads as nobody, or "someone" beside
  others.
- `editor`: the private helper behind both. It turns the book's
  `editors` into the core's `Editors`: `One` when there is one editor,
  `Many` (each person once, the most recent first) when there are more.
  `None` when nothing is edited.
- `edited_pill`: the book's pill: "Edited by you", "Edited by Sam",
  "Edited", or "Multiple editors". `None` when nothing is edited.
- `edited_line`: the book page's note on the edits, from the book's
  `edited_fields` and `edited_at_ms`: "You changed: title, cover · Dec
  10, 2026", "Sam changed: …", "Sam and you changed: …", "Changed: …".
  The date is the last hand edit's, written as the profile writes
  dates, on the local day (`utc_offset_minutes`, as for
  `Journal::shelf`). `None` when nothing is edited. A bad offset is an
  error even then.

Searching:

- `SearchBy`: what a search looks in: anything (title, author, words, or
  an ISBN on its own), title, author, or ISBN (10 or 13 digits; spaces
  and dashes are fine). Each source maps it to its own search; one that
  can't says so in its status.
- `SourceState`: how one source's part of a search stands:
  - `Searching` ("Searching…"; the Library of Congress often takes half a
    minute),
  - `Found { count }` (some may be listed once with another source's
    copy of the same book),
  - `NothingFound`,
  - `Skipped { reason }`: it wasn't asked because it can't do this kind
    of search ("Needs an ISBN", "Can't search by ISBN"),
  - `Unavailable { message }`: it couldn't be searched (offline, too
    slow, an error), with a sentence ("Crossref is turning requests away
    for now…"); its results are missing.
- `SourceStatus`: one asked source and its state.
- `BookSearch`: a search as it stands: the results so far, merged (best
  match first, the sources taking turns, a book two sources found listed
  once as the fuller copy with its gaps filled from the other), every
  asked source's status in `book_sources` order, and whether every
  source has answered or was skipped.
- `SearchHandle`: a search running in the background, from
  `Journal::start_search`, with one thread per source.
  - `latest`: how the search stands now. Never waits.
  - `next_update`: waits for the search to change, then says how it
    stands. The first call answers at once; each later one when another
    source has answered. `None` once the finished state has been given,
    or after `cancel`. It blocks, so call it in a loop on a worker
    thread. Each request has a timeout (45 seconds at most, for the
    Library of Congress), so it always ends.
  - `is_finished`: whether every source has answered (or was skipped).
  - `cancel`: stops listening. A waiting `next_update` returns `None`,
    and later answers are dropped. A source still being asked finishes
    on its own. (Dropping the handle in the app doesn't cancel anything:
    the threads keep their own reference, finish, and then the handle is
    freed. Nobody is listening by then, so it doesn't matter.)
  - Inside, it keeps a version number bumped on every answer, and the
    version `next_update` last gave, with a lock and a condition
    variable to wake waiters.
- `query`: a search's text, checked not to be too long.

Edits:

- `BookEdit`: the edit form, saved: every field as the form shows it.
  Fill it from the `BookInfo`, change what the user changed, and pass it
  whole to `Journal::edit_book` (or `add_book`). Only fields that differ
  from the book count as the user's edits. Blank text means none. The
  title is required. Pages must be 1 to 100,000. The ISBN must have 10 or
  13 digits (spaces and dashes are fine, and dropped). Line breaks in the
  description are kept.
- `CoverChange`: what to do with the cover: `Keep`, `Remove` (and none is
  filled in later), `FromFile { path }` (an absolute path to the file the
  user picked; a copy is kept and the file is left alone), or
  `FromBytes { bytes }` (an image pasted or dropped from another app).
  Either way it must be a JPEG, PNG, GIF or WebP, at most 20 MB and 40
  megapixels; the type is read from the bytes, not the file name.
- `into_core`: turns the edit into the core's. A picked file is read here,
  outside the journal's lock.

Update from a source:

- `FieldComparison`: one detail of the book next to the source's:
  `current` (for the cover, its image's absolute path), `incoming` (for
  the cover, the image's https URL; show
  `BookComparison::incoming_cover_thumbnail_url` instead), `same` (both
  say the same, spacing aside and an ISBN in either form), `offered`
  (worth a row with a tick box: the source has a value and it differs;
  show only these), `edited` (the book's value is an edit, by this
  profile or another, so ticking it replaces that edit: warn; it was
  called `edited_by_you` before books named their editor), `ticked`
  (whether its box starts ticked: the book has nothing there and it
  isn't an edit; an edit never starts ticked), and `editor` (whose edit
  this field is, for the profile that asked: whoever changed it last;
  `None` when it isn't an edit). Each row has its own editor, so one
  comparison can name several people. `editor` defaults to `None`, so
  older app code still builds.
- `BookComparison`: the book next to a source's best match: `book_id`,
  `source`, `found_title` (the match's title and subtitle, "Halo: New
  Blood", to say which book was found), `fields` (every field in form
  order), `has_changes` (whether any field is offered; if not, the book
  already says everything the source does), and
  `incoming_cover_thumbnail_url` (a small version of the source's cover
  for the cover row; pass it to `Journal::search_thumbnail`). It no
  longer has one `editor` for the whole book: read each field's.
- `EditedBy`: who made an edit, as one profile sees it: `You`,
  `Named { name }` (another profile), or `Someone` (no profile named:
  one since deleted). The core's `Editor`.
- `ReplacedEdit`: one ticked field that is an edit: its `name` as the
  app shows it ("Cover") and `who` made it (the row's `editor`).
- The words for the comparison, written by the core so every app says
  the same, from each row's `editor`:
  - `edit_mark`: the mark on an edited row: "✎ Your edit", "✎ Sam’s
    edit", "✎ Edited".
  - `replace_warning`: the warning, given a `ReplacedEdit` for each
    ticked field that is an edit (from `edits_among`): "This replaces 2
    of Sam’s edits: Cover, Title.", or "This replaces 2 edits by you and
    Sam: Title, Publisher." when the edits are by different people.
    `None` when there are none.
  - `replace_button`: the apply button, given the editor of each ticked
    edit (one per edit, so the list's length is how many are replaced)
    and how many fields are ticked: "Use 3 ticked", "Replace my edit
    and use 2", "Replace 2 edits and use 3" (by different people),
    "Nothing ticked".
  - `replace_tail`: the sentence after the warning, for the same list of
    editors: "What Sam wrote there will be gone, though you can always
    edit it again." Different people read "What was written…".
- `HistoryLine`: one line of a book's history, from
  `Journal::book_history`: `text` ("Sam changed author, cover", "You
  took cover from Inventaire", "You added this book by hand"), `day`
  (the local day, as the profile writes dates) and `at_ms` (when, for
  sorting or grouping).
- `SourceMatch`: a source's best match, kept whole inside the core
  between showing the comparison and applying it, so what's applied is
  exactly what was shown. Get one from `Journal::find_source_match`.
  - `comparison`: the comparison to show.
  - `edits_among`: of the ticked fields, the ones that would replace
    edits (whoever made them), in form order. Warn about these before
    applying.

## bookshelf-ffi/src/help.rs

The help pages: the user manual and the keyboard shortcuts list, from the
same sources as the GTK app's (`manual.rs` and `shortcuts.rs` in the
core), so every app says the same.

- `MANUAL_MD`: the manual, built in from `MANUAL.md` at the top of the
  repo.
- `Manual`: the manual split up: `intro` (the title and opening
  paragraphs, in Markdown), `contents` (the manual's own Contents list)
  and `sections` (every `##` / `###` heading with the Markdown under it,
  in order).
- `ManualEntry`: a line of the Contents: the title, the `anchor` of the
  section it leads to, and whether it's a subsection (indented).
- `ManualSection`: one section: the anchor GitHub gives the heading (so
  Contents links work in the app and on GitHub alike) and the Markdown
  from the heading to the next one (lay it out with `render_markdown`).
- `manual`: the manual for the platform this library was built for: the
  Mac's in the macOS build, Windows' in the Windows build (Linux in the
  tests here). Prefer `manual_for`, which says which one it wants.
- `manual_for`: the manual as one platform's app shows it: the shared
  text plus that platform's own (its keys, menus and folders).
- `Platform`: which app's shortcuts or manual: Linux (GTK accelerators),
  Mac (key combos with ⌘), Windows (key combos with Ctrl).
- `ShortcutGroup`: a titled group of shortcuts ("Writing"), in the order
  shown.
- `Shortcut`: one action ("Bold"), its keys, and other keys that do the
  same, shown after it with "or" between (Windows' Ctrl+Shift+Enter for
  full screen, besides F11). Usually there are none.
- `Accel`: either a GTK accelerator string (Linux, like `<Control>n`, as
  `gtk::accelerator_parse` reads it), or a `KeyCombo` (Mac and Windows).
- `KeyCombo`: a key plus modifier flags, for `NSEvent.ModifierFlags` plus
  key equivalent on the Mac, and `VirtualKeyModifiers` plus `VirtualKey`
  on Windows. `command` is ⌘ on the Mac and never set for Windows;
  `control` is ⌃ on the Mac and Ctrl on Windows; `shift` is Shift.
- `ShortcutKey`: a character (a lowercase letter, a digit or punctuation
  like `,` or `?`), Return, Escape, or a function key 1 to 12. For `?` the
  Shift it needs is implied, not in `shift`: AppKit takes "?" as the key
  equivalent as it is; on Windows it's Shift plus the `/` key (VK_OEM_2)
  on most layouts.
- `shortcuts`: the list for one platform, in the order it's shown. The
  Mac lists its shortcuts in its menus instead, so its list is shorter.

Tests cover: the manual is built in, each platform has its own manual,
and shortcuts per platform.

## bookshelf-ffi/src/journal.rs

The `Journal` object the apps hold: one database connection behind a
lock, the journal's folders, and the book sources' clients. Most of the
API is here.

Every call is synchronous; the apps make them off their UI thread (see
"Calls are synchronous" above). The lock is only held for database
steps. Network calls happen before or after it, and the slow file work
(backups, export) uses a short-lived connection of its own.

Limits:

- `EXPORT_FOLDER` ("Bookshelf summaries"): the folder an export makes
  inside the one the user picked, as in the GTK app, so the files don't
  spill into (say) Documents.
- `MAX_NAME_CHARS` (100): the longest profile name. The name is a label,
  not a place for prose.
- `MAX_QUERY_CHARS` (300): the longest search. No source has anything
  useful to say about a longer one.

Objects:

- `Journal`: one open journal.
- `RemovedEntry`: an entry that was just removed, kept whole (same id,
  dates and text) so `restore_entry` can put it back: the "Undo" on the
  removal notice. Opaque, so what was written stays inside the core. It
  has no debug print, so its text can't end up in a log by accident. It
  offers `summary_id` and `title` (for "Removed “Dune”").

Opening and closing:

- `open_default`: opens (or creates) this platform's journal:
  Application Support on macOS, `%LOCALAPPDATA%` on Windows. A preview
  build has its own.
- `open_at`: opens (or creates) the journal in a folder (an absolute
  path). Tests and previews use this.
- `close`: call it when the app quits. It folds the write-ahead log back
  into the journal file. Safe to call twice, and the journal stays
  usable, so a last autosave after it still lands.
- `data_dir`: the folder the journal lives in.
- `change_token`: a number that changes whenever the journal does, both
  for writes through this object and writes by anything else (a backup,
  another process). A home page can skip rebuilding when it's the same as
  last time. It adds SQLite's `total_changes` (this connection's writes)
  and `data_version` (which moves when others write); both only grow, so
  the sum changes whenever either does. Today's date is up to the app (a
  Reading entry's "day 12" changes at midnight).

Profiles:

- `profiles`: every profile, by name.
- `create_profile`: makes a profile. `email` is optional (blank means
  none). A bad email is refused before anything is made, and the profile,
  its settings and its email are written in one transaction.
- `rename_profile`: names are unique.
- `set_profile_email`: sets or clears (`None` or blank) the contact
  email.
- `delete_profile`: deletes a profile with its settings and entries.
  Books stay, since other profiles may have them, and so do the
  profile's edits to them and their history, which then name nobody
  ("Edited", "Someone changed…"). There's no undo, so the apps ask
  first.

Settings:

- `settings` / `update_settings`: a profile's settings (the profile is
  `settings.user_id`). The update reads and writes under one lock, so the
  settings the apps don't see keep their values.

Shelves and entries:

- `shelf`: one shelf of the home page, laid out. `today` is the local
  date and `utc_offset_minutes` the local offset right now. A Reading
  entry's "day 12" counts from `today`, and an Eventually entry's "Added"
  date is the day it was added at that offset. Each edited book's pill
  words (`ShelfEntry::edited_words`) are worked out under the lock, for
  this profile, from the edit history in one query
  (`history::shelf_editors`); the rows are laid out after the lock is
  let go.
- `entry`: one entry with its book, for the book page and the writing
  page.
- `existing_entry`: the profile's latest entry for a book, if it has one:
  after picking a search result, "open my entry" or "read it again".
- `add_to_shelf`: puts a saved book on one of the profile's shelves,
  dated today (local): Reading starts today, Finished finishes today,
  Eventually has no dates. An unknown profile or book is "not found",
  rather than a foreign key error. Returns the new entry's id.
- `set_dates`: sets or clears when reading started and finished
  (`YYYY-MM-DD`). Finishing before starting is refused. The entry moves
  shelf to match, and the result says where it is now. The text is kept.
- `save_body`: saves the writing page's text (autosave, and Save now),
  with line ends stored as `\n`. Returns the word count.
- `rescue_body`: the last resort when `save_body` fails. It writes the
  text to `<data dir>/recovery/<title>-<time>.md` so it isn't lost, and
  returns that file's path to tell the user.
- `read_again`: logs another reading of the entry's book: a new entry on
  the Reading shelf, started today. Returns its id.
- `remove_entry`: removes an entry right away. Keep the result to offer
  "Undo" with `restore_entry`.
- `restore_entry`: puts a removed entry back exactly as it was. Restoring
  one that's already back does nothing, so a double-clicked Undo is
  harmless.

Book sources:

- `search_books`: searches the sources (network calls; nothing is saved)
  and waits for every one, then merges what they found. With `sources`
  empty it uses the profile's "search these every time" list. `by` says
  what to look in; a source that can't do that kind of search is skipped
  and says so in its status. If some sources fail, the others' results
  come back and each status says why; only if every asked source fails is
  it an error (a `Network` one, the first one's). The Library of Congress
  can take half a minute, so to show results as each source answers, use
  `start_search`.
- `start_search`: the same search, in the background, with one thread
  per source. It returns a `SearchHandle` at once; follow it with
  `next_update` or `latest`, so results and each source's status
  ("Searching…", "Found 12", "Needs an ISBN", "Couldn't connect…") show as
  they change. Every source failing isn't an error here: each status says
  why.
- `search_sources` / `set_search_sources`: the sources this profile
  searches every time: the usual two (Open Library, Inventaire) unless it
  picked others, in `book_sources` order. Saving needs at least one;
  "Added by hand" is ignored. The usual two are saved as "no choice", so
  the profile follows them if they ever change.
- `search_thumbnail`: a search result's small cover (its
  `thumbnail_url`, or a comparison's `incoming_cover_thumbnail_url`): the
  image bytes (about 130 to 180 pixels wide, checked to be a picture of a
  sensible size: a JPEG or PNG from Open Library, a WebP from
  Inventaire), or `None` if the source has no cover. Only the sources'
  own image hosts are asked; any other URL is refused. It's a network
  call made without the journal's lock: call it off the UI thread, a few
  at a time (more wait their turn). Answers are kept in memory while the
  journal is open.
- `search_cover_thumbnail`: an Open Library result's cover by its
  `cover_id`. Kept for the apps that use it; new code should use
  `search_thumbnail`, which also shows Inventaire's covers.
- `save_search_result`: saves a picked result (from any source) as a book
  (the same book again if it was saved before), fetching its description
  and downloading its cover, both over the network without the lock.
  Neither failing fails the save. A result that already has its
  description asks for nothing, and no cover URL means no request. Add
  the book to a shelf with `add_to_shelf`, after checking
  `existing_entry`.

Editing a book:

- `book`: one saved book, as it is now. Every call that hands out a
  `BookInfo` also reads, under the lock, who last changed each edited
  field (from the edit history) and those profiles' names.
- `edit_book`: saves the edit form for a profile (`user_id`, the profile
  making the edit). Each field that differs from the book becomes an edit
  (`BookInfo::edited_fields`), dated now, and nothing fetched later
  replaces it on its own. The edit history records this profile and the
  fields it changed, so those fields name this profile, and fields it
  didn't touch keep naming whoever changed them before. A book whose
  edits are by more than one profile reads "Multiple editors". Saving
  the form unchanged changes nothing and records nothing.
  The whole edit is refused (`Invalid`, with a sentence to show) for a
  blank title, a field that's too long, a page count outside 1 to
  100,000, an ISBN without 10 or 13 digits, or a cover that isn't a
  JPEG, PNG, GIF or WebP of at most 20 MB and 40 megapixels. A new cover
  gets a new `cover_path`. Books are shared, so the edit shows for
  every profile, with the editor's name for the others. A description
  typed here never carries Wikipedia's credit. A picked cover file is
  read, checked and copied in without the lock.
- `add_book(user_id, edit)`: adds a book by hand for a profile, with the
  same fields, checks and cover rules as `edit_book` (a title is
  required). Its source is `AddedByHand` (the pill reads "Added by
  hand", with no marker), with an id of its own. Every field is the
  user's own, so it isn't shown as edited (`edited_fields` is empty).
  The edit history records that this profile added it. "Update from a
  source…" works for it, by its ISBN or its title and author, and never
  ticks what the user entered: those fields count as edits by whoever
  added them, until a source's value replaces them. Add it to a shelf
  with `add_to_shelf`.
- `find_source_match`: "Update from a source…", step one: a source's best
  match for a saved book (one added by hand too), compared field by
  field (the core's `compare_for`). From the book's own source the match
  is looked up by its id; otherwise, or if that finds nothing, by its
  ISBN, then its title and author (all any source but Open Library is
  ever sent). `None` if the source has no match. `AddedByHand` is no
  source, so it's `Invalid`. Each field's `editor` is worked out for
  `user_id`, so the words say "your" or the other profile's name. The
  network calls are made without the lock; call it off the UI thread.
- `apply_source_match`: step two: takes exactly the ticked fields from
  the match and returns the book as saved. The edit history records
  `user_id` as the profile that took them, and from which source. A
  field taken stops being an edit (warn first with
  `SourceMatch::edits_among`); once no edit is left, the book has no
  editors. A description taken keeps where it
  came from, so it carries Wikipedia's credit only if it is Wikipedia's.
  The book's source and id stay as they were. A ticked cover is
  downloaded first, without the lock; if it can't be had, nothing is
  applied and the error says why. If the database step fails after the
  download, the downloaded file is deleted again.
- `book_history`: a book's edit history for a profile (`user_id`, so
  its own changes read "You"), newest first, as `HistoryLine`s: every
  hand edit, update from a source and add by hand, with who and which
  fields. Days are written in `date_format` on the local day
  (`utc_offset_minutes`). A deleted profile's changes read "Someone". A
  book that doesn't exist is `CoreError::NotFound`.
  Edits made before journals kept a history show as one line per book.

Data:

- `backup_status`: where backups go and the newest one's date. It uses
  its own connection, not the journal's lock, because the backup folder
  may be on a slow drive.
- `set_backup_folder`: keeps backups in a folder (an absolute path to an
  existing folder) from now on, or in the default folder again with
  `None`. Follow it with `back_up_now` so the new place has a copy right
  away.
- `back_up_now`: makes today's backup if there isn't one yet, and drops
  all but the newest few. Returns the new file, or `None` if today's was
  already made. It uses a connection of its own, never the journal's
  lock, so call it at startup without holding anything up.
- `export_markdown`: writes each of the profile's entries as a Markdown
  file into a "Bookshelf summaries" folder inside a picked folder (an
  absolute path to an existing folder). Files already there are never
  overwritten. It uses its own connection, so writing to (say) a USB
  stick doesn't hold up the journal.

Helpers:

- `conn`: takes the lock. A panic while holding the lock leaves the
  connection itself fine, so a "poisoned" lock is used anyway.
- `own_connection`: a short-lived connection for work that waits on slow
  files.
- `client_for`: the sources' clients, with the profile's email for Open
  Library (never any other source). The lock is held just long enough to
  read the email.
- `search_setup`: a search's clients and sources (those asked for, or
  the profile's own), read under one lock.
- `local_today`: today's date where the user is. chrono asks the system
  for the time zone on macOS and Windows.
- `unix_newlines`: `\r\n` and a lone `\r` become `\n`. Text without a
  `\r` is passed through untouched, without a copy.

## bookshelf-ffi/src/journal_tests.rs

The journal as the apps use it, end to end, without the network.

Books are added from a `SearchResult` that already has a description,
and has no ISBN and no `cover_url`. Saving a result only asks its source
for a description when it has none, only looks up an ISBN when there is
one, and only downloads a cover when there's a URL, so nothing is
fetched. Other network calls in these tests are ones the code refuses
before sending (a URL that isn't https, a cover host that isn't a
source's, a blank search).

The tests are grouped like the API: opening (absolute folders, a newer
journal refused with its numbers, `close` twice, the change token moving
with writes on another connection, the default folder), profiles (with
and without email; a bad email makes nothing; renaming and deleting; ids
checked at the door), settings (round trips through the enums, stored as
the strings the GTK app reads; values from a newer version read as the
defaults; refusing what Settings can't produce), shelves (adding books,
saving twice, search results checked, the shelf view with dates, day
counts, "Added" dates and shelf search), entries (dates validated and
moving the entry, line ends, recovery, reading again, removing and
restoring), data (backups in the default and a chosen folder, a chosen
folder that goes away pausing backups, export never overwriting), and
issue #43 (every book knowing its source, hand edits showing everywhere,
a source match ticking gaps and applying only what was picked, the
sources listed with notes and markers, picking sources per profile, a
search in the background reporting each source, adding a book by hand
(and its history line), another profile's edit naming them on the pill,
the changed line and the shelf card until that profile is deleted, then
"Edited", and two profiles' edits making "Multiple editors" on the pill
and the shelf card, "Sam and you changed: …", a history newest first,
and the mixed-editor warning and button).

## bookshelf-ffi/src/lib.rs

The crate's root: the module list, the error type and a few free
functions.

- `uniffi::setup_scaffolding!()`: UniFFI's setup for the whole crate.
- `CoreError`: errors as the apps see them. Every `message` is a
  sentence for people, ready to show as is.
  - `Database`: the journal file couldn't be read or written.
  - `Network`: a book source (Open Library, Inventaire, a backup)
    couldn't be reached, or answered with an error.
  - `Io`: a file or folder couldn't be read or written.
  - `NotFound`: no such profile, entry or book (it may have just been
    deleted).
  - `Invalid`: something passed in was refused: a blank or taken name, a
    bad email or date, a folder that isn't one.
  - `NewerJournal`: the journal was made by a newer Bookshelf, with a
    format (`found`) newer than this one understands (`supported`). Ask
    the user to update.
  - Each core error maps to one of these, with `user_message` as the
    sentence.
- `query_terms`: the words of a shelf search, lowercased. No words means
  no search.
- `matches`: whether a shelf entry matches a search: every word of
  `terms` appears somewhere in its `haystack`, in any order.
- `validate_email`: checks an email as typed: `None` for blank, the
  trimmed address if it's usable, or an `Invalid` error to show under the
  field.
- `display_path`: a path for people, with the home folder shown as `~`
  (`home` is the user's home folder, if the app wants that).
- `core_version`: the core's version, so an app can show what it's
  running on.

Tests cover: errors as sentences, the newer-journal error, the search
helpers, emails, paths for people, and the version.

## bookshelf-ffi/src/logging.rs

Sends the core's log messages to the app: `os.Logger` on the Mac, a log
file on Windows. Only Bookshelf's own warnings and notes are passed on
(not the HTTP and TLS crates'), and the core never logs what anyone
wrote, so nothing personal reaches a log.

- `LogLevel`: `Error` (something failed), `Warn` (something went wrong
  but was worked around, say a cover that didn't download), `Info` (a
  note).
- `Logger`: a trait the app implements. `log` gets one message and its
  `target` (the part of the core it came from, like
  `bookshelf_core::backup`). It is called on whatever thread the core is
  working on, sometimes while the journal is busy, so it must be quick and
  must **never call back into the journal**.
- `set_logger`: sends log messages to the app's logger from now on. Call
  it once at startup; calling again replaces the logger. Only the first
  call installs the bridge, because the `log` crate allows one logger per
  process.
- `deliver`: hands one message to the app. A logger that throws must not
  turn a logged warning into a failed call, so a panic is caught and the
  message is dropped instead.

Tests share one process-wide logger, set once for every test that checks
a message. They cover: only our messages reach the app, messages arrive,
and a failing logger is harmless.

## bookshelf-ffi/src/look.rs

The look of the app and the writing page: accent colours, the page's
measurements, the prompts on an empty page, the word count and the
autosave delay. Shared so every app looks and behaves the same.

- `Accent` / `accents`: the accent colours offered in Settings, the
  default (blue) first. Each has a name ("Teal", for accessibility
  labels) and a `#rrggbb` value.
- `AccentPalette`: everything an app paints with one accent, as
  `#rrggbb`: `bg` (filled things: suggested buttons, the selected swatch,
  switches), `fg` (text and icons on `bg`: near-black on light accents,
  else white), `text` (the accent as text on the window background,
  lightened in dark mode and darkened in light mode so it reads), and
  WinUI's six shades: SystemAccentColorLight1 to 3 (25%, 50%, 75% toward
  white) and Dark1 to 3 (the same toward black).
- `accent_colors`: the shades of an accent for a light or dark window.
  Anything that isn't a `#rrggbb` colour gets the default blue's.
- `PageLayout` / `writer_layout`: the writing page's measurements for a
  profile's settings, in pixels at 96 to the inch: the widest the text
  column gets (the reading page uses it too), the space between the
  wrapped rows of one paragraph line, the space below each line, and the
  writing size.
- `prompts`: questions shown on an empty writing page, one per line,
  depending on the entry's shelf.
- `word_count`: words are whatever sits between spaces, Markdown marks
  included. The same count as `SaveResult.words`.
- `autosave_ms`: how long typing has to pause, in milliseconds, before
  the writing page saves.

Tests cover: accent choices and shades, the layout following the
settings, and the writing page's words.

## bookshelf-ffi/src/text.rs

The writing page's text logic: Markdown highlighting, the formatting
bar's edits, the list keys, and Markdown laid out as blocks for the
reading page. **All offsets are UTF-16 code units**, as NSTextView and
RichEditBox count. The rules themselves live in the core's `text/` and
`render.rs`; this file converts types and offsets.

- `StyleKind`: what a highlighted span is: a whole `# Heading` line,
  `**bold**`, `*italic*`, a whole `> quote` line, `` `code` ``,
  `~~struck~~`, or `Syntax` (the Markdown marks themselves, `**`, `#`,
  `- `, shown dimmed).
- `StyleSpan`: a kind, and where it starts and ends (exclusive).
- `markdown_spans`: highlighting for the writing page. Each line is
  highlighted on its own, so after an edit only the lines it touched need
  restyling.
- `FormatAction`: a formatting button: bold, italic, strike, code, link
  (`[text](url)`), heading (`#` to `######`, pressing the same level
  again removes it; levels outside 1 to 6 are taken as the nearest),
  quote, bullets, numbered.
- `TextEdit`: one button or list key press: replace `start..end` with
  `replacement` (as one undo step), then select
  `new_sel_start..new_sel_end` in the edited text (equal: just place the
  caret).
- `format_edit`: what pressing a button does to the text with a
  selection (equal: just the caret). `None` means leave the text and
  selection alone (for example, only spaces selected). Offsets past the
  end count as the end.
- `format_expands_to_word`: whether, with nothing selected, a button acts
  on the word around the caret. The app finds that word with its own word
  rules and passes it in as the selection. Line actions just take the
  caret's line.
- `ListKey`: a key the lists answer to: Enter (the next item, or the end
  of the list on an empty one; never Shift+Enter, which is always a plain
  line break), Tab (nest the items under the one above), Shift+Tab
  (un-nest them). Only these, with no other modifiers, and never while
  an input method is composing.
- `list_key_edit`: what pressing a list key does. `None`: not a list key
  here, so the key does what it always does. An edit that replaces
  nothing with nothing: the key was the list's but there's nothing to do,
  so swallow it and leave the text alone.
- `Block`: Markdown laid out for reading. The model is flat: lists are
  items with a depth. `Heading` (level 1 to 6), `Paragraph` (a blank line
  follows), `ListItem` (its depth, marker, the text right after the
  marker, and whether a blank line follows, as in a loose list),
  `ItemText` (more of an item's text after a block inside it; rare),
  `ListEnd` (depth 0 means the whole list is over), `CodeBlock` (as
  written, usually ending in a newline), `Html` (raw HTML, shown as text,
  never as HTML), and `Rule`. `ListEnd`, `ItemText` and empty runs exist
  for the GTK app's exact spacing; other apps may ignore them.
- `ListMarker`: a bullet (`•`), or a number (`3.`; a numbered list counts
  up from its first number).
- `Run`: a stretch of text with one set of styles, outermost first, in
  the order they were written. A newline in its text is a line break the
  writer typed. It may be empty.
- `RunStyle`: bold, italic, struck through, or inline code (always
  innermost). It isn't called `Style` because WinUI already uses that
  name.
- `render_markdown`: Markdown laid out as blocks, for the reading page.
  HTML is never interpreted: it comes through as the text that was typed.

Tests cover UTF-16 offsets for highlighting, format edits and list keys
(an emoji is two code units), which actions take the word, Markdown as
blocks, and bullets and italics.

## bookshelf-ffi/src/types.rs

The records and enums the journal hands the apps, and how they map to
and from the core's own types.

Helpers:

- `count`: a count as the apps see it (`u32`). Nothing comes near the
  limit, but a count never wraps around if it did.
- `path_string`: a path as text. Bookshelf's own paths are always valid
  Unicode on macOS and Windows.
- `cover_file`: a book's cover file as an absolute path, if it has one.
  The file may have been deleted since; apps show no cover then.
- `Channel`: which build is running: `Stable` (the released app) or
  `Preview` (a test build with a journal of its own, so trying one out
  never touches the real one).
- `Profile`: one person's shelves: id, name (on the "Who's reading?"
  page; unique), and an optional contact email, sent to Open Library with
  searches as it asks of API users (always a valid address when set).

Settings enums:

Settings are stored in the database as short strings (the schema the GTK
app shares), but the apps see enums. The `stored_enum!` macro makes each
enum with its stored strings, and a value it doesn't know (hand-edited,
or from a newer version) reads as the default.

- `Shelf`: one of the three shelves on the home page, which follows from
  a book's dates: `Reading` (started, not finished), `Finished`, or
  `Eventually` (not started yet).
- `Theme`: `System`, `Light`, `Dark`.
- `HeadingFont`: the typeface of titles and headings: Source Serif or the
  system's sans-serif.
- `WritingFont`: the typeface of the writing page: iA Writer Duo
  (monospace, bundled with the app), Source Serif, the system's
  sans-serif, or the system's monospace.
- `LineSpacing`: tight, normal ("Comfortable"), or airy.
- `PageWidth`: narrow (600 px), medium (720 px), wide (900 px).
- `DateFormat`: "Sep 20, 2026", "09/20/2026", "20/09/2026" or
  "2026-09-20". The core writes dates with it (in shelf lines, for one);
  the apps use it for their date pickers.
- `WeekStart`: Sunday or Monday first, in date pickers.

Records:

- `ProfileSettings`: one profile's settings. Read them with
  `Journal::settings`, change any field, and pass the whole record to
  `Journal::update_settings`. Fields: the profile, theme, accent (any
  `#rrggbb`), heading font, writing font, writing size (10 to 28 points,
  the GTK app's bounds), line spacing, page width, `focus_default`
  (whether the writing page opens in focus mode),
  date format, week start, and the home page's opening shelf
  (`start_shelf`).
  - `validate`: refuses what the GTK app's settings page can't produce: a
    size out of range, or an accent that isn't a colour.
  - `apply_to`: copies the settings over the stored ones, leaving the
    fields the apps don't see (language, time format, time zone) as they
    were.
  - `to_stored`: the core's settings, for the parts that only need the
    page's look (`writer_layout`); fields the apps don't see are the
    defaults.
- `SearchResult`: a book found by a search, not saved yet. Pass it back
  to `Journal::save_search_result` to keep it.
  - `source`: where it was found; show it as a pill ("From Inventaire",
    `book_source_pill`) with its marker (`book_source_marker`).
  - `external_id`: the source's id: Open Library's key (like
    `/works/OL45804W`), an Inventaire entity (like `wd:Q190192`), a
    catalogue's record number, or a DOI (Crossref).
  - title, subtitle, authors (comma-separated), one ISBN, the first
    publisher, the year it was first published, the typical page count.
  - `description`: the long description. Open Library's results don't
    have one; it's fetched when the book is saved.
  - `cover_url`: an https link to the cover. The cover is downloaded when
    the book is saved, and one is sometimes found then for a result
    without (another Open Library edition's, or Inventaire's for its
    ISBN). The library catalogues have no covers.
  - `thumbnail_url`: a small cover for the list; pass it to
    `Journal::search_thumbnail`. `None`: no cover to show.
  - `cover_id`: Open Library's id for its cover (Open Library results
    only). Older apps pass it to `search_cover_thumbnail`; use
    `thumbnail_url` instead, which works for every source.
  - `edition_key`: the edition that matched the search (like
    `/books/OL7353617M`), if Open Library named one. The title, subtitle,
    ISBN, publisher and cover are that edition's where it has them.
  - `description_from`: where the description came from, when it isn't
    `source` (it was filled from another source's copy of the same book).
    Pass it back unchanged: it decides whether the saved book shows
    Wikipedia's credit. It defaults to `None`, so older app code still
    builds.
  - `validate`: a result coming back from an app is checked. The longest
    title or key accepted is 2,000 characters; the sources' own fields are
    clipped well below this.
- `BookInfo`: a saved book. Books are shared by every profile; entries
  are not. It has the details, the cover's absolute path (a new cover
  always has a new path, so an image cached by path is never stale),
  where its details came from ("From Open Library"), `is_edited` (any
  detail is a hand edit; `edited_pill` words it), `edited_fields` (in
  form order; nothing fetched later replaces them unless the user picks
  it), `edited_at_ms` (when one was last changed, `None` when nothing is
  edited; `edited_line` writes both out), `editors` (whose the edits
  are, a `BookEditor` per profile, the most recent first; empty when
  nothing is edited; it replaces the old `edited_by` and
  `edited_by_name`), and `description_credit` (the line to show under
  the description, "Description from Wikipedia (CC BY-SA)", only when
  the text is Wikipedia's; else `None`).
  - `load`: fills `editors` from the edit history: for each edited
    field, the profile that changed it last
    (`history::current_editor_ids`), with its name looked up. It also
    sets `has_history`: whether the book has any history at all
    (`history::has_changes`). That's true for a book added by hand, and
    for one whose edits were all replaced by a source, even though
    `is_edited` is false. The apps show "Edit history…" by it.
- `BookEditor`: one profile whose edits a book has: `user_id` (`None`
  when that profile was deleted) and `name` (`None` when there is no
  profile to name). Pass the `BookInfo` to `edited_pill` and
  `edited_line` rather than wording these yourself.
- `EntryDetail`: one entry, a profile's reading of a book with what they
  wrote: its id (a "summary" in the database), the profile, the book, the
  start and finish dates, days from start to finish (when both are set),
  the Markdown text with `\n` line ends, its shelf (from its dates), and
  when it was made and last changed.
- `ShelfView`: one shelf of the home page, ready to draw: its rows (year
  headings on the Finished shelf, and entries, in order), the number of
  books, the books finished this calendar year (Finished shelf only, else
  0), and the line under the heading ("12 books · 3 this year").
- `ShelfRow`: a year heading ("2026 · 12 books": the year, the books
  finished that year, and the label) or an entry.
- `ShelfEntry`: one book on a shelf: the entry's and book's ids, title,
  author, cover path, the dated line ("Finished Sep 5, 2026 · 10 days"),
  the excerpt, what to show when the excerpt is empty ("Nothing written
  yet."), the haystack for the shelf search (pass it to `matches` with
  the search's `query_terms`), whether any detail is a hand edit (the
  card's pencil badge), and `edited_words` (the same words as
  `edited_pill`, for the profile whose shelf it is: "Edited by you",
  "Edited by Sam", "Edited", "Multiple editors"; `None` when nothing is
  edited).
- `SaveResult`: the word count of what was saved, for the status line.
- `BackupStatus`: the backup folder (absolute), whether the user chose
  it, whether it's there right now (a chosen folder on an unplugged drive
  isn't, and backups wait until it's back), the newest backup's date, and
  how many daily copies are kept.
- `ExportResult`: how many Markdown files were written, and the folder
  they're in (to offer to open it).

## bookshelf-ffi/src/validate.rs

Checks on what the apps pass in, before it reaches the core.

- `id`: ids are UUIDs (made by the core, or by the old Rails app).
  Anything else can't name a row, so it's refused before it reaches a
  query. The check itself allows up to 64 ASCII letters, digits and
  dashes.
- `date`: a calendar date written `YYYY-MM-DD`, exactly: no time, no
  time zone, a four-digit year, and a real day.
- `optional_date`: the same, where `None` clears the date.
- `utc_offset`: the local offset from UTC, in minutes east (UTC+2 is
  120). Real offsets run from -12 to +14 hours; the check accepts up to
  18 hours either way.
- `existing_dir`: a folder the user picked: an absolute path to a folder
  that exists.
- `absolute_file`: a file the user picked: an absolute path to a file
  that exists.
- `absolute`: where the journal lives: an absolute path. It's created if
  needed.

Tests cover ids, dates, offsets and folders.
