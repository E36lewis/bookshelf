# Issue #43: the API for two sources and hand edits

A working document for building the Linux, Mac and Windows screens on the
new core. It can be deleted once they're done.

What the core now does:

- **Two sources.** A search asks Open Library and Google Books at once and
  merges the results: best match first, each book listed once.
- **Every result and saved book knows its source**, for a "From Open
  Library" / "From Google Books" pill.
- **Hand edits.** The user can change a book's title, subtitle, author,
  publisher, year, pages, ISBN, description and cover. Each changed field
  is remembered as "edited by you", with the time of the last edit.
- **Nothing replaces an edit on its own.** Refreshes and cover downloads
  skip edited fields.
- **"Update from a source…".** The user picks a source. The core finds its
  best match for the book and compares it field by field. The app shows
  the comparison, then applies exactly the fields the user ticked.

The Mac and Windows apps use the FFI (sections 1 to 6). The GTK app uses
the core directly (section 7). Section 8 lists the app code that no longer
compiles.

Naming across the bindings: Rust `snake_case` becomes Swift `camelCase`
and C# `PascalCase`. `Option<T>` becomes `T?`, `Vec<T>` becomes `[T]` or
`T[]`, and `Vec<u8>` becomes `Data` or `byte[]`. `i64` is `Int64`/`long`
and `i32` is `Int32`/`int`. Errors are Swift `CoreError` and C#
`CoreException`.

---

## 1. Enums

### `BookSource`

Where a book's details came from.

| Rust | Swift | C# |
|---|---|---|
| `BookSource::OpenLibrary` | `.openLibrary` | `BookSource.OpenLibrary` |
| `BookSource::GoogleBooks` | `.googleBooks` | `BookSource.GoogleBooks` |

Its name for people comes from `book_source_name(source)`: "Open Library"
or "Google Books". Write the pill as "From {name}".

### `BookField`

A detail the user can edit, in form order:

| Rust | Swift | C# | `book_field_label` |
|---|---|---|---|
| `Title` | `.title` | `Title` | `title` |
| `Subtitle` | `.subtitle` | `Subtitle` | `subtitle` |
| `Author` | `.author` | `Author` | `author` |
| `Publisher` | `.publisher` | `Publisher` | `publisher` |
| `PublishedDate` | `.publishedDate` | `PublishedDate` | `year` |
| `PageCount` | `.pageCount` | `PageCount` | `pages` |
| `Isbn` | `.isbn` | `Isbn` | `ISBN` |
| `Description` | `.description` | `Description` | `description` |
| `Cover` | `.cover` | `Cover` | `cover` |

### `CoverChange`

What `edit_book` does with the cover.

| Rust | Swift | C# |
|---|---|---|
| `Keep` | `.keep` | `new CoverChange.Keep()` |
| `Remove` | `.remove` | `new CoverChange.Remove()` |
| `FromFile { path: String }` | `.fromFile(path:)` | `new CoverChange.FromFile(path)` |
| `FromBytes { bytes: Vec<u8> }` | `.fromBytes(bytes:)` | `new CoverChange.FromBytes(bytes)` |

- `Remove` means no cover, and none is filled in later.
- `FromFile` takes an absolute path to an image file. The file is read
  and checked, then a copy is kept; the user's file is left alone.
- `FromBytes` is for a pasted or dropped image.
- Both accept JPEG, PNG, GIF or WebP, at most 20 MB and 40 megapixels.
  The type is read from the bytes, never from the file name.
- On the Mac, `FromFile` needs the sandbox's access to the picked file
  while the call runs. If that's awkward, read the file in Swift and pass
  `FromBytes`.

---

## 2. Records

The ✱ marks fields that are new in existing records.

### `SearchResult` (changed)

A book found by a search, not saved yet.

