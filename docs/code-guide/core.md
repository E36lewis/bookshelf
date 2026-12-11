# Code guide: bookshelf-core

This guide is for people who are new to the code. It explains what each
part of the shared Rust core does, and why some of it looks the way it
does. It was written from the comments that used to live in the code, so
the reasons behind the code are kept here.

## How it fits together

`bookshelf-core` is the heart of Bookshelf. It holds everything the three
apps share:

- the journal database (SQLite) and its tables,
- the places to find a book (Open Library, Inventaire and five backup
  sources),
- cover images on disk,
- the text logic of the writing page (highlighting, the formatting bar,
  the list keys, Markdown for reading),
- the words and numbers the apps show (shelf lines, prompts, shortcuts,
  the manual, accent colours).

There is no UI code in here. Three programs use the core:

- the Linux app (`bookshelf-app`, GTK) calls it directly,
- the terminal tool (`bookshelf-cli`) calls it directly,
- the Mac and Windows apps reach it through `bookshelf-ffi` (see
  [bridge.md](bridge.md)).

Because all three apps use the same core, they say the same words, count
the same way and store the same data. When behaviour should change in
every app, change it here first.

### How data flows

A typical "add a book" goes like this:

1. The user types a search. `sources.rs` asks every picked source at once
   (each source has its own client file, like `openlibrary.rs`). Each
   answer is checked and clipped, then all answers are merged into one
   list.
2. The user picks a result. `service.rs` asks the result's own source for
   what a search doesn't give (a description, a better cover), then saves
   the book with `models.rs`.
3. The cover is downloaded by `covers.rs` and recorded in the database.
4. The user puts the book on a shelf and writes about it. The writing
   page uses `text/` for highlighting and editing, and `models.rs` to
   save the text.
5. The home page asks `present.rs` how to show each shelf.

One rule runs through all of this: **network steps never touch the
database, and database steps never wait on the network.** The Mac and
Windows apps share one database connection behind a lock, and this rule
means a slow book source never blocks a save.

### Threading

A `rusqlite::Connection` can move between threads but can't be shared
by two threads at once. The GTK app and the CLI give each worker thread
its own connection by calling `db::open`. The Mac and Windows apps share
one connection behind a lock (see the bridge guide). Either way, WAL mode
lets several connections to the same file work side by side safely.

All the network clients are "blocking": a call waits for the answer. Call
them from a worker thread, never from a UI thread.

### Privacy and safety rules

These rules matter in many files, so here they are in one place:

- **The profile's email goes only to Open Library.** It is put in the
  User-Agent header, as Open Library asks of API users. No other source
  ever sees it.
- **No accounts and no API keys** for any book source.
- **Every answer from a source is untrusted.** Ids are checked before
  they go into a request. Every text field is clipped to a sane length.
  Images come only over https from the source's own image host.