| Rust | Swift | C# | |
|---|---|---|---|
| `source: BookSource` ✱ (first field) | `source` | `Source` | The pill. |
| `external_id: String` | `externalId` | `ExternalId` | An Open Library key `/works/OL…W`, or a Google volume id. |
| `title: String` | `title` | `Title` | |
| `subtitle`, `author`, `isbn`, `publisher`, `description`, `published_date`: `Option<String>` | | | `author` may list several authors, comma-separated. |
| `page_count: Option<i64>` | | | |
| `cover_url: Option<String>` | | | |
| `thumbnail_url: Option<String>` ✱ (after `cover_url`) | `thumbnailUrl` | `ThumbnailUrl` | Pass to `search_thumbnail`. None means no cover to show. |
| `cover_id: Option<i64>` | | | Open Library only. Superseded by `thumbnail_url`. |
| `edition_key: Option<String>` | | | Open Library only. |

Treat it as opaque: show it, and pass it back unchanged to
`save_search_result`.

### `BookSearch` (new)

What `search_books` returns.

| Rust | Swift | C# | |
|---|---|---|---|
| `results: Vec<SearchResult>` | `results` | `Results` | Best match first, each book once. |
| `unavailable: Vec<SourceProblem>` | `unavailable` | `Unavailable` | Sources that couldn't be searched. Empty when both answered. |

### `SourceProblem` (new)

| Rust | Swift | C# |
|---|---|---|
| `source: BookSource` | `source` | `Source` |
| `message: String` | `message` | `Message` |

`message` is a sentence ready to show. Show it quietly near the results,
for example "Google Books couldn't be searched: Google Books is turning
requests away for now…". The other source's results are still valid.

### `BookInfo` (changed)

A saved book. New fields come after `cover_path`.

| Rust | Swift | C# | |
|---|---|---|---|
| `id`, `title`, `subtitle`, `author`, `isbn`, `publisher`, `description`, `published_date`, `page_count`, `cover_path` | as before | as before | |
| `source: BookSource` ✱ | `source` | `Source` | "From Open Library". |
| `is_edited: bool` ✱ | `isEdited` | `IsEdited` | Show the "Edited by you" label. |
| `edited_fields: Vec<BookField>` ✱ | `editedFields` | `EditedFields` | In form order. |
| `edited_at_ms: Option<i64>` ✱ | `editedAtMs` | `EditedAtMs` | Unix ms of the last edit. None exactly when `is_edited` is false. |

A new cover always gets a new `cover_path`, so an image cached by path is
never stale. The old file is deleted.

### `ShelfEntry` (changed)

| Rust | Swift | C# | |
|---|---|---|---|
| `is_edited: bool` ✱ (last field) | `isEdited` | `IsEdited` | The card's pencil badge. |

### `BookEdit` (new)

The edit form when saved: every field as the form shows it. Fill it from
the `BookInfo`, apply the user's changes, and pass it whole. Only fields
that differ from the book become the user's edits. Spacing is ignored, so
a form saved unchanged changes nothing.

| Rust | Swift | C# | |
|---|---|---|---|
| `title: String` | `title` | `Title` | Required. |
| `subtitle`, `author`, `publisher`, `published_date`: `Option<String>` | | | Blank means none. Kept on one line. |
| `page_count: Option<i64>` | `pageCount` | `PageCount` | 1 to 100,000. |
| `isbn: Option<String>` | | | 10 or 13 digits, X allowed last in an ISBN-10. Spaces and dashes are fine and are dropped. |
| `description: Option<String>` | | | Line breaks are kept. |
| `cover: CoverChange` | `cover` | `Cover` | |

Fields may be up to 500 characters; the description up to 20,000.

### `FieldComparison` (new)

One row of the comparison.

| Rust | Swift | C# | |
|---|---|---|---|
| `field: BookField` | `field` | `Field` | |
| `current: Option<String>` | `current` | `Current` | The book's value. For `Cover`, the absolute path of its image. |
| `incoming: Option<String>` | `incoming` | `Incoming` | The source's value. For `Cover`, the image URL; show `incoming_cover_thumbnail_url` instead. Pages come as text ("412"). |
| `same: bool` | `same` | `Same` | Both say the same, ignoring spacing. An ISBN-10 and ISBN-13 of one book count as the same. |
| `offered: bool` | `offered` | `Offered` | The source has a value and it differs. **Show only these rows.** |
| `edited_by_you: bool` | `editedByYou` | `EditedByYou` | The current value is the user's edit, so ticking it replaces their edit. |
| `ticked: bool` | `ticked` | `Ticked` | Whether the box starts ticked. |

`ticked` is true only when the row is offered, the book has nothing there,
and the field isn't the user's edit. An edit never starts ticked.

### `BookComparison` (new)

| Rust | Swift | C# | |
|---|---|---|---|
| `book_id: String` | `bookId` | `BookId` | |
| `source: BookSource` | `source` | `Source` | |
| `found_title: String` | `foundTitle` | `FoundTitle` | "Halo: New Blood": which book was found. |
| `fields: Vec<FieldComparison>` | `fields` | `Fields` | All nine, in form order. |
| `has_changes: bool` | `hasChanges` | `HasChanges` | Any row offered. If false, say "Already up to date". |
| `incoming_cover_thumbnail_url: Option<String>` | `incomingCoverThumbnailUrl` | `IncomingCoverThumbnailUrl` | Pass to `search_thumbnail` for the cover row. |

---

## 3. `SourceMatch` (object)

A source's match for a saved book. It is kept inside the core between
showing the comparison and applying it, so what gets applied is exactly
what was shown. Swift and C# see a class (`SourceMatch`, which is
`IDisposable` in C#).

```rust
fn comparison(&self) -> BookComparison
fn edits_among(&self, fields: Vec<BookField>) -> Vec<BookField>
```

```swift
func comparison() -> BookComparison
func editsAmong(fields: [BookField]) -> [BookField]
```

```csharp
BookComparison Comparison();
BookField[] EditsAmong(BookField[] fields);
```

`edits_among(ticked)` returns which of the ticked fields would replace
the user's own edits, in form order. If it's not empty, warn before
applying, for example "This replaces your changes to: year".

---

## 4. Functions

### `Journal` methods

Every one runs synchronously. Call them off the UI thread, as now.

```rust
// Changed: now returns BookSearch (was Vec<SearchResult>)
fn search_books(&self, user_id: String, query: String) -> Result<BookSearch>
// New
fn search_thumbnail(&self, user_id: String, url: String) -> Result<Option<Vec<u8>>>
// Kept, Open Library only; use search_thumbnail instead
fn search_cover_thumbnail(&self, user_id: String, cover_id: i64) -> Result<Option<Vec<u8>>>
// Unchanged signature; now takes results from either source
fn save_search_result(&self, user_id: String, result: SearchResult) -> Result<BookInfo>
// New
fn book(&self, book_id: String) -> Result<BookInfo>
fn edit_book(&self, book_id: String, edit: BookEdit) -> Result<BookInfo>
fn find_source_match(&self, user_id: String, book_id: String, source: BookSource)
    -> Result<Option<Arc<SourceMatch>>>
fn apply_source_match(&self, user_id: String, matched: Arc<SourceMatch>, fields: Vec<BookField>)
    -> Result<BookInfo>
```

```swift
func searchBooks(userId: String, query: String) throws -> BookSearch
func searchThumbnail(userId: String, url: String) throws -> Data?
func searchCoverThumbnail(userId: String, coverId: Int64) throws -> Data?
func saveSearchResult(userId: String, result: SearchResult) throws -> BookInfo
func book(bookId: String) throws -> BookInfo
func editBook(bookId: String, edit: BookEdit) throws -> BookInfo
func findSourceMatch(userId: String, bookId: String, source: BookSource) throws -> SourceMatch?
func applySourceMatch(userId: String, matched: SourceMatch, fields: [BookField]) throws -> BookInfo
```