- **https only**, everywhere. Redirects are followed only to https (and,
  for the backup sources, only within the source's own site).
- **Size caps** on everything read from the network or from a picked
  file: answers, images, image pixel counts.
- **Never log what someone wrote.** Logs end up in bug reports.
- **Files are private to the user**: the data folder is `0700`, backups
  are `0600` (or an owner-only access list on Windows).

### Where to start reading

1. `lib.rs`: the list of modules.
2. `db.rs`: the tables, and how the schema grows.
3. `models.rs`: the main types (`User`, `Book`, `Summary`) and their
   queries.
4. `sources.rs`, then `openlibrary.rs`: how books are found.
5. `service.rs`: how a picked book gets saved.

The tests sit at the bottom of each file, in a `tests` module. They need
no network: the source tests read real recorded answers from
`tests/fixtures/`.

---

## bookshelf-core/src/backup.rs

Daily safety copies of the database. Each copy is named
`bookshelf-<journal id>-YYYY-MM-DD.sqlite3`.

The journal id is random, made once per journal, and stored inside the
journal. So if two computers share one backup folder, neither ever
mistakes the other's copies for its own.

Backups go in `<data dir>/backups` unless the user chose another folder
(say a USB drive or a synced folder, so one failed disk doesn't take
both). The choice is for the whole app, not per profile, because a backup
holds every profile.

To restore a backup: quit Bookshelf, delete `bookshelf.sqlite3-wal` and
`bookshelf.sqlite3-shm` from the data folder if they are there, then copy
the backup over `bookshelf.sqlite3`.

- `KEEP`: how many daily copies to keep (7).
- `journal_id`: this journal's id, 8 hex characters, made the first time
  it's needed. The id becomes part of a file name, so a stored id that
  isn't plain letters and digits (hand-edited, or damaged) is replaced
  rather than used. Longer ids from a later version still pass.
- `latest`: the date of this journal's newest backup in the current
  backup folder, if any.
- `folder` / `set_folder`: where backups go, and whether the user chose
  that folder. `None` means the default folder again.
- `daily`: makes today's copy if there isn't one yet, then removes all
  but the newest `KEEP`. Returns the new file, or `None` if today's copy
  already existed.
- How a copy is made (`daily_with`):
  - A chosen folder that is gone (drive unplugged) is an error. It is
    never re-created, because that would quietly put backups somewhere
    nobody looks.
  - The copy is written under a `.part` name and renamed at the end, so a
    crash midway never leaves something that looks like a good backup. A
    `.part` left from an interrupted run is removed first.
  - The file is created empty and made private *before* `VACUUM INTO`
    fills it, so the copy is never readable by others, even for a moment.
    On a FAT or exFAT USB stick there are no permissions to set; a backup
    there still beats none, so that failure is only logged.
  - The private step is passed in as a function so tests can make it
    fail.
- `make_private`: mode `0600` on Unix; on Windows an access list with
  just the user and SYSTEM (see `winacl.rs`).
- `prune`: removes all but the newest copies. It is never an error:
  today's copy is already safe, and an old copy that can't be deleted yet
  (on Windows a sync client or virus scanner may have it open) is just
  tried again next time. Only the file name is logged, never the full
  path, which would show the user's name.
- `list`: this journal's backups in a folder, newest first. Only files
  named exactly like ours, with our id, are counted, so nothing else in a
  chosen folder (including another computer's backups) is ever touched.
  Names sort by date because the dates are ISO.
- `date_of`: reads the date from a backup's name. It insists on exactly
  `YYYY-MM-DD`; chrono alone would also accept `2026-1-5`.

Tests cover: one copy a day and pruning, a damaged id never reaching a
path, an old copy that won't delete, a folder that refuses permissions,
and an unplugged chosen folder.

## bookshelf-core/src/bnf.rs

The French National Library (Bibliothèque nationale de France), one of
the backup sources. It uses the library's SRU catalogue search, and asks
for answers as Dublin Core records (simple: a title, creators, a
publisher, a date, identifiers). No key, no account, no covers.

Privacy: it is sent the search (as a CQL query) and nothing else.

- `FrenchNationalLibrary`: the client. Blocking, so call it from a worker
  thread. Cheap to clone.
- `cql`: builds the CQL query in the catalogue's own indexes, limited to
  printed books (`bib.doctype any "a"`). Returns `None` for an ISBN
  search whose text isn't an ISBN. Search text goes through
  `fetch::cql_term`, so it can never add to the query.
- `parse`: reads the books from an SRU answer. An answer that holds a
  diagnostic (the catalogue couldn't read the search) is an error.
- How a record is read: the title field looks like "Dune / Frank
  Herbert" (the title, then who is responsible), with any subtitle after
  " : ". The publisher looks like "Ace (New York)": the publisher, then
  the place.
- `is_ark`: record ids are ARKs under the library's own number, like
  `ark:/12148/cb46866978s`, and are checked to be letters and digits.

Tests use the catalogue's real answers (December 2026): a title and
author search, an ISBN, and a query it couldn't read.

## bookshelf-core/src/covers.rs

Cover image files on disk, in the `covers` folder.

- `MAX_COVER_PIXELS` (40 megapixels): the most pixels a cover may have.
  A small file can still decode to gigabytes. Refusing at download time
  protects every app, not just the one that checks when it draws. (The
  GTK app's `load_cover` has the same cap.) Exactly 40 megapixels is fine;
  one row more is not.
- `MAX_USER_COVER_BYTES` (20 MB): the largest image file the user can
  pick as a cover. Room for a photo from a phone.
- `download`: downloads a cover as `<book_id>.<ext>`. Returns the bare
  file name to store in `books.cover_path`, or `None` if the image host
  had nothing.
- `download_new`: downloads a cover that replaces one a book already
  has, under a name of its own (`<book_id>-<random>.<ext>`). The old file
  stays until the database has the new name, and no app shows the old
  image from a cache.
- `store_new`: saves an image the user picked (or one from
  `download_new`) as a book's new cover, under a new name. The bytes must
  be a JPEG, PNG, GIF or WebP of a sane size. The type comes from the
  bytes, never from a file name.
- `read_image_file`: reads a file the user picked, refusing one over
  `MAX_USER_COVER_BYTES`. What it holds is checked later by `store_new`.
- `remove`: deletes a cover file the book no longer uses. A failure is
  only logged; a stray file is harmless.
- `check_book_id`: the book id becomes a file name, so it must not be
  able to name a path.
- `check_size`: reads only the file's header to find the type and the
  size, and refuses anything that isn't an image or has more than the
  allowed pixels.
- Saving is atomic: bytes go to `<name>.part` and are renamed into place,
  so a crash or full disk never leaves half a cover where the app looks.

Tests cover: a cover saved whole under its book id (and a new download
replacing the old file), oversized covers refused, and only images kept.
The tests build just the start of a PNG (signature and header chunk),
which is all a size check reads.

## bookshelf-core/src/crossref.rs

Crossref, a backup source for academic and research books. It uses
Crossref's public works API, books only. No key, no account, no covers.

Crossref asks clients to send a `mailto` (its "polite pool"). Bookshelf
never sends the profile's email: requests go anonymously, which Crossref
allows. It is slower that way, and Crossref turns some requests away when
busy (the error then says so).

Crossref's search ranks loosely, so only results whose title and authors
(or editors) hold every word searched for are kept, as with Inventaire.

- `Crossref`: the client. Blocking, cheap to clone.
- `SELECT`: the parts of a work we ask for. Asking for only these keeps
  answers small.
- `params`: a search's parameters: `query.bibliographic` (titles and the
  like), `query.author`, or an `isbn:` filter, always limited to books.
  `None` for an ISBN search whose text isn't an ISBN.
- `parse`: the books in an answer, keeping only those that hold every
  word of a text search.
- `is_doi`: DOIs (used as the book's id) are checked: `10.`, a registrant, `/`, and
  a suffix, with no spaces or control characters, of a sane length.

Tests use Crossref's real answers (December 2026). Its search for "deep
learning goodfellow" found three books by other Goodfellows, none about
deep learning, and all are dropped. Unfiltered, they are books, and the
first has editors but no authors.

## bookshelf-core/src/db.rs

Opens the journal database and keeps its schema up to date.

- `open`: opens (or creates) the file, turns on WAL mode and foreign
  keys, waits up to 5 seconds on a busy database, then runs any
  migrations still needed.
- `open_in_memory`: the same for tests, in memory.
- `MIGRATIONS`: the schema, as an ordered list of SQL steps. The index
  plus one is the schema version, stored in `PRAGMA user_version`. **Never
  edit an existing step; only add a new one at the end.** The steps so
  far:
  1. The first schema, ported from the old Rails app (UUIDs stored as
     text): users, user settings, books, summaries.
  2. Per-profile look and feel settings.
  3. The default accent becomes the blue from the shared palette.
  4. An optional contact email, sent to Open Library in the User-Agent.
  5. Settings for the whole app (not per profile), such as the backup
     folder.
  6. A book's details as the user edited them by hand: `edited_fields`
     lists them, comma-separated (`title,cover`; see
     `edits::BookField`), and `edited_at` is when the last one changed.
  7. The sources a profile searches every time, by name, comma-separated
     (`open_library,crossref`; see `Provider::key`). Empty means the usual
     ones.
  8. Which profile made a book's edits: `edited_by`, a profile id, or
     empty when none is recorded. One editor per book: the last profile
     to edit any field. Step 10 moved these ids into the edit history
     and dropped the column.
  9. Where a book's description came from: `description_from`, a
     provider number (see `Provider::as_stored`), or empty when it came
     from the book's own source. Only text from Wikipedia (through
     Inventaire) carries a credit, so the credit needs to know.
  10. The edit history, `book_changes` (see `history.rs`): one row per
      hand edit, update from a source, or book added by hand, with the
      book, the profile, the kind of change, the source (for an update),
      the fields and the time. `user_id` is plain text, not a foreign
      key, so `models::delete_user` blanks it itself; rows go when their
      book does. Every book that had edits gets one row for them, as an
      edit by its `edited_by` profile, at its `edited_at` time (or
      `updated_at` when that is missing). Then `books.edited_by` is
      dropped. `edited_fields` and `edited_at` stay: they still say which
      details are edits now; the history says whose.
- `checkpoint`: folds the write-ahead log back into the main file and
  empties it. Call it when the app quits. A leftover log would otherwise
  be replayed onto whatever file sits at the same path next time, such as
  a restored backup.
- `migrate`: reads the version as a signed number (rusqlite can't read a
  `usize` directly). A negative version is refused. A version higher
  than this build knows means a newer Bookshelf made the journal; running
  on a schema we don't know could lose whatever the newer version stores,
  so it is refused with `Error::NewerJournal`. Each step runs in its own
  transaction together with the version bump.

Tests cover: a journal from a newer version is refused, an edit made
before the history moves into it (with its profile, fields and time; a
book with no edits gets no row, and the edited book still reads as
edited), and a checkpoint empties the log.

## bookshelf-core/src/dnb.rs

The German National Library (Deutsche Nationalbibliothek), a backup
source. It uses the library's SRU catalogue search, answered as MARC 21
records (see `marc.rs`). No key, no account, no covers.

Privacy: it is sent the search (as a CQL query) and nothing else.

- `GermanNationalLibrary`: the client. Blocking, cheap to clone.
- `cql`: the query in the catalogue's own indexes: `woe` (all words),
  `tit` (title), `per` (person), `num` (ISBN). `None` for an ISBN search
  whose text isn't an ISBN. Search text goes through `fetch::cql_term`,
  so it can't add to the query.
- `parse`: the books in an SRU answer. Only text records become books.

Tests use the catalogue's real answers (December 2026): a search for
`tit=dune and per=herbert`, an ISBN, and nothing found.

## bookshelf-core/src/edits.rs

A book's details as the user changes them by hand, adding a book by
hand, and "Update from a source…" (comparing a book with a source's best
match and taking the fields the user picks).

The key idea: each field the user changes is remembered
(`books.edited_fields`), with the time of the last hand edit
(`books.edited_at`). Who changed what is kept in the edit history (see
`history.rs`): every hand edit, update from a source and book added by
hand writes a row with the profile and the fields, in the same
transaction as the change. Books are shared by every profile, so an
edit shows for all of them, and each edited field names whoever changed
it last. When the book's edits are by more than one profile, the book
reads "Multiple editors".
**Nothing fetched later replaces an edited field on its own.**
Refreshes and cover downloads skip edited fields (see
`models::update_book_details` and `models::set_cover_path`), and a
comparison never ticks one. Only `apply_match`, with fields the user
picked, replaces them, and a replaced field stops being an edit.

Hand edits:

- `BookField`: a detail the user can change: title, subtitle, author,
  publisher, year, pages, ISBN, description, cover. `ALL` lists them in
  the order the edit form and the comparison show them.
  - `as_stored`: its name in `books.edited_fields`. **Never change one**:
    journals keep these names.
  - `label`: its name in a sentence ("You changed: title, cover").
- `EditedFields`: the set of fields the user edited (a small bit set).
  `to_stored` writes it as `title,cover`, in `ALL` order. `from_stored`
  reads it back, and quietly drops a name this build doesn't know (say,
  from a hand-edited journal).
- `BookEdit`: what the edit form saves: every field as the form shows
  it. Only the fields that differ from the book count as changed.
- `CoverEdit`: what to do with the cover: keep it, remove it (and
  nothing fills one in later), or use this image's bytes.
- Limits: `MAX_FIELD_CHARS` (500) for a title, author and such, the same
  length a source's fields are clipped to; `MAX_DESCRIPTION_CHARS`
  (20,000); `MAX_PAGES` (100,000; the longest printed books have a few
  thousand pages).
- `checked`: tidies an edit (blank means none, one-line fields are put
  on one line) and refuses what's too long, a page count that isn't one,
  and an ISBN without 10 or 13 digits.
- `edit_book`: saves one profile's changes (`editor` is the profile's
  id). Each field that differs is marked as an edit and `edited_at`
  moves to now. A history row (`ChangeKind::Edited`) records the profile
  and exactly the fields this save changed, so a field this profile
  didn't touch keeps naming whoever changed it before. A new cover image
  is checked and saved under a new name, so no app shows the old one
  from a cache. A changed description is marked as typed by hand
  (`description_from`), so it never carries Wikipedia's credit. Saving
  the form unchanged (or with only extra spacing) changes nothing and
  writes no history.
  It is built from two steps, for callers that hold a database lock (the
  FFI):
  - `prepare_edit`: the file step. Checks the edit and stores a new
    cover under its new name.
  - `save_edit`: the database step (it takes the profile id too). If the
    save fails, the new cover file is deleted; if it succeeds, the old
    cover file is.
- `add_book`: adds a book by hand for a profile (`editor`) from what the
  user entered (the same fields and checks as the edit form, cover
  included). Its source is "Added by hand" (`Provider::ByHand`) with a
  new id of its own, so it's never mistaken for a source's book. It isn't
  marked as edited, because nothing was changed: every field is the
  user's own anyway (`compare` treats it that way). A history row
  (`ChangeKind::AddedByHand`) names the profile and the fields it was
  given (the cover counts when there is one). Two books with the same
  details are two books. Again two steps: `prepare_new_book` (checks,
  picks the id, stores the cover) and `save_new_book` (writes the book
  and its history row in one transaction; if that fails, the cover file
  is deleted). Bad details are refused whole: no book, no file.
- `write`: writes a book's details, and where the description came
  from. It doesn't write the history; its callers do, with the time it
  returns. Its `stamp` flag decides `edited_at`: a hand edit stamps it
  now (`true`); `apply_match` keeps it as it was (`false`) and then fixes
  it itself. Either way it is cleared once no field is an edit.

Update from a source:

- `FieldComparison`: one field next to the source's value. `current` is
  what the book has (for the cover, its file name); `incoming` is what
  the source has (for the cover, the image's URL). `same` means both say
  the same (ignoring spacing, and an ISBN's form). `offered` means the
  source has a value and it differs. `edited` means the book's value is
  an edit (by any profile). `editor` says whose, as a `models::Editor`
  for the profile looking: the profile of the newest history row that
  touched this field (`history::latest_for`). It is `None` when the field
  isn't an edit. `ticked` means the box starts ticked: offered, the book
  has nothing there, and it isn't an edit. **An edit is never ticked for
  the user.** Each field has its own editor, so one comparison can name
  several people; `present.rs` words the warning and the button from the
  editors of the ticked edits.
- `compare(book, candidate, changes, names)`: the book next to a
  source's match, field by field, in `ALL` order. `changes` is the
  book's history (`history::changes`) and `names` turns its profile ids
  into editors for the profile looking (`history::Names`). Two covers are
  the same when they have the same URL, or neither side has one. A
  book's cover counts as empty without a file, even if it has a URL.
- `compare_for(conn, book, candidate, viewer)`: loads the history and
  the names for `viewer`, then calls `compare`. This is what the apps
  use.
- A book added by hand: each detail it has counts as an edit (the
  user's own words, never ticked) unless a source replaced it since
  (`history::by_hand_edit`). Its editor is whoever added or last edited
  that detail. A book added before the history existed has no rows, so
  all its details count as edits, by "someone".
- `apply_match`: takes, for a profile (`editor`), exactly the fields the
  user picked, and only those the source has a value for. A field taken
  is no longer an edit. Taking the last one clears `edited_at`; otherwise
  `edited_at` becomes the time of the newest edit still in place, so the
  "You changed …" line never shows the day of an edit that was replaced. A
  history row (`ChangeKind::Updated`, with the match's source) records
  the profile and the fields actually taken; nothing taken, no row. A
  description taken keeps where it came from (the match's
  `description_source`). A picked cover must
  already be downloaded to a file (the network step,
  `service::download_new_cover`); without that file the cover is left
  alone. The cover file it replaces is deleted.

ISBN helpers:

- `plain_isbn`: an ISBN as typed (`978-0-441-01359-3`) as its digits
  (`9780441013593`), if it has 10 or 13 of them. An ISBN-10's last
  character may be an X.
- `isbn_key`: one key for both forms of an ISBN (its ISBN-13), so
  `0441013597` and `9780441013593` match.
- Comparing text only tidies the spacing: "Dune" and "DUNE" differ.

Tests cover: stored field names, which changes count as edits, refused
edits, cover replacement and removal, books added by hand (what the user
entered counts as edited in a comparison; an empty detail is ticked),
refreshes never replacing edits, comparisons through `compare_for` (gaps
ticked, edits never ticked),
the Wikipedia credit following the description (taken from Inventaire it
has one; rewritten by hand or taken from a library it has none), and
applying exactly the picked fields.

## bookshelf-core/src/error.rs

The core's one error type, and how errors become sentences for people.

- `Error`: `Db` (SQLite), `Http` (network), `Io` (files), `NotFound`,
  `Invalid` (something was refused; its message is already written for
  people), and `NewerJournal`. `NewerJournal` has its own variant so each
  app can tell it apart from a damaged file and say "please update".
- `user_message`: the error as a sentence: first letter uppercase, a
  full stop at the end. `Invalid` messages are shown without the
  "invalid:" prefix.
- `network_sentence`: a network failure as a sentence that names the real
  cause. reqwest's own text ("error sending request for url (…)") hides
  the cause, and the URL can contain what the person searched for, so
  neither is shown. It digs down to the innermost error (a refused
  connection, an untrusted certificate, a failed name lookup…) and gives
  a matching sentence: took too long, turning requests away (429),
  answered with an error, couldn't verify the secure connection (often
  antivirus or a network that inspects traffic), couldn't find the site,
  or couldn't connect.
- `service_of`: which service a failed request was for, by the URL's
  host only (never the rest of the URL, which can hold a search). It is
  Open Library unless the host plainly belongs to another source.

Tests cover: errors naming their source, `Invalid` showing its own
message, a refused connection naming the cause without the URL (it uses
port 9 on this machine, so nothing touches the internet), and the
newer-journal sentence staying word for word as before.

## bookshelf-core/src/export.rs

Writes a profile's summaries out as Markdown files, and the last-resort
recovery copy.

- `export_markdown`: writes every summary of one profile as a Markdown
  file. Returns how many files were written. Existing files are never
  overwritten; a number is added to the name instead.
- `save_recovery_copy`: the last resort when a summary can't be saved to
  the database. The text goes to `<data dir>/recovery/<title>-<time>.md`
  so it isn't lost.
- `slug`: a title as a file name: lowercase letters and digits joined by
  dashes. It keeps at most 80 characters and 240 bytes. File names are
  capped at 255 bytes on most file systems; 80 characters fit unless
  they're four-byte ones, so the bytes are capped too (leaving room for
  ".md").
- `is_windows_device_name`: a slug is never one of the names Windows
  reserves for devices (CON, PRN, AUX, NUL, COM0-9, LPT0-9, including the
  superscript digits Windows also treats as port numbers). Those can't
  be file names on Windows whatever the extension ("con.md").
- `write_new`: writes `<stem>.md`, or `<stem>-2.md` and so on if taken.
  It uses "create new", which makes the "is it free?" check and the
  create a single step, and never follows a symlink sitting where the
  file would go.

Tests cover: slugs, slug length limits, device names, recovery copies,
and never overwriting.

## bookshelf-core/src/fetch.rs

What the backup sources' clients share: an https-only client that stays
on the source's own site, and answers read with a size cap. None of them
is ever sent the profile's email, a cookie or a referer.

- `client`: a blocking client for one source. https only. Redirects are
  followed only within the given site (for example `loc.gov` and its
  subdomains). The timeout covers the whole request. It sends the plain
  Bookshelf User-Agent, with no email.
- `json` / `text`: read an answer as JSON or as text (XML), with the
  size cap. A 404 is `None`; any other error status is an error. Text
  that isn't UTF-8 is an error.
- `cql_term`: search text as one quoted CQL term (`"der process"`) for
  the library catalogues' SRU searches. Quotes, backslashes and control
  characters are turned into spaces, so the text can only ever be words
  to look for, never more of the query.

The test checks that search text always stays one CQL term.

## bookshelf-core/src/hathitrust.rs

HathiTrust, a backup source that only looks up ISBNs. It uses the
Bibliographic API, which gives a book's catalogue records as MARC 21 (see
`marc.rs`). No key, no account, no covers. Any other search is skipped,
with the status "Needs an ISBN".

Privacy: it is sent the ISBN, in the URL's path, and nothing else. The
ISBN is only digits (and maybe an X), so it is safe in a path.

- `HathiTrust`: the client.
- `MAX_RECORDS`: records read per answer (an ISBN has one or two).
- `parse`: the books in an answer: each record's MARC, under the
  record's own number. Records whose MARC can't be read are left out.

Tests use HathiTrust's real answers (December 2026): a 1962 maths book,
and an ISBN it doesn't have.

## bookshelf-core/src/history.rs

A book's edit history: who changed which details, how, and when. Books
are shared by every profile, so the history is what lets each edited
detail name whoever changed it last, and a book changed by two people
read "Multiple editors".

The history is the `book_changes` table (migration 10, see `db.rs`). A
row is written, in the same transaction as the change, for:

- a hand edit (`edits::edit_book`), with the fields that changed,
- an update from a source (`edits::apply_match`), with the fields taken,
- a book added by hand (`edits::add_book`), with the fields it was given.

Refreshes and cover downloads write no rows: they never touch an edited
field. Neither does saving the edit form unchanged, or applying a match
that takes nothing.

Edits made before the history existed were moved into it by migration
10: one "edited" row per book, with the profile, fields and time the
book had then. That is all that was ever known about them.

A row keeps its profile's id as plain text. When the profile is deleted,
`models::delete_user` blanks it, and the row then reads as "someone".

- `ChangeKind`: what a row records: `Edited` (a hand edit),
  `Updated(provider)` (fields taken from that source by "Update from a
  source…") or `AddedByHand`. It is stored as a number in `kind` (0, 1,
  2), with the source's number in `provider` for an update. **Never
  change these numbers**: journals keep them. Anything unknown reads as
  `Edited`.
  - `by_a_person`: an edit or an add by hand is someone's own words; an
    update is the source's.
- `BookChange`: one row: the profile (`None` once it's deleted), the
  kind, the fields (an `edits::EditedFields`) and the time.
- `record`: writes a row, dated `at`. The edit calls pass the same time
  they stamped on the book, so a book's `edited_at` and its newest edit
  row agree exactly.
- `changes`: a book's rows, newest first. They are ordered by row id,
  not by time, so two changes in the same instant (or after the clock
  was set back) still come in the order they were made.
- `latest_for`: the newest row that touched a field: whoever changed it
  last.
- `by_hand_edit`: whether a field's value is someone's own words: the
  newest row that touched it is an edit or an add by hand, or no row
  touched it at all. `edits::compare` uses it for books added by hand.
- `Names`: profile ids as `models::Editor`s, for the profile looking
  (the viewer). The viewer's own id is `You`, another profile is `Named`
  (with its name), and a blank id or a profile that's gone is `Someone`.
  `load` looks up each profile in the rows once; `editor` gives the
  `Editor` for one id.
- `current_editor_ids`: whose the book's edits are now: for each field
  in `edited_fields`, the profile of the newest row that touched it. Each
  profile is listed once, the one with the most recent change first. An
  edited field that no row touched counts as a blank id.
- `editors_from`: those ids as a `models::Editors` for the viewer:
  `None` for no ids, `One` for one, `Many` for more.
- `book_editors`: a book's `Editors` for a viewer, read from the
  database. `None` when nothing is edited. This is what the pill, the
  shelf card and `present::edited_line` name. A book added by hand has no
  `edited_fields` until someone edits it, so it has no editors.
- `shelf_editors`: `book_editors` for a whole shelf at once: the history
  of every edited book in one query, and each profile's name looked up
  once. Keyed by book id; books with no editors are left out. The shelf
  in every app uses this.
- `has_changes`: whether a book has any history row. A book added by
  hand, or one whose edits were all replaced by a source, has a history
  but no edits; the "Edit history…" menu item follows this, not the
  edits.
- `HistoryEntry` / `book_history`: a book's whole history for a viewer,
  newest first, each row with its `Editor`. A book that doesn't exist is
  `Error::NotFound`, not an empty history. `present::change_line` and
  `present::change_day` turn it into words.

Tests cover: one editor, then two ("Multiple editors", the most recent
first), a detail belonging to whoever changed it last, a deleted profile
reading as `Someone` with its rows kept, and a history listing an update
from a source and an add by hand, newest first (the field taken from the
source is no longer a hand edit; the fields added still are). Also: the
shelf's one query gives the same editors as `book_editors` and skips
books with none, a book added by hand has a history but no edits, and an
unknown book's history is NotFound. In `edits.rs`, replacing the newest
edit moves `edited_at` back to the edit that's left.

## bookshelf-core/src/html_to_markdown.rs

Only built with the `rails-import` feature. Converts Action Text / Trix
HTML (what the old Rails app stored) into Markdown for the one-time
import. It handles what Trix produces: bold, italic, strike, links,
headings, quotes, code, nested lists, and `div`/`br` line structure.

- `html_to_markdown`: the conversion. It walks the HTML as runs of text
  and tags, tracking open lists (and the next number in an ordered one).
- `escape`: keeps literal asterisks, backticks and backslashes literal in
  Markdown.

Tests cover: Trix lines and bold, lists, links and HTML entities, and
escaped asterisks.

## bookshelf-core/src/import.rs

Only built with the `rails-import` feature, so it never ships in the
apps. A one-shot import of the old Rails/Postgres data from CSV exports
(one file per table, exported with `psql \copy ... WITH (FORMAT csv,
HEADER)`).

It reads from the export folder: `users.csv`, `user_settings.csv`,
`books.csv`, `summaries.csv`, and optionally
`action_text_rich_texts.csv` (which holds the summary text, as Trix
HTML). It runs in a single transaction, so either everything imports or
nothing does, and it refuses to run if the database already has data.

- `import_rails_export`: the import. Blank cells (Postgres NULLs) are
  read as none. Summary text is converted with `html_to_markdown`. A user
  without a settings row gets the default settings.
- `ImportReport`: what was imported, including the distinct Action Text
  `name` values seen on summary rows.

There are no tests for this file.

## bookshelf-core/src/inventaire.rs

Inventaire (inventaire.io), the second usual place to find a book. It is
open book data (CC0) built on Wikidata, asked anonymously: no key, no
account.

Books there are "entities" named by URIs: a work (`wd:Q190192`, or `inv:`
and 32 hex digits for one only Inventaire has) and its editions (`isbn:…`
finds one). Authors and publishers are entities too, so one book takes a
few requests: the search (or the ISBN), then its work and publisher, then
its authors' names. Each step is batched for every book at once.

Inventaire's text search is loose. A search for "halo new blood" gives
Harry Potter and Brave New World. So a text search keeps only works that
have an author and whose title, subtitle and authors hold every word
searched for. An ISBN is looked up exactly.

Privacy: Inventaire is sent the search text (or an ISBN, a title and an
author) and the ids of entities its own answers named. Never the
profile's email, no cookies, no referer. Its answers are untrusted, like
Open Library's: ids are checked before they go into a request, every
text field is clipped, and images are only taken over https from its own
image path (`inventaire.io/img/entities/…`), never from the other sites
an entity can point to (like Wikimedia Commons).

Settings at the top of the file:

- `EXTRACT`: the opening paragraphs of a Wikipedia article, through
  Inventaire. Used as a book's description, shown with Wikipedia's
  credit (`models::WIKIPEDIA_CREDIT`).
- `ATTRIBUTES`: what an entity answer holds (`info` gives its type).
  Asking for only these keeps answers small.
- `LANG`: names and Wikipedia text in English, the app's language.
- `SEARCH_LIMIT`: hits per text search (most are dropped as unrelated).
- `MAX_URIS`: most entities asked for in one request.
- `MAX_AUTHORS`: authors kept per book. `MAX_OL_IDS`: Open Library ids
  kept per book (some works name several).
- `COVER_SIZE` / `THUMBNAIL_SIZE`: image sizes asked of its image
  server, which scales down (never up) to fit them and serves WebP. Most
  covers come out about 330 x 500.
- The `wdt:P…` constants are Wikidata's properties, as Inventaire names
  them (title, subtitle, author, publisher, date, pages, work, Open
  Library id).

Main parts:

- `Inventaire`: the client. Blocking, cheap to clone.
- `search`: the light list search, like `OpenLibrary::search`: works
  whose title and authors hold every word, best match first. An ISBN
  finds its edition. No descriptions here (see `description_for`).
- `search_query`: a search by anything, title (and author), author or
  ISBN. Inventaire's search has no fields, so a title or author search is
  a text search whose results must hold those words.
- `find_by_isbn`: the edition with this ISBN (10 or 13 digits, any
  spacing).
- `find_by_id`: one entity (a work or an edition) by its URI, the book's
  `external_id`, with everything, description included. `None` if
  Inventaire has no such book.
- `description_for`: the opening of the work's English Wikipedia
  article, when it has one. A work only Inventaire has has none.
- `fetch_image`: image bytes and type, like `OpenLibrary::fetch_image`,
  but only Inventaire's own images.
- `lookup`: turns entities into books (works or editions; others are left
  out), in order. It fetches the entities, then the editions' works and
  publishers, then all their authors.
- `Entities`: entities by URI, gathered from one or more answers (`add`).
  An answer for `isbn:…` names the edition under its own URI and says so
  in `redirects`; both URIs find it (`resolve`). Entities under a
  malformed URI are left out.
- `search_hits`: search hits are first narrowed to works whose name or description
  ("1965 novel by Frank Herbert") holds at least one searched word,
  since the rest can't match.
- `book_of`: the book an entity is. A work, or an edition (with its work's
  authors if it has none, and its work's cover if it has none). Anything
  else (an author, a series) is none. An edition's title is the one
  printed on it; a work's is its English name when it has one, before
  its original title.
- `label_of`: an entity's name, in English, or as its claims give it
  (editions), or in its original language, or in any.
- `parse_extract`: a `wp-extract` answer as plain text: lines trimmed, at most
  one blank line in a row, clipped.
- `image_hash`: the hash naming an entity's image on Inventaire's server.
  Images elsewhere are left out.
- `is_entity_uri`: accepts only `wd:Q` and a number, `inv:` and 32 hex digits,
  or `isbn:` and an ISBN's digits. Anything else is refused, so a URI can
  never change a request.
- `is_open_library_id`: `OL`, a number, and `W` (work) or `M` (edition).
- `is_image_url`: an https URL on Inventaire's own host for
  `/img/entities/<hash>` or a sized `/img/entities/128x192/<hash>` (two
  numbers of at most four digits). No other port, no user name, no
  query.
- `year_of`: the year of `2015-01-27` (or `2015`), as Open Library gives
  years. Anything else is kept as it came, clipped.
- `search_words` / `is_relevant`: the words a result must hold:
  lowercase, without accents, without little words ("a", "the", "of"…)
  or single letters (initials). Text is split at anything that isn't a
  letter or digit ("Herbert's" is "herbert" and "s"). Common Latin
  accents are removed, so "García" matches "garcia". A found book is
  relevant when it has an author and its title, subtitle and authors hold
  every word. The last word may be just the start of one (it is still
  being typed), once it has three letters.

Tests use Inventaire's real answers (December 2026), trimmed to the
claims we read:

- "halo new blood" finds ten works, none of them Halo: New Blood; all
  are dropped (their titles hold "new" or "blood" but not "halo").
- "dune frank herbert" keeps all ten works, in Inventaire's order (Brian
  Herbert's "Dreamer of Dune" holds the words in its subtitle, "The
  Biography of Frank Herbert"). "dune messiah" keeps one.
- An ISBN finds its edition, with its work's author and its publisher's
  name. The publisher's logo (on Wikimedia Commons) is never used, and
  the publisher is not a book.
- Halo: New Blood's US edition exists only in Inventaire (`inv:`), with
  its subtitle; its work has no Wikipedia article. The Titan edition's
  ISBN isn't known there at all.
- Only well-formed ids go into a request, and an answer can't slip a bad
  one in.

## bookshelf-core/src/lib.rs

The list of the core's modules. It also re-exports `rusqlite`, `Error`
and `Result`, so the apps use the same versions.

- `fetch`, `marc` and `thumbnails` are private helpers.
- `winacl` is built on Windows only.
- `html_to_markdown` and `import` (the one-off import from the old Rails
  app) are only built with `--features rails-import`, so they never ship
  in the app.

## bookshelf-core/src/loc.rs

The Library of Congress, a backup source. It uses the loc.gov books
search, as JSON. No key, no account, no covers.

It is slow: half a minute is usual. So it gets a longer timeout than the
others (45 seconds), and the apps show "searching…" for it while the
other sources answer.

Its search is a loose full-text one, mostly of older and digitised books,
so only results whose title and authors hold every word searched for are
kept. It can't look up an ISBN, and its search has no fields: a title or
author search is a text search whose results must hold those words.

Privacy: it is sent the search text and nothing else.

- `LibraryOfCongress`: the client.
- `parse`: the books in an answer that hold every word.
- `publisher_in`: the publisher in an imprint written "Place :
  Publisher, year". Older imprints ("Philadelphia, Carey, Lea & Carey,
  1828.") are left out, as there's no telling the place from the
  publisher.
- `is_lccn`: a Library of Congress control number (the book's id) is
  letters and digits.

The test uses its real answer (December 2026) to "dune frank herbert":
five old books with "Herbert" or "Frank" somewhere, none of them Dune.
All are dropped; a search for one of them keeps it.

## bookshelf-core/src/logging.rs

The core logs through the `log` crate, so each app decides where messages
go. The Mac and Windows apps route them to their own logs (see the bridge
guide). GTK and the CLI print them to stderr with `log_to_stderr`.

**Never log summary text or any other personal content.** Logs end up in
bug reports and system consoles.

- `log_to_stderr`: prints Bookshelf's warnings and notes to stderr as
  `[bookshelf] ...`. Call it once at startup; a later call (or another
  logger already set) is left alone.
- Only Bookshelf's own messages are printed. The HTTP and TLS crates
  also log, and stderr should read as it always has.

The test checks that only our own messages are printed.

## bookshelf-core/src/manual.rs

The user manual (`MANUAL.md` at the top of the repo), split up for the
in-app manual page: the intro, the Contents list, and one section per
heading, so a view can jump to each. The apps build the file in and pass
its text here, so GitHub and every app show the same manual.

One file serves three apps. What differs per platform (keys, menus,
folders) sits in **platform blocks**, which are HTML comments and so
invisible on GitHub:

```markdown
<!-- platform: mac -->
Press **⌘N**.
<!-- /platform -->
<!-- platform: linux, windows -->
Press **Ctrl+N**.
<!-- /platform -->
```

`manual_for` keeps the shared text and that platform's blocks, and drops
every other block and every comment line. GitHub shows all of it.
Headings stay outside blocks (`check_markup` makes sure), so every
platform has the same Contents and the same anchors as GitHub.

- `Manual`: the manual, split up: `intro` (title and opening
  paragraphs), `contents` (read from the manual's own Contents list) and
  `sections` (every `##` / `###` heading with the text under it, Contents
  left out).
- `Entry`: a line of the Contents: title, anchor, and `nested` for a
  subsection (indented).
- `Section`: a heading line and everything up to the next heading.
- `parse_manual`: the Linux manual, as the GTK app shows it.
- `manual_for`: the manual as one platform's app shows it.
- `platform_text`: the manual's Markdown for one platform, before it's
  split. It is lenient: a mistake in the markup never loses the manual
  (`check_markup` is what catches mistakes, in the tests). When
  something was left out since the last kept line, a following blank
  line is dropped so blank lines don't double up.
- Markers it understands: `<!-- platform: mac, windows -->` opens a
  block, `<!-- /platform -->` closes it. Any other comment on a line of
  its own is a note for whoever edits the manual, never shown in an app.
- `check_markup`: checks the platform markup, so a slip can't hide text
  from an app or show a marker. Blocks must open and close on lines of
  their own, not nest, name only known platforms, and hold no headings
  (headings inside blocks would give the platforms different Contents
  and anchors from GitHub's). Comments must be whole lines too.
- `shortcuts_markdown`: the keyboard shortcuts list as the manual writes
  it for one platform: a bold title per group and a line per shortcut,
  from the same table as the apps' own lists (`shortcuts.rs`). The
  manual's Keyboard shortcuts section must contain this exactly (a test
  checks), so the two can't disagree.
- `split`: splits the text at `##` and `###` headings. Contents entries
  are lines like `- [Title](#anchor)`, indented for a subsection.
- `github_anchor`: the anchor GitHub gives a heading: lowercase, spaces
  to dashes, punctuation dropped, and "-1", "-2", … on repeats. Using the
  same rule means one Contents list works on GitHub and in the app.

Tests (run against the real `MANUAL.md`) cover: every Contents entry
leads to its own section, the markup is valid, markup mistakes are
caught, each platform keeps only its own blocks, each platform's manual
is whole and unmarked (lines in a list stay one list once markers go),
each platform is told its own keys and folders (the Mac's folder is in
its sandbox container, named after the app id; every platform clears the
WAL files before restoring a backup), the shortcuts section matches the
table, and anchors match GitHub's.

## bookshelf-core/src/marc.rs

MARC 21 catalogue records in XML (MARCXML), the way the German National
Library and HathiTrust give them. They are parsed with roxmltree, which
refuses DTDs (so no outside files and no entity expansion), and here also
stops at a node limit. Only the fields below are read, and everything is
clipped:

- the leader's type: only text (books) is read,
- 001: the record's id,
- 020 $a: ISBN,
- 100 / 700 $a: authors (700 only with the relator `aut`),
- 245 $a, $b: title, subtitle,
- 264 $b, $c (or 260): publisher, year. RDA records say who published in
  264 (second indicator 1); older ones use 260.
- 300 $a: extent ("336 Seiten", "xiii, 281 p."), for the page count,
- 520 $a: summary.

Parts:

- `MAX_NODES` (200,000): the most XML nodes read from one answer. A page
  of records is a few thousand.
- `parse_xml`: parses XML from a source: no DTDs, at most `MAX_NODES`.
- `records`: every MARC record in a document (an SRU answer, or a MARCXML
  collection), in order.
- `Record`: one record's control fields and data fields' subfields.
  `first` gives the first subfield of the first field that has it.
- `nfc`: text with accented letters composed ("u" plus a combining
  "¨" becomes "ü"), as people type them and the apps search them, and
  without control characters. (MARC marks a leading article to skip in
  sorting with two of them: "\u{98}Der\u{9c} Wüstenplanet".)
- `book`: the book a record describes. `None` without an id or a title,
  or for a record of something else: a film, a recording, a map. The
  leader's seventh character says which; `a` and `t` are text.
- `is_record_id`: a record id is letters, digits and `-` (`1395285136`,
  `000578050`).
- `isbn_in`: reads an ISBN as catalogues write it (`0030110408 (pbk.)`,
  `978-3-453-31717-8`).
- `tidy`: trims catalogue punctuation off the ends ("Dune /"
  is "Dune").
- `person`: a name as people write it: "Herbert, Frank" is "Frank
  Herbert"; "Lister, T. H. (Thomas Henry), 1800-1842." is "T. H. Lister".
  Dates and roles follow a comma with a digit or a parenthesis. A name
  without a comma stays as it is.
- `year_in`: the year in a catalogue date ("2026", "c1917", "[1907]",
  "2015-01-27"). `None` without four digits in a row.
- `pages_in`: the page count in an extent: the largest number before the
  last word for pages ("p", "pages", "S", "Seiten"). "vi, 596, [4] p." is
  596; "1 vol. (687 p.)" is 687; "1 online resource" has none.

Tests cover: a record read as a book, only text records being books, no
DTDs and no endless answers, and catalogue text read as people write it.

## bookshelf-core/src/mdedit.rs

The pure text rules behind the writing page's formatting bar. There's no
UI here, so the rules are easy to test. They are applied for every app by
`text/edit.rs`, which finds the text they work on and turns their answer
into an edit.

Inline marks (bold, italic and so on):

- `InlineEdit`: what a button press should do. `Wrap`: the selection
  isn't formatted yet, so add markers around it. `UnwrapOutside`: the
  markers sit just outside the selection, so remove them.
  `UnwrapInside`: the selection itself begins and ends with the markers,
  so remove those.
- `inline_decision`: decides which. `before` and `after` are up to the
  marker's length plus one characters on each side of the selection. The
  extra character lets a lone `*` (italic) tell itself apart from the
  `**` of bold.

Line formats:

- `set_heading`: makes every line a heading of a level; if they all
  already are, it undoes it.
- `toggle_quote`, `toggle_bullets`, `toggle_numbered`: add or remove
  `> `, `- ` or `1. ` on every line. A line's existing bullet or number
  is removed first (`strip_list` gives the indent and the content).

Tests cover: bold, italic not confused with bold, headings, bullets and
numbers, and quotes.

## bookshelf-core/src/models.rs

The main types and all their database queries: providers (sources),
profiles, settings, books and summaries (entries).

Providers:

- `PROVIDER_*` constants: the numbers stored in `books.provider`. 0 is
  Open Library (the value of the old Rails `provider` enum; this was
  never checked against the Rails model, and still could be), 1
  Inventaire, 2 Added by hand, 3 Library of Congress, 4 German National
  Library, 5 French National Library, 6 Crossref, 7 HathiTrust. The Rails
  import defines no other value (it reads the column as a number and
  defaults a missing one to 0), so the rest were free. **A new source
  takes the next number; a number is never reused.**
- `Provider`: where a book's details came from. Every one but `ByHand`
  is a source to search. Adding a source means a variant here (with its
  stored number, names, note and marker), a client (see
  `sources::Source`), and its arm in `Sources::client`.
  - `ALL`: every source to search, in the order the apps list them and
    merge their results, the usual two first. (`ByHand` is no source.)
  - `as_stored` / `from_stored`: the number in `books.provider`. Anything
    unknown reads as Open Library, where every older book came from.
  - `key` / `from_key`: its name in settings (the "search these every
    time" list), like `open_library`.
  - `name`: its name for people ("Open Library").
  - `pill`: the pill's words: "From Open Library", or "Added by hand".
  - `note`: one line about it for the list of sources.
  - `is_usual`: Open Library and Inventaire are searched every time
    unless the profile picked others. The rest are backups.
  - `marker`: how its results are marked.
- `Marker`: how a source's results are marked in the result list beside
  the pill, so the two usual sources' results can be told apart at a
  glance without relying on colour alone. A filled round dot for Open
  Library, a filled square for Inventaire, a ring (outline only) for the
  backups, and nothing for a book added by hand.
- `DEFAULT_ACCENT`: the default accent colour, the link blue from the
  shared palette.

Profiles (`users` table):

- `User`: a profile. `email` is the optional contact for Open Library's
  User-Agent, always validated.
- `create_user`: makes the profile and its settings row together, both
  or neither: a profile without its settings row can't be opened. A
  caller already in a transaction (the FFI's `create_profile`) has that
  covered, and SQLite refuses a BEGIN inside one, so it only opens its
  own transaction when there isn't one.
- `rename_user`: names are unique; a taken name gets a sentence ("That
  name is already taken") instead of a SQLite error.
- `validate_email`: blank means no email. Otherwise it must look like an
  address and use only characters that are safe inside an HTTP header.
- `delete_user`: removes the profile, its settings and its summaries.
  Books stay, as other profiles may use them. Their edits and their
  history stay too, but no longer name it: its rows in `book_changes`
  are blanked in the same transaction, so they read "Edited" and
  "someone" from then on.
- `Editor`: who made an edit, as one profile sees it: `You`, `Named`
  (another profile, by name) or `Someone` (nobody recorded, or a profile
  since deleted). `pill` gives the pill for a book one profile edited:
  "Edited by you", "Edited by Sam", "Edited". `present.rs` words the rest
  with it. `history::Names` makes them.
- `Editors`: whose a book's edits are: `One` (every edited detail was
  last changed by the same profile) or `Many` (more than one, the most
  recent first). `pill` gives the One's pill, or "Multiple editors".
  `history::book_editors` works it out.

App settings (`app_settings` table):

- `app_setting` / `set_app_setting`: settings for the whole app, shared
  by every profile (such as the backup folder). `None` removes one, so
  the default applies again.

Profile settings (`user_settings` table):

- `search_sources`: the sources a profile searches every time, in
  `Provider::ALL` order: the usual ones unless it picked others. Names it
  doesn't know (a source since removed) are skipped.
- `set_search_sources`: saves them. At least one; `ByHand` is ignored.
  The usual ones are saved as "no choice" (empty), so the profile follows
  them if the usual sources ever change.
- `UserSettings`: every setting, stored as short strings. The groups are
  regional (date format: `long`, `mm_dd_yyyy`, `dd_mm_yyyy`,
  `yyyy_mm_dd`; week start: `sunday` or `monday`), look (theme: `system`,
  `light`, `dark`; accent `#rrggbb`; heading font `serif` or `sans`),
  writing (font `ia_duo`, `serif`, `sans` or `mono`; size in points;
  line spacing `tight`, `normal`, `airy`; page width `narrow`, `medium`,
  `wide`; focus mode) and home (the shelf it opens on: `reading`,
  `finished`, `eventually`).
- `format_date`: writes a date the way the profile likes. Unknown
  formats get `mm_dd_yyyy`, the Rails default.

Books (`books` table):

- `NewBook`: a book as a search returns it, not saved yet.
  - `provider` and `external_id`: where it was found and that source's
    id (an Open Library work key, an Inventaire entity like `wd:Q190192`
    or `inv:…`, a catalogue's record number, a DOI).
  - Not stored, only used during a search: `cover_id` (Open Library's id
    for the cover, for thumbnails), `edition_key` (the edition the search
    matched, `/books/OL…M`; the work is what identifies a book),
    `thumbnail_url` (a small cover on the source's image host), and
    `open_library_ids` (the Open Library works and editions another
    source links this book to, so a search can list a book once when two
    sources found it).
  - `description_from`: where the description came from, when it isn't
    this source (a search fills it in when the description was taken
    from another source's copy of the book). `description_source` gives
    the answer either way.
  - `filled`: how many details it has, for keeping the fuller of two
    copies.
- `WIKIPEDIA_CREDIT`: "Description from Wikipedia (CC BY-SA)".
  Inventaire's descriptions are the opening of a Wikipedia article, and
  Wikipedia's licence asks for the credit.
- `Book`: a saved book. `edited` (`edited_fields` in the table) and
  `edited_at` are the hand edits and when the last one was made (see
  `edits.rs`): nothing fetched later replaces them unless the user picks
  it. Who made them is in the edit history (`history.rs`), not on the
  book. `source` says where its details came from.
  - `description_source`: where the description came from: the stored
    `description_from`, else the book's own source.
  - `description_credit`: the credit to show under the description:
    `WIKIPEDIA_CREDIT` when the description came from Inventaire, isn't
    blank, and isn't a hand edit. Otherwise none, so a library's abstract
    or the user's own words are never credited to Wikipedia.
- `find_or_create_book`: returns the existing row for (provider,
  external_id), or inserts one. So saving the same result twice gives the
  same book, but the same id from another source is another book.
- `insert_book`: adds a book with a given id, and its cover file if it
  has one already (used by `edits::add_book`). `description_from` is
  stored only when it differs from the book's source.
- `BookUpdate`: fields from a refresh. `None` means "leave what we
  have", so a partial answer from a source never blanks out existing
  data. A cover URL only fills a missing one.
- `update_book_details`: applies a refresh in one SQL statement, so an
  edit the user made while the refresh was out fetching is still seen.
  Fields the user edited are always left as they are. A new description
  comes from the book's own source, so `description_from` is cleared with
  it.
- `unless_edited`: builds the SQL for "this new value, unless the user
  edited this field". The names it puts into SQL are this file's own
  constants, never input.
- `books_missing_covers`: books with a cover URL but no file, and no
  cover the user set or removed by hand.
- `set_cover_path`: records a downloaded cover, unless the user set or
  removed the cover by hand meanwhile. Returns whether it was recorded;
  if not, the caller deletes the file (`service::record_cover` does
  both).

Summaries (entries, `summaries` table):

- `Milestone`: the three shelves: Reading, Finished, Eventually. A
  summary's shelf follows from its dates.
- `Summary`, `SummaryInput`: an entry and what's needed to make one.
- `list_summaries`: the three home-screen lists for one profile, newest
  first. `created_at` breaks ties, so entries from the same day keep
  their order. All their books are loaded in one query, not one query per
  summary.
- `restore_summary`: puts back a summary exactly as it was (same id,
  dates and text). This is the "Undo" after removing a book from a
  shelf.
- `summaries_for_book`: everyone's summaries for a book.
- `find_user_summary_for_book`: the profile's most recent summary for a
  book.
- `update_summary_body`: the writing page's autosave: only the text
  changes.

Tests cover: picking search sources, provider numbers and names,
refreshes that fill in but never blank out, milestones and day counts,
settings, dates, renaming and deleting profiles, a profile made whole or
not at all (even when the disk fails between the two inserts; inside a
caller's transaction, that transaction decides), list queries, email
checks, restoring a removed summary, and deduplicating books.

## bookshelf-core/src/openlibrary.rs

The Open Library client: the first usual source, and the only one that is
ever sent the profile's email.

Settings at the top:

- `SEARCH_FIELDS`: what a search asks for. It includes `editions`, which
  adds the edition that best matches the query with its `editions.*`
  fields. Open Library files editions under works, and sometimes files
  several different books under one work (issue #20), so the matched
  edition is the book that was searched for. Search gives no page count
  for an edition, so pages are always the work's.
- `MAX_EDITIONS`: how many of a work's editions to look through for a
  cover: one page.
- `MAX_BODY_BYTES` (5 MB): the largest answer read. Covers are about
  20 KB, JSON a few hundred KB.
- `MAX_THUMBNAIL_BYTES` / `MAX_THUMBNAIL_PIXELS`: a search-list
  thumbnail is a medium cover, about 180 px wide and 20 KB; these caps
  are far above that.
- `MAX_FIELD_CHARS` / `MAX_DESCRIPTION_CHARS`: titles and such longer
  than this are surely junk; descriptions are generous, but a
  multi-megabyte one would bog down the page. Every source clips to
  these.

The client:

- `OpenLibrary`: blocking; call it from a worker thread, never the UI
  thread. Cheap to clone (the connection pool is shared), so make one and
  reuse it. Redirects are followed (covers.openlibrary.org sends you to
  archive.org) but only to https URLs. Clones share the thumbnails kept
  for the session.
- `with_contact`: the same client, but requests carry the profile's
  contact email in the User-Agent, as Open Library asks of API users. The
  contact should come from `models::validate_email`; anything that can't
  go in a header is left out, never sent.
- `get`: the contact goes to Open Library alone. A request to any other
  host (an old cover URL from elsewhere) carries the plain agent.
- `search`: the light list search: no descriptions, no cover downloads.
  An error from Open Library is an error, not "no books".
- `search_query`: a search by anything, title (and author), author or
  ISBN, using Open Library's own fields: `q`, `title` and `author`, and
  `isbn:` inside `q`.
- `find_by_key`: the best match for a saved Open Library book, by its
  work key: the edition with its ISBN if it has one, else the work's
  best.
- `description_for`: the long description of one work. Call it once,
  when a result is picked.
- `edition_cover`: a cover for a result whose matched edition has none:
  the first of the work's editions with the same title and subtitle that
  has one. One request, for one page of editions. Called when the result
  is picked.
- `refresh_work`: fetches a saved book's details again. Only fields Open
  Library actually returned are filled, so nothing gets blanked out. The
  title and subtitle stay as saved: they're the edition's, and the
  work's may be another book's (#20). The page count and publisher come
  from the edition with the same title, subtitle and ISBN, and a book
  with no cover gets one the same way a picked result does.
- `search_thumbnail`: a result's small cover for the list, by cover id:
  the bytes, or `None` if there's no cover. Kept for the session, so
  searching again asks for nothing. At most a few download at once; more
  wait their turn. The same as `Sources::thumbnail` with the cover's URL,
  which also takes the other sources' covers; they share what's kept.
- `fetch_image`: raw image bytes and type, or `None` for any non-2xx
  answer (including the 404 that `?default=false` gives for a missing
  cover). Only https URLs, only images, at most `MAX_BODY_BYTES`.
- `image_body`: only plain raster formats are accepted: no SVG (an XML
  document) or anything exotic.
- `thumbnail_of`: a fetched thumbnail, checked to be a small enough
  image.
- `is_open_library_url`: `openlibrary.org` or one of its subdomains.
- `is_work_key` / `is_edition_key`: keys must look like `/works/OL45804W`
  or `/books/OL7353617M`, of a sane length. Anything else is refused, so
  a key can never point a request at another path or host
  (`@evil.example/...`).
- `read_capped`: reads a body, refusing anything over a byte limit.
- `clip`: cuts long text on a character boundary and adds "…". Short
  fields are left exactly as they came.

Reading answers:

- `parse_search` / `parse_doc`: the books in a `search.json` answer. A
  result without a key is unusable and skipped. The work's fields are overridden by its matched
  edition's where it has them, because the edition is the book that was
  searched for. Every text field is clipped: the answer is untrusted, and
  these go straight into the database and onto the page.
- `description_of`: a description is either a plain string or
  `{ "type": ..., "value": ... }`.
- `refreshed`: `refresh_work`'s update, from the work and a page of its
  editions.
- `cover_of`: the cover to show, by the rule "never the wrong one" (#20).
  A work's cover is one of its editions', and Open Library sometimes
  files other books under the same work. So: the matched edition's own
  cover; else the work's, but only if it is the matched edition's
  (`cover_edition_key`) or no edition was matched; else none
  (`edition_cover` looks further when the book is saved).
- `cover_url`: the image of a cover id, medium size. `default=false`
  makes Open Library answer 404 instead of a 1x1 placeholder. Open
  Library uses -1 for a removed cover.
- `same_book`: editions in an `editions.json` page with this title and
  subtitle (as clipped), ignoring case and spacing. No subtitle only
  matches no subtitle.

Tests cover: only real keys are fetched, clipping on a character
boundary, every field of a result (and of a matched edition) clipped,
the matched edition winning, the Halo case (Open Library merged several
Halo novels into one work whose cover is Bad Blood's; a search for New
Blood finds that work and its New Blood edition, and must not show Bad
Blood's cover), covers found from same-titled editions, refreshes keeping
to the saved edition (a book saved before editions were used matches no
edition, so only the work's own fields change), edition lookups needing a
work key, thumbnails shared by every clone, and the contact going only to
Open Library (a value that would break the header is dropped, not sent).

## bookshelf-core/src/paths.rs

Where everything lives on disk.

- `APP_ID`: the app's id, used as the macOS bundle and Windows package
  name, and as the macOS data folder's name. `PREVIEW_APP_ID`: the
  preview build's id; it is a separate app with its own journal.
- `Channel`: which build is running. A preview keeps its data in its own
  folder, so trying one out never touches the real journal.
- `platform_data_dir`: the data folder for this platform, without
  creating it:
  - Linux (and other Unix): `~/.local/share/bookshelf` (in
    `$XDG_DATA_HOME` if set), where it has always been.
  - macOS: `~/Library/Application Support/<app id>`. In the sandbox, `~`
    is the app's container.
  - Windows: `%LOCALAPPDATA%\Bookshelf`. Local, not roaming: a SQLite
    file doesn't belong in a profile that's copied between computers.
  - Previews use `bookshelf-preview`, the preview app id, and `Bookshelf
    Preview` respectively.
- `platform_default` / `platform_default_for`: the journal's folder for
  this platform (or for a preview), created if needed.
- `AppPaths`: the database path, the covers folder and the data folder.
  - `from_env`: honours `BOOKSHELF_DIR` (handy for scratch data), else
    the default.
  - `in_dir`: a journal in a given folder (also used by tests with a
    temporary folder). The folder is made private to the user (`0700`),
    because summaries are personal.
  - `cover_file`: `cover_path` in the database is a bare file name; this
    turns it into a path. Any folder part is dropped, so the result
    always stays in the covers folder.
- `display_path`: a path for people, with the home folder shown as `~`.
  The app passes its home folder in, so this doesn't read the
  environment and tests can pick one. Only whole folder names count
  (Annabel's home isn't inside Ann's).

Tests cover: covers staying in their folder, the default folder staying
put (the journal's folder must not move when the `directories` crate is
updated, or Bookshelf would open an empty journal), `~` for home, each
platform's folder (worked out only; nothing is created in the real home
folder), previews never sharing the journal, and the data folder being
private.

## bookshelf-core/src/present.rs

What the home shelves show: each entry's dated line and excerpt, the
Finished shelf's year headings, the counts, and the shelf search. All
plain strings and numbers, so every app's home page reads the same;
drawing them is left to each app.

- `NOTHING_WRITTEN`: "Nothing written yet.", shown in place of an
  excerpt on the Reading and Finished shelves. Eventually books haven't
  been started, so an empty page is expected there.
- `ShelfView`: one shelf, ready to draw, in display order: `rows`,
  `total` (books on the shelf), `this_year` (books finished this
  calendar year, Finished shelf only) and `count_line` ("12 books · 3
  this year", under the shelf's heading).
- `ShelfRow`: either a `YearHeading` ("2026 · 12 books", between the
  finished entries) or a `ShelfEntry`.
- `ShelfEntry`: `meta` ("Finished Sep 5, 2026 · 10 days", or empty),
  `excerpt` (a plain-text taste of what was written; may be empty),
  `empty_note` (what to show when the excerpt is empty), and `haystack`
  (what the shelf search looks in).
- `shelf_view`: lays out one shelf. Entries come in the order
  `list_summaries` gives them (newest first), so each year gets one
  heading where the year changes. An entry without a finished date gets
  no heading (the Finished query never returns one, but the layout
  copes). `today` and `tz` are parameters so tests don't depend on the
  clock; apps pass today's local date and the local time zone.
- `books`: "1 book", "12 books".
- `count_line`: "12 books", or "12 books · 3 this year" once something
  has been finished this year.
- `meta_line`: the dated line on an entry. On Finished: when it was
  finished and how long it took. On Reading: which day of reading this
  is (the start day is day 1; a start date still to come gets no day).
  On Eventually: when it was added. "Added" is the local date the entry
  was made, as `tz` sees it, so a late-evening entry isn't dated
  tomorrow. The line follows the shelf it's shown on, not the dates.
- `edited_line`: the book page's note on a book's edits, naming whose
  they are (a `models::Editors`): "You changed: title, cover · Dec 10,
  2026", "Sam changed: …", "Sam and you changed: …", "You, Ann and
  someone changed: …", or "Changed: …" when the one editor isn't named.
  Dated the local day of the last hand edit (`edited_at`). Empty when
  there are none.

The book's history (from `history::book_history`), one line per change:

- `change_line`: what one change did: "Sam changed author, cover", "You
  took cover from Inventaire", "Someone added this book by hand".
- `change_day`: the local day of a change, written as the profile writes
  dates ("Dec 10, 2026").

Private helpers for these words: `person` ("you", the name, or
"someone"), `people` (several people, each once, as "Sam and you" or
"You, Ann and someone"), `capitalized` (the first letter uppercase, for
the start of a sentence), `distinct` (each editor once, in order) and
`only_one` (the editor, when every edit is by the same one).

"Update from a source…" names whose edit each field is, with the
`Editor` from its `edits::FieldComparison` (the profile that made it
sees "your"; others see the name). Several fields can have different
editors:

- `edit_mark`: the mark on an edited field's row: "✎ Your edit", "✎
  Sam’s edit", "✎ Edited".
- `replace_warning`: the warning when ticked fields would replace edits,
  given each one's name and editor: "This replaces your edit: Cover.",
  "This replaces 2 of Sam’s edits: Cover, Title.", "This replaces 2
  edits: …" (by nobody named), or, when the edits are by different
  people, "This replaces 2 edits by Ann and Sam: Title, Author." `None`
  when nothing would be replaced.
- `replace_button(who, ticked)`: the apply button. `who` holds the
  editor of each ticked edit, one per edit, so its length is how many
  edits are replaced: "Nothing ticked", "Use 3 ticked", "Replace my edit
  and use 2", "Replace Sam’s edits and use 3", "Replace the edits and
  use 3", or "Replace 2 edits and use 3" when they're by different
  people.
- `replace_tail(who)`: the sentence after the warning, for the same
  list: "What you wrote there will be gone, though you can always edit
  it again." One other profile reads "What Sam wrote…"; nobody named, or
  different people, read "What was written…".
- `excerpt`: a plain-text taste of the summary: Markdown marks removed
  (only bold, italic, strike, code and link marks; the rest stays as
  typed), whitespace flattened, cut at 160 characters (characters, not
  bytes; marks don't count). Heading lines are skipped, so a summary
  that opens with "# What stayed with me" shows what stayed, not the
  heading. Only when there's nothing but headings do they stand in, so
  the entry doesn't look unwritten. A cut right after a space doesn't
  leave the space before the "…".
- `heading_text`: the text of an ATX heading ("## Notes"). As in
  Markdown, "#hashtag" and "####### seven" are not headings.
- `is_rule`: a line that's only a rule or a heading underline ("---",
  "* * *", "===").
- `without_block_marks`: a line without its quote and list markers ("> -
  ", "1. "), which would otherwise show as stray dashes and numbers.
- `haystack`: the lowercased text an entry can be found by: title,
  author, and what was written. (A missing author leaves two spaces,
  which no search can notice.)
- `query_terms`: the words of a shelf search, lowercased. No words means
  no search.
- `matches`: every word appears somewhere in the haystack, in any
  order, even inside a longer word. Words, not phrases.

Tests cover each of these, including days across a year end, a start
date still to come, an entry with no finished date, the edit words for
you, another profile, no one and several people ("Multiple editors",
"Sam and you changed"), the history lines, and the update words when
the ticked edits are by different people.

## bookshelf-core/src/render.rs

Turns Markdown into a small, neutral block model shared by every app. The
GTK app turns it into Pango markup; the Mac and Windows apps into their
own text types.

Line breaks in the source are kept, since this is a reading journal, not
a web page. **HTML you typed is never interpreted**: it comes through as
the literal text you typed.

The model is flat: lists are items with a depth, not a tree. A few parts
of it (`loose`, `ItemText`, `ListEnd`) exist only so the GTK app can keep
its exact spacing; other views can use them or ignore them.

- `Block`: one block.
  - `Heading`: `#` to `######`, level 1 to 6.
  - `Paragraph`: a blank line follows it.
  - `ListItem`: a list item: its marker, indented `depth` levels (0 is the
    top level), and the text right after the marker. In a tight list (no
    blank lines between items) that's usually the whole item. In a loose
    list the text is the item's first paragraph and `loose` is set, so a
    blank line follows. Anything else in the item (more paragraphs, a
    code block, a nested list) follows as its own blocks, until the next
    item or the list's `ListEnd`.
  - `ItemText`: more of a tight item's text, after a block inside the
    item (say, a code block). Rare; it continues the item without a gap.
  - `ListEnd`: a list ended. `depth` is the ended list's depth, so 0
    means the whole list is over.
  - `CodeBlock`: a fenced or indented code block, as written (usually ending
    in a newline).
  - `Html`: a raw HTML block, as written. Shown as text, never as HTML.
  - `Rule`: `---`, `***` or `___` on its own line.
- `Marker`: `Bullet`, or `Number` (a numbered list counts up from its
  first number).
- `Run`: a stretch of text with one set of styles. A newline in its text
  is a line break the writer typed. Inline HTML is plain text here too.
  A run's text may be empty: for an empty span (`*![](x.png)*`), or for
  a marker between two like spans side by side (`**a**__b__`), carrying
  only the styles that continue across it. Markup renderers close tags
  there; other views can skip empty runs.
  - `styles`: outermost first, in the order they were written
    (`***x***` is italic around bold). Most views only need `has`; the
    order lets markup renderers nest their tags the way the source did.
- `Style`: bold, italic, strike, code. Code is always innermost.
- `blocks`: the conversion. Links and images show their text; block
  quotes show their contents. Code spans are always their own run.
  Neighbouring text in the same styles is joined into one run (the
  parser splits text at every `[`, `<` and so on).
- `Builder`: the conversion's state: the inline text not yet placed in a
  block, the styles open now, where each open style started (to spot
  empty spans), how many styles stayed open since the last run, each
  open list's next number, whether the last block is an item still
  taking text, whether a paragraph is a loose item's first one, and the
  text of a code or HTML block being read.

Tests cover: paragraphs keeping line breaks, style order, headings,
rules and code, flat lists with depth, items nested by the list keys
reading as nested (Tab nests an item at the text of the one above: two
columns past `- `, three past `1. `), loose items, HTML kept as text,
empty spans, and like spans side by side kept apart. They also check a
first item moved in by its marker's width is still a list, task boxes
are shown as typed, and an item ended by Enter on an empty one makes the
text after it a paragraph.

## bookshelf-core/src/service.rs

The "jobs" (named after the jobs in the old Rails app), as plain
functions. The UI runs them on a worker thread and sends the result back
to the main thread.

Each job is built from **network steps**, which never see the database,
and **database steps**, which never wait on the network. The Mac and
Windows apps share one connection behind a lock and take it only for the
database steps, so a slow book source never holds up the journal. The
steps of each job:

- Save a search result: `fetch_book_details`, then
  `models::find_or_create_book`, then the cover (below).
- Refresh: `models::get_book`, `Sources::refresh`, then
  `models::update_book_details` (which skips the user's edits), then the
  cover.
- A cover: `missing_cover_url`, `download_cover`, then `record_cover`.
- Update from a source: `models::get_book`, `Sources::best_match`,
  `edits::compare_for`; then, with the fields the user picked,
  `download_new_cover` (if the cover is one of them) and
  `edits::apply_match`.

GTK and the CLI give each worker thread its own connection, so they use
the combined functions, which run the same steps in order.

- `fetch_book_details`: network step. What a picked result needs that
  search doesn't give (`Sources::details`). A failure is logged and the
  book is saved without.
- `missing_cover_url`: the URL of a cover a saved book still needs, if it
  has a URL but no file.
- `download_cover`: network step. Downloads a cover. A failed download is
  logged, never an error: a book is worth keeping without its cover.
- `record_cover`: database step. Records a downloaded cover, unless the
  user set or removed the cover by hand meanwhile, in which case the file
  is deleted instead. Returns whether it was recorded.
- `download_new_cover`: network step for applying a match. When the user
  picked the source's cover, downloads it under a new name. `None` when
  the cover isn't picked; an error when it is picked but can't be had, so
  nothing is applied and the user can try again.
- `save_book_from_search`: the user picked a search result (the Rails
  `books#from_book_search`). Saves the book (deduplicated), fetches its
  description and downloads its cover. Network hiccups never fail the
  save.
- `refresh_book`: the Rails refresh job. Fetches details (and a missing
  cover) again from where the book came from. The user's edits are left
  as they are.
- `find_update` / `apply_update`: "Update from a source…", first half
  (the source's best match, compared field by field; `None` if no match)
  and second half (take the fields the user picked). `find_update` takes
  the profile looking (`viewer`), so each edited field names its editor
  for them. `apply_update` takes the profile applying (`editor`), which
  the history records.
- `bulk_cover_url`: the URL to try in a bulk download. It asks for a 404
  on a missing cover (`?default=false`) instead of a 1x1 placeholder.
- `fetch_missing_covers`: downloads covers for every book with a cover
  URL but no file. Safe to re-run: books that already have a cover are
  skipped, and so are books whose cover the user set or removed by hand.
  Used after the data import. `progress` is called once per book. Returns
  (downloaded, missing). It pauses briefly between books to be polite.

Tests cover: a known description is kept, only an edition without a
cover looks for one, saving twice gives the same book, a failed cover
never fails the job, a cover the user chose is never replaced by a
download (a download that finishes after the edit is dropped, file and
all), books with a cover are left alone, and bulk downloads ask for a
404. None of the tests reach the network: each input is one that would
be refused before a request is sent.

## bookshelf-core/src/shortcuts.rs

The keyboard shortcuts list, per platform, in one table so the three
apps' lists stay in step. Each app still wires up its own key handlers;
this is what they show the user. GTK's Keyboard Shortcuts window is
generated from the Linux list.

Linux keys are GTK accelerator strings, exactly as
`gtk::accelerator_parse` reads them (`<Control>n`, `F11`, `1`). Mac and
Windows keys are a `KeyCombo`: a key plus modifier flags, which the apps
map onto `NSEvent.ModifierFlags` plus a key equivalent, and WinUI's
`VirtualKeyModifiers` plus `VirtualKey`.

- `Platform`: Linux, Mac or Windows.
- `ShortcutGroup` / `Shortcut`: a titled group ("Writing") of actions.
  A shortcut has its keys (`accel`) and `also`: other keys that do the
  same, listed after it with "or" between. Usually none.
- `Accel`: either a GTK accelerator (Linux) or a `KeyCombo` (Mac and
  Windows).
- `KeyCombo`: a key and modifiers. `command` is ⌘ on the Mac and never
  set for Windows. `control` is ⌃ on the Mac and Ctrl on Windows.
- `Key`: a character (a lowercase letter, a digit, or punctuation like
  `,` and `?`), Return, Escape, or F1 to F12. For `?` the Shift it needs
  is implied, not in `shift`: AppKit takes "?" as the key equivalent as
  it is; on Windows it's Shift plus the `/` key (VK_OEM_2) on most
  layouts.
- `shortcuts`: the list for one platform, in the order it's shown.
- `key_label`: how a shortcut is written for people on that platform:
  "⇧⌘F" on the Mac (modifiers in Apple's ⌃⌥⇧⌘ order), "Ctrl+Shift+F" on
  Windows and Linux. The manual's shortcuts list is written with these.
- `keys_label`: all of a shortcut's keys, with "or" between: "F11 or
  Ctrl+Shift+Enter".
- `gtk_label`: "<Control>comma" becomes "Ctrl+,". Only the key names the
  table uses need their own spelling; a letter is shown uppercase, as on
  the key.
- `TABLE` and `Row`: the table itself. Each row is one action, with a
  key per platform, or none where a platform has no shortcut for it (or
  doesn't list it). The Mac lists its shortcuts in its menus instead, so
  some rows have no Mac key. `or_on_windows` adds a second Windows key
  for the same action.
- Keep the Linux column in step with the handlers in `bookshelf-app`'s
  `main.rs` (home, help), `editor.rs`, `writer.rs` and `reader.rs`.
- Full screen has a second Windows key (Ctrl+Shift+Enter) because on many
  laptops F11 is a hardware key (brightness, or HP's network settings)
  unless Fn is held. The second key is never on the function row.

Tests cover: Linux uses GTK accelerators, the Mac uses ⌘, Windows uses
Ctrl and function keys (never ⌘), labels as each platform writes keys,
Windows' second full screen key (no other Windows shortcut uses either
key; Linux and the Mac keep one key each), and every platform listing
the same actions in the same order.

## bookshelf-core/src/sources.rs

Every place to find a book, together. Two usual sources, Open Library and
Inventaire, are searched every time unless the profile picked others
(`models::search_sources`). The backups the user can pick are the Library
of Congress, the German and French national libraries, Crossref and
HathiTrust. None needs an account or a key.

A search asks every picked source at once and merges what they find.
Each source's progress is kept apart (`Search`), so the apps can show it
per source and list results as each answers. The other network steps
(thumbnails, covers, a picked result's details, a saved book's best
match) go to whichever source they're about.

Each source is a client behind the `Source` trait. Adding one means a
client, a `Provider` variant, and its arm in `Sources::client`.

Privacy: the profile's contact email goes to Open Library alone
(`with_contact`). Every other source is only ever sent search text, an
ISBN, a title and an author (and ids from its own answers). Image
requests go to the host the image is on, through that source's client.

Queries:

- `SearchBy`: what a search looks in: anything (title, author, ISBN,
  words), title, author, or ISBN.
- `Query`: one search, the text and what to look in. A title search can
  also name an author to narrow it ("Update from a source…" does, with
  `title_and_author`).
  - `isbn`: the ISBN searched for: an ISBN search's, or an "anything"
    search that's only an ISBN. `None` for anything else (or a malformed
    ISBN).
  - `words`: the words a found book must hold (see
    `inventaire::is_relevant`), for the sources whose search is loose.
- `CantSearch`: why a source wasn't asked: it only looks up ISBNs
  (HathiTrust) and this isn't one, or it can't search by this. `sentence`
  gives the status text, like "Needs an ISBN".

The `Source` trait (one place to find books). Each is a blocking client,
called from a worker thread. Every answer is untrusted: ids are checked
before they go into a request, text is clipped, and images come only from
the source's own image host.

- `cant_search`: why it can't run this search, if it can't. It isn't
  asked then.
- `search`: its results, best first. An error status is an error, not
  "nothing found".
- `first`: its best result, when only one is wanted.
- `find_by_id`: a book saved from it, looked up by its `external_id`.
  `None` if it can't look books up by id (the ISBN, then title and
  author, are tried next).
- `details`: what a picked result needs that search doesn't give (a
  description, a larger cover). Failures are logged, not errors.
- `refresh`: a saved book's details again: only what the source has,
  never the title or subtitle, and a cover only if the book has none.
- `owns_image` / `fetch_image_capped`: whether an image URL is on its
  own image host, and fetching one (at most `max` bytes).
- `best_in`: a source's best match for a saved book: by its id if it
  came from there, else by its ISBN, then its title and author.

`Sources`, the clients for every source:

- Blocking; call from a worker thread. Cheap to clone; clones share
  connections and the session's thumbnails.
- `with_contact`: the same clients, with the profile's email sent to
  Open Library. Never to any other source.
- `client`: the client for a provider; `None` for `ByHand`, which is no
  source.
- `ask`: asks one source (a network call) and gives its `Answer`.
- `search`: searches several sources at once and waits for them all. For
  apps that stream results instead, see `Search::new` and `ask`.
- `thumbnail`: a result's small cover (its `thumbnail_url`) for the list:
  the bytes, or `None` if the source has no image. Kept for the session;
  at most a few download at once. Only the sources' own image hosts are
  asked; any other URL is refused.
- `fetch_image`: a cover image, through the source whose image host it is
  on (so it never carries the email anywhere but Open Library). Any other
  https URL goes through Open Library's client, which sends the plain
  agent to hosts that aren't Open Library's.
- `details`: when a result is picked, asks its own source for what search
  didn't give. Then, if it has an ISBN and still lacks a page count,
  publisher or cover, fills those from Inventaire's edition with that
  ISBN (and Open Library's too, for a backup source's result). The ISBN
  lookup runs at the same time as the details. Failures are logged and
  the book is saved without.
- `refresh`: fetches a saved book's details again from where it came
  from. Nothing for a book added by hand.
- `best_match`: "Update from a source…": a source's best match for a
  saved book, with its details. From the book's own source it is looked
  up by id; otherwise (the id is another source's) it goes straight to
  the ISBN, then title and author. Works for a book added by hand too.

Searches in progress:

- `Answer`: one source's answer: `Found` (its results, best first; maybe
  none), `Skipped` (it can't do this kind of search), or `Failed` (offline, an
  error, too slow).
- `SourceState`: how one source's part stands: `Searching` (still
  waiting), `Found(n)` (some may be merged with another source's),
  `NothingFound`, `Skipped` (not asked: it can't do that kind of search),
  or `Unavailable` (it couldn't be searched; its results are missing).
- `Search`: a search of several sources as their answers come in. Record
  each answer as it arrives (from `Sources::ask`, on its own thread).
  - `new`: none answered yet. Sources are kept in `Provider::ALL` order
    (so the merged list doesn't depend on who answers first), each once.
    An empty list means the usual ones.
  - `record`: records an answer. One from a source it didn't ask is
    ignored.
  - `states`, `is_finished`, `failures`: every asked source with its
    state; whether every source has answered (or was skipped); the ones
    that failed, and why.
  - `results`: the results so far, merged.
  - `into_result`: the finished search, or, when every asked source
    failed, the first one's error (for apps that show one "offline"
    message).
- `merge`: several sources' results as one list, best first: each
  source's first, then each one's second, and so on, so none crowds the
  others out. A book two sources found (the same ISBN in either form, or
  the same Open Library work or edition) is listed once, where it first
  appears, as whichever copy has more details (the earlier one on a tie),
  with the other's details filling its gaps. Two results from the same
  source are never merged.
- `merge_keys`: what makes two results the same book: the ISBN (as an
  ISBN-13), and the Open Library works and editions it is or links to.
- `fill_gaps`: fills a result's empty details from another copy. The
  cover comes with its thumbnail (and Open Library cover id), so they
  always match. A description taken from the other copy keeps where it
  came from (`description_from`), so a library's abstract on an
  Inventaire result is never credited to Wikipedia.
- `fill_edition_gaps`: the details an ISBN lookup can fill in: page
  count, publisher and cover.

Tests cover: results taking turns, a book two sources found listed once
with both sets of details (same ISBN from the same source stays twice;
results without an ISBN are never merged), merging by Open Library work
(Inventaire's edition of Halo: New Blood carries its US ISBN, which Open
Library's results don't, but Inventaire links it to Open Library's work),
the Halo search end to end (Inventaire's loose search finds only
unrelated books, all dropped), per-source state, a query knowing its
ISBN, thumbnails only from cover hosts (kept answers are given without a
request, to every clone), a blank search asking nobody, "by hand"
being no source, and a description filled from another source keeping
its origin.

## bookshelf-core/src/text/mod.rs

Text logic shared by every app's writing page. It just lists the three
modules below.

## bookshelf-core/src/text/edit.rs

The formatting bar's edits, shared by every app's writing page.

Every button just edits the Markdown text (`**bold**`, `# Heading`, …),
so typing the marks by hand and using the buttons are interchangeable.
Each press comes back as one replacement, which an app applies as one
undo step, and then sets the selection it names. The rules themselves
live in `mdedit.rs`; this module finds the text they work on and turns
their answer into an edit.

- `FormatAction`: a button: bold, italic, strike, code, link, heading
  (`#` to `######`; the bar offers three; pressing the same level again
  removes it), quote, bullets, numbered.
- `expands_to_word`: with nothing selected, inline marks and links act on
  the word around the caret. The app finds that word with its own word
  rules and passes it in as the selection. Line actions just take the
  caret's line.
- `TextEdit`: replace `start..end` with `replacement`, then select
  `new_sel_start..new_sel_end` (equal means just place the caret). The
  new selection is in the edited text.
- `format_edit`: what pressing a button does, with offsets in
  characters. `None` means leave the text and selection alone (an inline
  mark on a selection of only spaces).
- `format_edit_utf16`: the same with offsets in and out in UTF-16 code
  units, which is what NSTextView (macOS) and RichEditBox (Windows) count
  in. An offset inside a surrogate pair counts as the start of that
  character. It keeps a table of each character's UTF-16 offset. The new
  selection's offsets past the edit come from the old table, shifted by
  how much the edit grew or shrank.
- `inline`: wraps or unwraps a mark. With nothing to wrap, it drops in an
  empty pair and puts the caret between. Stray spaces stay outside the
  markers ("** word**" isn't bold). It reads one more character of
  context than the marker, so a lone `*` can tell itself apart from `**`.
- `link`: makes `[text]()` and puts the caret inside the parentheses,
  ready for the URL.
- `Line`, `split_lines`, `line_at` and `lines`: one line of text (`start..end` is its text,
  `end..next` its line break). Breaks are the ones GTK's text buffer and
  Pango count: `\n`, `\r\n`, `\r` and U+2029, so Windows' `\r` paragraphs
  work too. The last line has no break, and is empty when the text ends
  with one. A line action runs over every line the selection touches (a
  selection ending at the start of a line leaves that line alone). Only
  lines that changed are replaced, keeping their breaks. Afterwards those
  whole lines are selected, or with no selection the caret goes to the
  end of the last one, ready to type.

Tests describe text with `«…»` for the selection and `‸` for the caret.
They cover: wrapping and unwrapping each mark, stray spaces, empty
pairs, italic versus bold (bold italic: bold comes off, italic can only
be added again), links, headings, quotes and lists, line handling,
backwards or out-of-range selections, emoji counting as one character,
and UTF-16 offsets counting emoji as two (including a selection after an
emoji the edit added, and after one it left alone).

## bookshelf-core/src/text/highlight.rs

Markdown syntax highlighting for the writing page, shared by every app.

Highlighting is per line: no state carries from one line to the next, so
an editor only needs to restyle the lines an edit touched. The result is
a list of spans; each app maps the kinds to its own text styles.

- `StyleKind`: what a span is: a whole `# Heading` line, bold, italic, a
  whole `> quote` line, code, strike, or `Mark` (the Markdown marks
  themselves, `**`, `#`, `- ` and so on, shown dimmed).
- `StyleSpan`: a kind and `start..end`, in characters (`spans`) or UTF-16
  code units (`spans_utf16`).
- `spans`: highlights text, offsets in characters.
- `spans_of_chars`: the same, for text already split into characters:
  whole lines of a larger text, with offsets relative to the first.
- `spans_utf16`: the same with UTF-16 offsets, what NSTextView and
  RichEditBox use. It differs from `spans` only after characters outside
  the Basic Multilingual Plane, such as emoji.
- What a line can be: `# Heading`; `> quote`; a list item (`- `, `* `,
  `+ `, `12. `, `12) `) at any indent, including a task's `[ ]` or `[x]`
  after the marker. Inline: `**bold**` or `__bold__`; `*italic*` or
  `_italic_` (underscores only at word edges); code; strike. Empty ranges
  are skipped.

Tests cover: headings and quotes covering the line, lists, nested items
at any indent (offsets right on every line), inline styles, offsets
across lines, and UTF-16 offsets (an emoji is one character but two code
units).

## bookshelf-core/src/text/lists.rs

The list keys on the writing page, shared by every app. Enter carries a
list on; Tab and Shift+Tab nest and un-nest its items. Like the
formatting bar, each key press comes back as one replacement, which an
app applies as one undo step.

- **Enter** in a list item starts the next one below, with the same
  indent and the next marker: `- `, `* ` and `+ ` stay as they are, `1. `
  and `1) ` count on, and a task (`- [ ] `, `- [x] `) gives an unticked
  one. Text after the caret moves into the new item.
- **Enter in an empty item** (only its marker) ends the list. The marker
  goes, leaving a blank line, and the caret goes below it. (In Markdown,
  a line right under an item is more of that item, so the blank line is
  needed.) With nothing above it (or a blank line), just the marker goes.
  A nested empty item un-nests one level instead, becoming the next item
  of the list it was nested in, so pressing Enter again ends that one
  too.
- **Tab** nests each list item it covers under the item above, at that
  item's text (two spaces past `- `, three past `1. `). The first item of
  a list has nothing above, so it moves in by its own marker's width.
  **Shift+Tab** brings each back out to its parent's indent.
- Anywhere else (an ordinary line, the caret in an item's marker, a
  fenced code block) there's no answer, and the app does what the key
  always does there. Shift+Enter is never a list key: it's a plain line
  break. Quotes don't carry on: a line after one joins the quote anyway.

Parts:

- `ListKey`: Enter (without modifiers), Tab, Shift+Tab.
- `list_edit`: what pressing a key does, offsets in characters. `None`:
  not a list key here, so the app does its usual thing. An edit that
  replaces nothing with nothing means the key was the list's but there's
  nothing to do (Shift+Tab on an item that isn't nested): the app should
  swallow the key and leave the text alone.
- `list_edit_utf16`: the same with UTF-16 offsets.
- `Item` and `parse_item`: a list item's line, in characters from the
  line's start: the indent's length and its width in columns (a tab
  reaches the next multiple of four, as in Markdown), where the marker
  ends and the spaces after it (1 to 4), and where the item's text starts
  (past the spaces and a task's box). `- - -` and `* * *` are rules, not
  lists. Markdown allows up to nine digits in a number. "-word" or "1.5"
  isn't an item. Five spaces or more after a marker start an indented
  code block inside the item, so only the first space belongs to the
  marker; on an empty item, one.
- `nest_width`: the columns from the indent to the item's text (a task's
  box aside): how far in an item nested under this one goes.
- `next`: the marker, spaces and box of the item after this one.
- `fenced`: for each line, whether it's inside a fenced code block (a
  fence counts as inside). Lists don't carry on in code.
- `above`: the nearest item above a line, among the lines of the same
  list, picked by its indent's width. It stops once the list is behind (a
  line of ordinary text that isn't indented under an item; indented text
  is more of an item).
- `nested_width` / `parent`: where an item nests (under the item before
  it at the same depth, at that item's text), and the item it is nested
  under.
- `enter`: Enter. A selection across lines is just replaced. The caret in
  the marker (or the indent) gives a plain line break. It uses the line's
  own break, else the one before it (the last line has none).
- `nest`: Tab and Shift+Tab. Each item's new indent is worked out from
  the text as it was. If there are items but none can move, the key is
  still theirs. The selection keeps to its text: past an indent it moves
  with the line, inside one it stays within the new indent, and a
  selection that starts a line keeps the whole line.
- `narrow`: trims a replacement to the part that changes, so an app
  retypes (and restyles) as little as it can.

Tests describe text with `«…»` for the selection, `‸` for the caret, and
`∅` in front when the key isn't the list's. They cover every rule above,
plus emoji and CJK text counting as one character, and UTF-16 offsets
counting emoji as two ("- 📚x": the emoji is two code units, so x is at
4 and the end is 5).

## bookshelf-core/src/theme.rs

Accent colours: the choices offered in Settings, and the shades each app
derives from the one picked, so a profile's accent looks the same on
every platform. Colours are `#rrggbb` strings, as stored in the settings.

- `ACCENTS`: the eight choices, Blue first (the shared palette's link
  colour, and the default), then Terracotta, Rose, Plum, Teal, Sage, Gold
  and Slate.
- `FALLBACK`: used when the stored accent isn't a colour (hand-edited, or
  from a newer version): the default blue.
- `AccentColors`: everything an app needs to paint with one accent:
  - `bg`: filled things (suggested buttons, the selected swatch,
    switches).
  - `fg`: text and icons on `bg`: near-black on light accents, else
    white.
  - `text`: the accent as text (links, highlights) on the window
    background, lightened in dark mode and darkened in light mode so it
    reads.
  - `light1`..`light3`, `dark1`..`dark3`: WinUI's accent palette
    (SystemAccentColorLight1..3 / Dark1..3). Not used by GTK. LightN is
    the accent mixed N quarters of the way to white (25%, 50%, 75%);
    DarkN the same toward black. Windows' own palette for its default
    blue lands close to these steps. As in Windows, they don't depend on
    dark mode.
- `accent_colors`: the shades for a light or dark window.
- `parse_hex`: `#rrggbb` to bytes. Anything else, including non-ASCII
  text that happens to be six bytes long, is `None` (slicing it would
  panic).
- `mix`: a colour part of the way to another, per channel, rounded.
- `luminance`: rough perceived brightness, 0 to 1 (Rec. 709 weights on
  the raw channels; close enough to pick black or white text).

Tests cover: every accent's text colour reading on every app's
background (by the WCAG 2 contrast ratio, the accessibility checks'
measure, from white to WinUI's greyest light background and from the
darkest to the lightest dark one), hex round trips, mixing, light and
dark shades (unchanged from how GTK always drew them), dark text on light
accents, a bad accent falling back to blue, and Windows' shades.

## bookshelf-core/src/thumbnails.rs

The search list's cover thumbnails, kept in memory for the session by
their image's URL, and the "turns" that keep downloads to a few at a
time. One store is shared by every source: it is used by
`Sources::thumbnail` and `OpenLibrary::search_thumbnail`.

- `MAX_FETCHES` (3): how many thumbnails download at once; the rest wait
  their turn.
- `MAX_KEPT_BYTES` (4 MB): the most thumbnail bytes kept. A medium cover
  is about 20 KB, so this holds many searches' worth.
- `MAX_KEPT` (200): the most thumbnails kept, counting "no cover"
  answers.
- `Kept`: the kept answers, oldest first. A short list searched in
  order (a few hundred at most).
- `get_or_fetch`: the kept answer for a URL, or the fetch's answer, kept
  for next time. The fetch waits its turn. Another thread may have
  fetched the same URL while this one waited, so it checks again. An
  error is not kept: the next ask tries again.
- `keep`: keeps an answer, letting go of the oldest ones past the limits.
  Something bigger than the whole budget isn't kept at all.
- `take_turn` / `Turn`: waits until fewer than `MAX_FETCHES` downloads
  are running. A download's turn is given back when the `Turn` is
  dropped, even on an error.
- A panic while holding either lock leaves its contents usable, so the
  locks ignore "poisoning".

Tests cover: answers kept within the limits, and only a few fetching at
once.

## bookshelf-core/src/winacl.rs

Windows only. Makes a file private to the current user, as `chmod 600`
does elsewhere. It is built and tested only on Windows (in CI), so it's
kept small. Its unsafe blocks keep their `SAFETY:` notes in the code.

- `restrict_to_owner`: replaces the file's access list with full access
  for the current user and SYSTEM, nobody else. The list is marked
  protected, so nothing is inherited from the folder (say, a shared or
  synced one).
- The well-known SYSTEM SID is built in a buffer of `u32`s, because a
  SID's fields need 4-byte alignment.
- `token_user`: reads this process's TOKEN_USER, which holds the current
  user's SID. The buffer is made of `u64`s so it has the alignment of the
  pointer inside it. The first call only asks for the size, and fails
  with ERROR_INSUFFICIENT_BUFFER by design.

The test checks that the file is still ours to write, read and (when the
folder goes) delete, that the list is protected (nothing inherited), and
that it has exactly two entries: the user and SYSTEM.

## bookshelf-core/src/writer.rs

The writing page's words and numbers, shared by every app.

- `AUTOSAVE_MS` (700): how long typing has to pause before the text is
  saved.
- `prompts`: questions to get you started on an empty page, depending on
  the book's shelf.
- `word_count`: words are whatever sits between spaces, Markdown marks
  included.
- `WriterLayout`: the writing page's measurements, in pixels:
  `column_width` (the widest the text column gets; the reading page uses
  it too), `wrap_gap` (space between the wrapped rows of one paragraph
  line), `line_gap` (space below each line) and `font_px` (the writing
  size, from points at 96 pixels to the inch).
- `from_settings`: the layout from a profile's settings. Line spacing:
  tight, normal or airy. Page width: narrow 600, medium 720, wide 900.
  Unknown values get the middle choice. The size is kept between 10 and
  28 points, the same bounds the GTK app puts on it.

Tests cover: prompts per shelf, splitting words on any space, the layout,
and the size bounds.

## bookshelf-core/tests/old_journals.rs

Journals written by earlier Bookshelf builds (rusqlite 0.32, SQLite
3.46) must keep opening and reading the same after a rusqlite update.
The dates and times in this file are SQL literals in the format those
builds wrote, not values written by the code under test.

- `FORMAT_1`: Bookshelf's first journal format (user_version 1), frozen.
- `a_journal_in_the_first_format_is_migrated_and_reads_the_same`: a v1
  journal is migrated to the newest format (10): migrations 2 and 3 ran
  on the old settings row, migration 6 makes an older book an Open
  Library book with nothing edited, migration 7 makes the profile search
  the usual sources, migration 10 gives the unedited book no history,
  entries are listed newest first by the stored text, and opening again
  changes nothing.
- `a_migrated_journal_keeps_edits_and_sources`: a migrated journal's
  books can be edited by hand (the edit lands in the history, with the
  profile that made it and the field it changed), and an Inventaire book
  can be saved beside an Open Library one with the same id; both last.
- `dates_and_times_are_written_as_before`: written through the models as
  the apps save them, times still read "YYYY-MM-DD HH:MM:SS[.fraction]
  +00:00".
- `a_journal_file_is_opened_with_the_same_settings`: WAL mode, foreign
  keys, a 5 second busy timeout, and change detection (`data_version` moves when another
  connection writes; `total_changes` counts this connection's own
  writes).
- `a_negative_journal_format_is_refused`.