```csharp
BookSearch SearchBooks(string userId, string query);
byte[]? SearchThumbnail(string userId, string url);
byte[]? SearchCoverThumbnail(string userId, long coverId);
BookInfo SaveSearchResult(string userId, SearchResult result);
BookInfo Book(string bookId);
BookInfo EditBook(string bookId, BookEdit edit);
SourceMatch? FindSourceMatch(string userId, string bookId, BookSource source);
BookInfo ApplySourceMatch(string userId, SourceMatch matched, BookField[] fields);
```

`entry()` and `shelf()` carry the new `BookInfo` and `ShelfEntry` fields;
their signatures are unchanged.

### Free functions

```rust
fn book_source_name(source: BookSource) -> String
fn book_field_label(field: BookField) -> String
fn edited_line(fields: Vec<BookField>, edited_at_ms: i64, date_format: DateFormat,
               utc_offset_minutes: i32) -> Result<String>
```

```swift
func bookSourceName(source: BookSource) -> String
func bookFieldLabel(field: BookField) -> String
func editedLine(fields: [BookField], editedAtMs: Int64, dateFormat: DateFormat,
                utcOffsetMinutes: Int32) throws -> String
```

```csharp
BookshelfFfiMethods.BookSourceName(BookSource source)
BookshelfFfiMethods.BookFieldLabel(BookField field)
BookshelfFfiMethods.EditedLine(BookField[] fields, long editedAtMs, DateFormat dateFormat,
                               int utcOffsetMinutes)
```

`edited_line` writes "You changed: title, cover · Dec 10, 2026". It uses
the profile's date format and the local day, with `utc_offset_minutes` as
for `shelf`. It's empty when `fields` is.

---

## 5. Flows

### Search (the Add-a-book page)

1. Call `search_books(user, query)` and show `results` in order.
2. Give each row a pill: "From {book_source_name(source)}".
3. If `unavailable` isn't empty, add a quiet note per source with its
   `message`.
4. For each row with a `thumbnail_url`, call `search_thumbnail(user,
   url)`, a few at a time. A failure or `None` shows the blank cover. The
   core keeps answers for the session and fetches at most 3 at once.
5. On pick, call `save_search_result(user, result)` as now. For a Google
   result this fetches the volume's own page, for the full description
   and a larger cover.

### The book page

- Pill: `book.source`.
- If `book.is_edited`, show "Edited by you" with the line from
  `edited_line(book.edited_fields, book.edited_at_ms!, settings.date_format,
  offset)`.
- Shelf cards: show the pencil badge when `entry.is_edited`.

### Edit details…

1. Fill the form from `BookInfo`.
2. For the cover, offer "Choose image…" (`FromFile` or `FromBytes`),
   "No cover" (`Remove`), or leave it (`Keep`).
3. Save with `edit_book(book_id, edit)`. Show the returned `BookInfo`.
4. On an `Invalid` error, show its message by the form and keep the form
   open. Nothing was saved.
5. Books are shared, so the edit shows for every profile.

### Update from a source…

1. The user picks a source: Open Library or Google Books.
2. Call `find_source_match(user, book_id, source)`. It makes network
   calls; show a spinner.
   - `None`: "Google Books has no match for this book."
   - Error: show its message.
3. Get `cmp = match.comparison()`. If `!cmp.has_changes`, say it's
   already up to date.
4. Otherwise show `cmp.found_title`, then one row per field where
   `offered` is true:
   - current → incoming, with a box ticked per `ticked`;
   - mark rows where `edited_by_you` is true as "your edit";
   - for the cover row, show `current` (a file path) beside
     `search_thumbnail(cmp.incoming_cover_thumbnail_url)`.
5. On Apply, take `ticked = rows the user left ticked`. If
   `match.edits_among(ticked)` isn't empty, warn first: "This replaces
   your changes to: year, cover. Continue?"
6. Call `apply_source_match(user, match, ticked)` and show the returned
   `BookInfo`.
   - Exactly the ticked fields change.
   - A replaced field stops being the user's edit. When none is left,
     `is_edited` is false and `edited_at_ms` is None.
   - The book's own source and id don't change.
   - If the cover is ticked, it's downloaded first. If it can't be had,
     the call fails and nothing is applied.

Which match is found:

- From the book's own source, the match is looked up by its stored id.
- From the other source, or if that finds nothing, it's looked up by
  ISBN, then by title and author.
- Google is only ever sent the ISBN, title and author.

---

## 6. Errors and threading

All errors are `CoreError` (Swift) or `CoreException` (C#), with a
`message` that's a sentence ready to show.

| Variant | When |
|---|---|
| `Network` | A source couldn't be reached or answered with an error. The message names the source ("Couldn't connect to Google Books (…)", "Google Books is turning requests away for now (it limits how many it answers). Please try again later."). |
| `Invalid` | Refused input: a bad id, a search over 300 characters, a bad edit (blank title, too long, bad ISBN or pages, a cover that isn't a usable image or file), or a thumbnail URL that isn't a source's cover. |
| `NotFound` | No such profile or book. |
| `Database`, `Io` | As before. |

Errors by call:

- **`search_books`** fails only when both sources fail. It then returns
  Open Library's error (a `Network` one). One source failing is not an
  error: see `unavailable`.
- **`search_thumbnail`** is refused (`Invalid`) for any URL that isn't
  an https image on `covers.openlibrary.org`, `books.google.com` or
  `books.googleusercontent.com`. The check happens before any request.
- **`save_search_result`** never fails because of a description or cover
  that couldn't be fetched.
- **`edit_book`** checks everything before writing. On an error, nothing
  is saved.
- **`apply_source_match`**: if a ticked cover can't be downloaded, it
  fails and nothing is applied.

Threading: the journal's lock is held only for database steps. Network
calls, and reading and copying a picked cover file, happen outside it, so
a slow network never holds up an autosave.

---

## 7. The core, for the GTK app

The GTK app uses `bookshelf-core` directly. These are its building
blocks.

**Clients**

- `sources::Sources` replaces `OpenLibrary` as the client to hold. It is
  already in `Ctx.sources`.
- `Sources::new()`, `.with_contact(email)` (the email goes to Open
  Library only), `.open_library()` and `.google_books()`.

**Search**

- `Sources::search(query) -> Result<SearchOutcome>`. `SearchOutcome` has
  `results: Vec<NewBook>` and `failures: Vec<(Provider, Error)>`.
- `search.rs` still calls `open_library().search()`. Switch it to
  `Sources::search`.
- `Sources::thumbnail(url) -> Result<Option<Vec<u8>>>` takes a
  `NewBook.thumbnail_url`. The `Source.thumbnail` callback is keyed by
  Open Library cover id today; key it by URL instead.

**Models**

- `NewBook.provider: Provider` and `NewBook.thumbnail_url` are new.
- `Provider` is `OpenLibrary` or `GoogleBooks`, with `.name()`.
- `Book.source() -> Provider`, `Book.edited: EditedFields` (with
  `.is_empty()`, `.contains(f)` and `.fields()`), and
  `Book.edited_at: Option<DateTime<Utc>>`.

**Jobs** (`service`, now taking `&Sources`)

- `save_book_from_search`, `refresh_book` (from the book's own source;
  skips edits) and `fetch_missing_covers` (skips books whose cover the
  user set or removed).
- `record_cover` replaces a bare `models::set_cover_path` after a
  download. `set_cover_path` now returns `bool`: false when the user's
  cover was kept.
- `find_update(conn, sources, book_id, provider) -> Option<(NewBook,
  Vec<edits::FieldComparison>)>`, then `apply_update(conn, sources,
  paths, book_id, &candidate, &fields) -> Book`. Run both on a worker
  thread with its own connection, as `pick` does.

**Edits** (`edits`)

- `BookField` (with `.label()`), `BookEdit`, and `CoverEdit::{Keep,
  Remove, Image(Vec<u8>)}`.
- `edit_book(conn, paths, book_id, &edit) -> Book`.
- For a picked file, use `covers::read_image_file(path)` to read it,
  capped at 20 MB.
- `compare(&book, &candidate)` returns the same rows as the FFI's
  `FieldComparison`, with `edited` in place of `edited_by_you`. The cover
  row's `current` is a file name; resolve it with `paths.cover_file`.

**Presentation**

- `present::edited_line(&fields, edited_at, date_format, &tz)`.

---

## 8. App code the API change breaks

These sites no longer compile and need updating.

**Mac**

- `apple/BookshelfKit/Sources/BookshelfKit/JournalWorker.swift:160`:
  `searchBooks` now returns `BookSearch`.
- `apple/Bookshelf/App/AppModel.swift:607`: uses that return value.
- `SearchResult(...)` construction, which now needs `source:` first and
  `thumbnailUrl:` after `coverUrl:`:
  - `DemoJournal.swift:66,95`
  - `Tests/BookshelfKitTests/JournalWorkerTests.swift:20`
- `BookInfo(...)` and `ShelfEntry(...)` in
  `Tests/BookshelfKitTests/PresentationTests.swift:7,95`. These need the
  new trailing fields.
- `searchCoverThumbnail` (`JournalWorker.swift:168`,
  `AppModel.swift:615`) still works. Move to `searchThumbnail(url:)` to
  show Google's covers.

**Windows**

- `windows/Bookshelf.Core/JournalService.cs:139`: `SearchBooksAsync`
  returns `SearchResult[]`; it must become `BookSearch`.
- `windows/Bookshelf/Dialogs/AddBookDialog.xaml.cs:136`: uses that
  return value.
- `new SearchResult(...)`, which now takes `Source` first and
  `ThumbnailUrl` after `CoverUrl`:
  - `windows/Bookshelf.Core/DemoJournal.cs:149`
  - `windows/Bookshelf.Core.Tests/AppLogicTests.cs:140`
- `new BookInfo(...)` in `AppLogicTests.cs:145`, which needs the four new
  trailing fields.
- `SearchCoverThumbnailAsync` (`JournalService.cs:147`,
  `AddBookDialog.xaml.cs:205`) still works. Move to `SearchThumbnail`.

---

## 9. Notes and decisions

- **Google's anonymous quota.** While this was built, every anonymous
  request to the Google Books API from the dev machine was refused with
  429 ("Queries per day", limit 0, on Google's shared anonymous project).
  The fixtures are hand-written from Google's documented format for that
  reason. If that keeps up, Google results will mostly be missing, and
  searches will show Google as unavailable. The search still works from
  Open Library alone. A free API key would fix it, but it would have to
  ship inside the app.
- **Ranking.** Results alternate between the sources, best first, Open
  Library first: OL1, G1, OL2, G2, … A book both found (same ISBN, either
  form) appears once, at its first place, as whichever copy has more
  details.
- **Year.** Google's `publishedDate` (`2015-12-01`) is kept as its year,
  as Open Library gives it. Comparisons then don't flag "2015" against
  "2015-12-01".
- **Google descriptions.** On a volume's own page they come as HTML; they
  are turned into plain text with paragraphs kept.
- **Applying a match keeps the book's source.** A book from Open Library
  updated from Google Books still says "From Open Library", and is
  refreshed from Open Library (edited fields aside).
- **Saving the same book from the other source makes a second book.** A
  book is identified by (source, id). The merged search shows each book
  once, so this only happens when the user picks the other copy on
  purpose.
- **Open Library errors.** Its search used to return "no results" when
  Open Library answered with an error. It now counts as that source
  failing.
