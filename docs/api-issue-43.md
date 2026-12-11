# Issue #43: the API for many sources, hand edits and books added by hand

A working document for building the Linux, Mac and Windows screens on the
new core. It can be deleted once they're done.

What the core now does:

- **Seven sources.** Two are the **usual** ones, Open Library and
  Inventaire (open data from Wikidata). Five are **backups**: the Library
  of Congress, the German and French national libraries, Crossref and
  HathiTrust. None needs an account or an API key.
- **A search asks a set of sources at once**: by default the profile's
  "search these every time" set, which starts as the usual two. Results
  are merged as they come in: best match first, the sources taking turns,
  and each book listed once.
- **Search by** Anything, Title, Author or ISBN. Each source maps that to
  its own syntax. A source that can't do a kind of search says so in its
  status ("Needs an ISBN") instead of failing.
- **Every source has a status** while a search runs: Searching…, Found
  12, Nothing found, Needs an ISBN, or Unavailable with a reason. A
  search can run in the background and report each change as it happens.
  The Library of Congress often takes half a minute.
- **Every result and saved book knows its source**, for a "From Open
  Library" pill and a marker. The marker is a dot for Open Library, a
  square for Inventaire, an outline for the backups, and none for a book
  added by hand.
- **Hand edits.** The user can change a book's title, subtitle, author,
  publisher, year, pages, ISBN, description and cover. Each changed field
  is remembered as "edited by you", with the time of the last edit.
  Nothing replaces an edit on its own.
- **Add a book by hand**, with the edit form's fields. The pill reads
  "Added by hand".
- **"Update from a source…"** works for every book, those added by hand
  included. The user picks a source. The core finds its best match for
  the book and compares it field by field. The app shows the comparison,
  then applies exactly the fields the user ticked.

The Mac and Windows apps use the FFI (sections 1 to 6). The GTK app uses
the core directly (section 7). Section 8 lists the app code that no longer
compiles. Section 9 holds the decisions and what the sources' data is
like.

Naming across the bindings: Rust `snake_case` becomes Swift `camelCase`
and C# `PascalCase`. `Option<T>` becomes `T?`, `Vec<T>` becomes `[T]` or
`T[]`, and `Vec<u8>` becomes `Data` or `byte[]`. `i64` is `Int64`/`long`,
`i32` is `Int32`/`int`, and `u32` is `UInt32`/`uint`. Errors are Swift
`CoreError` and C# `CoreException`.

---

## 1. Enums

### `BookSource`

Where a book's details came from.

| Rust | Swift | C# | Usual | Marker |
|---|---|---|---|---|
| `OpenLibrary` | `.openLibrary` | `BookSource.OpenLibrary` | yes | Dot |
| `Inventaire` | `.inventaire` | `BookSource.Inventaire` | yes | Square |
| `AddedByHand` | `.addedByHand` | `BookSource.AddedByHand` | (no source) | Hidden |
| `LibraryOfCongress` | `.libraryOfCongress` | `BookSource.LibraryOfCongress` | backup | Outline |
| `GermanNationalLibrary` | `.germanNationalLibrary` | `BookSource.GermanNationalLibrary` | backup | Outline |
| `FrenchNationalLibrary` | `.frenchNationalLibrary` | `BookSource.FrenchNationalLibrary` | backup | Outline |
| `Crossref` | `.crossref` | `BookSource.Crossref` | backup | Outline |
| `HathiTrust` | `.hathiTrust` | `BookSource.HathiTrust` | backup | Outline |

- `book_source_name(source)` gives the source's name: "Open Library",
  "Inventaire", "Library of Congress", "German National Library",
  "French National Library", "Crossref", "HathiTrust", or "Added by hand".
- `book_source_pill(source)` gives the pill's words: "From Inventaire",
  or "Added by hand". Use it rather than building the text.
- `book_source_marker(source)` gives the marker.
- `AddedByHand` is never searched. Passed among a search's sources, it is
  ignored. Passed to `find_source_match`, it is `Invalid`.

### `SourceMarker` (new)

How a source's results are marked beside the pill, so the two usual
sources can be told apart without relying on color.

| Rust | Swift | C# | Draw |
|---|---|---|---|
| `Dot` | `.dot` | `SourceMarker.Dot` | A filled round dot (Open Library). |
| `Square` | `.square` | `SourceMarker.Square` | A filled square (Inventaire). |
| `Outline` | `.outline` | `SourceMarker.Outline` | A ring, outline only (the backups). |
| `Hidden` | `.hidden` | `SourceMarker.Hidden` | Nothing (added by hand). |

### `SearchBy` (new)

What a search looks in.

| Rust | Swift | C# | |
|---|---|---|---|
| `Anything` | `.anything` | `SearchBy.Anything` | Title, author, words, or an ISBN on its own. |
| `Title` | `.title` | `SearchBy.Title` | |
| `Author` | `.author` | `SearchBy.Author` | |
| `Isbn` | `.isbn` | `SearchBy.Isbn` | 10 or 13 digits; spaces and dashes are fine. |

How each source handles it:

| Source | Anything | Title | Author | ISBN |
|---|---|---|---|---|
| Open Library | `q=` | `title=` | `author=` | `q=isbn:…` |
| Inventaire | text search, filtered | the same | the same | ISBN lookup |
| Library of Congress | text search, filtered | the same | the same | **Skipped: "Can't search by ISBN"** |
| German National Library | `woe=` | `tit=` | `per=` | `num=` |
| French National Library | `bib.anywhere` | `bib.title` | `bib.author` | `bib.isbn` |
| Crossref | `query.bibliographic` | the same | `query.author` | `filter=isbn:` |
| HathiTrust | an ISBN only | **Skipped: "Needs an ISBN"** | **Skipped** | ISBN lookup |

- An Anything search that is an ISBN is looked up as one, wherever the
  source can do that.
- "Filtered" means a result must hold the search's words. Inventaire's
  and the Library of Congress's text searches match loosely. Without the
  filter, "halo new blood" lists paintings and TV plays.

### `SourceState` (new)

How one source's part of a search stands.

| Rust | Swift | C# | Show |
|---|---|---|---|
| `Searching` | `.searching` | `SourceState.Searching` | "Searching…" |
| `Found { count: u32 }` | `.found(count:)` | `SourceState.Found(Count)` | "Found 12". Some of them may be merged with another source's copy. |
| `NothingFound` | `.nothingFound` | `SourceState.NothingFound` | "Nothing found" |
| `Skipped { reason: String }` | `.skipped(reason:)` | `SourceState.Skipped(Reason)` | `reason`: "Needs an ISBN", "Can't search by ISBN". |
| `Unavailable { message: String }` | `.unavailable(message:)` | `SourceState.Unavailable(Message)` | `message`, a sentence: "Couldn't connect to the Library of Congress (…)". |

### `BookField`

A detail the user can edit, in form order. Unchanged.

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

What `edit_book` and `add_book` do with the cover.

| Rust | Swift | C# |
|---|---|---|
| `Keep` | `.keep` | `new CoverChange.Keep()` |
| `Remove` | `.remove` | `new CoverChange.Remove()` |
| `FromFile { path: String }` | `.fromFile(path:)` | `new CoverChange.FromFile(path)` |
| `FromBytes { bytes: Vec<u8> }` | `.fromBytes(bytes:)` | `new CoverChange.FromBytes(bytes)` |

- `Remove` means no cover, and none is filled in later. For `add_book`,
  `Keep` and `Remove` both mean no cover.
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

The ✱ marks what is new or changed since the app code was last built.

### `SourceInfo` (new)

One source to search, from `book_sources()`. Use it for the "Advanced
search" list and the "Search these every time" setting.

| Rust | Swift | C# | |
|---|---|---|---|
| `source: BookSource` | `source` | `Source` | |
| `name: String` | `name` | `Name` | "Library of Congress" |
| `note: String` | `note` | `Note` | One line about it (below). |
| `usual: bool` | `usual` | `Usual` | One of the usual two. The backups are the rest. |
| `marker: SourceMarker` | `marker` | `Marker` | |

The notes:

| Source | Note |
|---|---|
| Open Library | Most books, with covers and descriptions |
| Inventaire | Open data from Wikidata · best for well-known books |
| Library of Congress | US library catalogue · slow, up to 30 s · no covers |
| German National Library | Best for German books · no covers |
| French National Library | Best for French books · no covers |
| Crossref | Academic and research books |
| HathiTrust | ISBN searches only |

### `SearchResult` (changed)

A book found by a search, not saved yet.

| Rust | Swift | C# | |
|---|---|---|---|
| `source: BookSource` ✱ (first field) | `source` | `Source` | The pill and marker. |
| `external_id: String` | `externalId` | `ExternalId` | The source's id: an Open Library key `/works/OL…W`, an Inventaire entity `wd:Q190192`, a catalogue's record number, or a DOI. |
| `title: String` | `title` | `Title` | |
| `subtitle`, `author`, `isbn`, `publisher`, `description`, `published_date`: `Option<String>` | | | `author` may list several authors, comma-separated. |
| `page_count: Option<i64>` | | | |
| `cover_url: Option<String>` | | | Only Open Library and Inventaire have covers. |
| `thumbnail_url: Option<String>` ✱ (after `cover_url`) | `thumbnailUrl` | `ThumbnailUrl` | Pass to `search_thumbnail`. None means no cover to show. |
| `cover_id: Option<i64>` | | | Open Library only. Superseded by `thumbnail_url`. |
| `edition_key: Option<String>` | | | Open Library only. |
| `description_from: Option<BookSource>` ✱ (last, default None) | `descriptionFrom` | `DescriptionFrom` | Where the description came from when another source filled it. Leave as it comes. |

Treat it as opaque: show it, and pass it back unchanged to
`save_search_result`. A book found by two sources comes once, as the
fuller copy with its gaps (pages, publisher, cover) filled from the
other.

### `SourceStatus` (new)

| Rust | Swift | C# |
|---|---|---|
| `source: BookSource` | `source` | `Source` |
| `state: SourceState` | `state` | `State` |

### `BookSearch` (new)

A search of several sources, as it stands. `search_books` returns it
finished. A `SearchHandle` gives it again each time a source answers.

| Rust | Swift | C# | |
|---|---|---|---|
| `results: Vec<SearchResult>` | `results` | `Results` | Merged so far: best match first, the sources taking turns, each book once. |
| `sources: Vec<SourceStatus>` | `sources` | `Sources` | Every asked source, in `book_sources()` order. |
| `finished: bool` | `finished` | `Finished` | Every source has answered or was skipped. |

Results can reorder as more sources answer: an earlier book may gain a
cover from a later source. Replace the whole list on each update.

### `BookInfo` (changed)

A saved book. New fields come after `cover_path`.

| Rust | Swift | C# | |
|---|---|---|---|
| `id`, `title`, `subtitle`, `author`, `isbn`, `publisher`, `description`, `published_date`, `page_count`, `cover_path` | as before | as before | |
| `source: BookSource` ✱ | `source` | `Source` | For the pill. |
| `is_edited: bool` ✱ | `isEdited` | `IsEdited` | Show the "Edited by you" label. |
| `edited_fields: Vec<BookField>` ✱ | `editedFields` | `EditedFields` | In form order. |
| `edited_at_ms: Option<i64>` ✱ | `editedAtMs` | `EditedAtMs` | Unix ms of the last edit. None exactly when `is_edited` is false. |
| `editors: Vec<BookEditor>` ✱ | `editors` | `Editors` | Who made the edits still on the book, latest first: `BookEditor { user_id: Option<String>, name: Option<String> }` (both None for a removed profile). More than one means "Multiple editors". Use `edited_pill`/`edited_line` rather than building words from it. |
| `description_credit: Option<String>` ✱ | `descriptionCredit` | `DescriptionCredit` | Show exactly this under the description when set ("Description from Wikipedia (CC BY-SA)"). The core sets it only when the description really is Inventaire's Wikipedia text and wasn't edited. |

A new cover always gets a new `cover_path`, so an image cached by path is
never stale. The old file is deleted.

### `ShelfEntry` (changed)

| Rust | Swift | C# | |
|---|---|---|---|
| `is_edited: bool` ✱ | `isEdited` | `IsEdited` | The card's pencil badge. |
| `edited_words: Option<String>` ✱ (last field) | `editedWords` | `EditedWords` | The badge's tooltip and spoken label: "Edited by you", "Edited by Sam" or "Edited". |

### `BookEdit` (new)

The edit form when saved, and the "Add by hand" form. Every field is
passed as the form shows it. For an edit, fill it from the `BookInfo`,
apply the user's changes, and pass it whole. Only fields that differ from
the book become the user's edits. Spacing is ignored, so a form saved
unchanged changes nothing.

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
| `edited: bool` | `edited` | `Edited` | The current value was entered by a profile (or the book was added by hand), so ticking it replaces that edit. |
| `ticked: bool` | `ticked` | `Ticked` | Whether the box starts ticked. |
| `editor: Option<EditedBy>` ✱ | `editor` | `Editor` | Who changed this detail last, as the viewer sees it: `You`, `Named { name }` or `Someone` (profile removed). Set when `edited`. |

`ticked` is true only when the row is offered, the book has nothing there,
and the field isn't the user's. A user's value never starts ticked. For a
book added by hand, every field it has a value in counts as the user's.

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

## 3. Objects

Swift and C# see classes. In C# they are `IDisposable`.

### `SearchHandle` (new)

A search running in the background, one thread per source, from
`start_search`.

```rust
fn latest(&self) -> BookSearch              // never waits
fn next_update(&self) -> Option<BookSearch> // blocks until the next change
fn is_finished(&self) -> bool
fn cancel(&self)
```

```swift
func latest() -> BookSearch
func nextUpdate() -> BookSearch?
func isFinished() -> Bool
func cancel()
```

```csharp
BookSearch Latest();
BookSearch? NextUpdate();
bool IsFinished();
void Cancel();
```

- `next_update` blocks: call it in a loop on a worker thread, never on
  the UI thread. The first call answers at once, with every source
  "Searching…". Each later call answers when another source has answered
  (a skipped source answers at once). It returns `None` once the finished state has been given,
  or after `cancel`.
- Every source has a timeout, 45 s at the most, so the loop always ends.
- `cancel` (or dropping the handle) stops listening: a waiting
  `next_update` returns `None`, and later answers are dropped. A source
  still being asked finishes on its own in the background. Cancel when
  the user types a new search or closes the page.
- `latest` suits a UI that polls on a timer instead of looping.

### `SourceMatch`

A source's match for a saved book. It is kept inside the core between
showing the comparison and applying it, so what gets applied is exactly
what was shown. Unchanged.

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
the user's own values, in form order. If it's not empty, warn before
applying, for example "This replaces your changes to: year".

---

## 4. Functions

### `Journal` methods

Every one runs synchronously. Call them off the UI thread, as now.

```rust
// Changed: takes what to search by and which sources; returns BookSearch
fn search_books(&self, user_id: String, query: String, by: SearchBy,
                sources: Vec<BookSource>) -> Result<BookSearch>
// New: the same search in the background; returns at once
fn start_search(&self, user_id: String, query: String, by: SearchBy,
                sources: Vec<BookSource>) -> Result<Arc<SearchHandle>>
// New: "Search these every time"
fn search_sources(&self, user_id: String) -> Result<Vec<BookSource>>
fn set_search_sources(&self, user_id: String, sources: Vec<BookSource>) -> Result<()>
// New
fn search_thumbnail(&self, user_id: String, url: String) -> Result<Option<Vec<u8>>>
// Kept, Open Library only; use search_thumbnail instead
fn search_cover_thumbnail(&self, user_id: String, cover_id: i64) -> Result<Option<Vec<u8>>>
// Unchanged signature; takes results from any source
fn save_search_result(&self, user_id: String, result: SearchResult) -> Result<BookInfo>
// New
fn add_book(&self, user_id: String, edit: BookEdit) -> Result<BookInfo>
fn book(&self, book_id: String) -> Result<BookInfo>
fn book_history(&self, user_id: String, book_id: String, date_format: DateFormat,
                utc_offset_minutes: i32) -> Result<Vec<HistoryLine>>
fn edit_book(&self, user_id: String, book_id: String, edit: BookEdit) -> Result<BookInfo>
fn find_source_match(&self, user_id: String, book_id: String, source: BookSource)
    -> Result<Option<Arc<SourceMatch>>>
fn apply_source_match(&self, user_id: String, matched: Arc<SourceMatch>, fields: Vec<BookField>)
    -> Result<BookInfo>
```

```swift
func searchBooks(userId: String, query: String, by: SearchBy, sources: [BookSource]) throws -> BookSearch
func startSearch(userId: String, query: String, by: SearchBy, sources: [BookSource]) throws -> SearchHandle
func searchSources(userId: String) throws -> [BookSource]
func setSearchSources(userId: String, sources: [BookSource]) throws
func searchThumbnail(userId: String, url: String) throws -> Data?
func searchCoverThumbnail(userId: String, coverId: Int64) throws -> Data?
func saveSearchResult(userId: String, result: SearchResult) throws -> BookInfo
func addBook(userId: String, edit: BookEdit) throws -> BookInfo
func book(bookId: String) throws -> BookInfo
func bookHistory(userId: String, bookId: String, dateFormat: DateFormat,
                 utcOffsetMinutes: Int32) throws -> [HistoryLine]
func editBook(userId: String, bookId: String, edit: BookEdit) throws -> BookInfo
func findSourceMatch(userId: String, bookId: String, source: BookSource) throws -> SourceMatch?
func applySourceMatch(userId: String, matched: SourceMatch, fields: [BookField]) throws -> BookInfo
```

```csharp
BookSearch SearchBooks(string userId, string query, SearchBy by, BookSource[] sources);
SearchHandle StartSearch(string userId, string query, SearchBy by, BookSource[] sources);
BookSource[] SearchSources(string userId);
void SetSearchSources(string userId, BookSource[] sources);
byte[]? SearchThumbnail(string userId, string url);
byte[]? SearchCoverThumbnail(string userId, long coverId);
BookInfo SaveSearchResult(string userId, SearchResult result);
BookInfo AddBook(string userId, BookEdit edit);
BookInfo Book(string bookId);
HistoryLine[] BookHistory(string userId, string bookId, DateFormat dateFormat, int utcOffsetMinutes);
BookInfo EditBook(string userId, string bookId, BookEdit edit);
SourceMatch? FindSourceMatch(string userId, string bookId, BookSource source);
BookInfo ApplySourceMatch(string userId, SourceMatch matched, BookField[] fields);
```

- **`sources` empty** means the profile's "search these every time" set.
  Pass a set for "Advanced search", or for "Try the backups" (every
  `SourceInfo` that isn't `usual`). `AddedByHand` and repeats are ignored.
- **`search_sources`** returns the profile's set in `book_sources()`
  order: the usual two unless the profile picked others.
- **`set_search_sources`** needs at least one source (`Invalid`
  otherwise: "pick at least one source to search"). The usual two are
  saved as no choice, so a profile left on them follows any later change
  to the usual set.
- **`add_book`** saves the book only. Add it to a shelf with
  `add_to_shelf`, as after `save_search_result`.
- `entry()` and `shelf()` carry the new `BookInfo` and `ShelfEntry` fields;
  their signatures are unchanged.

### Free functions

```rust
fn book_sources() -> Vec<SourceInfo>
fn book_source_name(source: BookSource) -> String
fn book_source_pill(source: BookSource) -> String
fn book_source_marker(source: BookSource) -> SourceMarker
fn book_field_label(field: BookField) -> String
fn edited_pill(book: BookInfo, viewer_user_id: String) -> Option<String>
fn edited_line(book: BookInfo, viewer_user_id: String, date_format: DateFormat,
               utc_offset_minutes: i32) -> Result<Option<String>>
fn edit_mark(who: EditedBy) -> String
fn replace_warning(edits: Vec<ReplacedEdit>) -> Option<String>
fn replace_button(who: Vec<EditedBy>, ticked: u32) -> String
fn replace_tail(who: Vec<EditedBy>) -> String
```

```swift
func bookSources() -> [SourceInfo]
func bookSourceName(source: BookSource) -> String
func bookSourcePill(source: BookSource) -> String
func bookSourceMarker(source: BookSource) -> SourceMarker
func bookFieldLabel(field: BookField) -> String
func editedPill(book: BookInfo, viewerUserId: String) -> String?
func editedLine(book: BookInfo, viewerUserId: String, dateFormat: DateFormat,
                utcOffsetMinutes: Int32) throws -> String?
func editMark(who: EditedBy) -> String
func replaceWarning(edits: [ReplacedEdit]) -> String?
func replaceButton(who: [EditedBy], ticked: UInt32) -> String
func replaceTail(who: [EditedBy]) -> String
```

```csharp
BookshelfFfiMethods.BookSources()
BookshelfFfiMethods.BookSourceName(BookSource source)
BookshelfFfiMethods.BookSourcePill(BookSource source)
BookshelfFfiMethods.BookSourceMarker(BookSource source)
BookshelfFfiMethods.BookFieldLabel(BookField field)
BookshelfFfiMethods.EditedPill(BookInfo book, string viewerUserId)
BookshelfFfiMethods.EditedLine(BookInfo book, string viewerUserId, DateFormat dateFormat,
                               int utcOffsetMinutes)
BookshelfFfiMethods.EditMark(EditedBy who)
BookshelfFfiMethods.ReplaceWarning(ReplacedEdit[] edits)
BookshelfFfiMethods.ReplaceButton(EditedBy[] who, uint ticked)
BookshelfFfiMethods.ReplaceTail(EditedBy[] who)
```

- `book_sources()` lists the seven sources to search, usual ones first,
  in the order results are merged. "Added by hand" isn't among them.
- `edited_pill` gives "Edited by you" when the viewer made the edits
  still on the book, "Edited by Sam" for another profile, "Edited" when
  that profile is gone, and "Multiple editors" when the edits come from
  more than one profile (`editors` has more than one entry). None when
  the book isn't edited.
- `edited_line` writes "You changed: title, cover · Dec 10, 2026" (or
  "Sam changed: …", "Changed: …", "Sam and you changed: …") on the same
  rule. It uses the profile's
  date format and the local day, with `utc_offset_minutes` as for
  `shelf`. None when the book isn't edited.
- The update sheet's words name whose edit each detail is, from
  `FieldComparison.editor`:
  - `edit_mark(row.editor ?? Someone)`: "✎ Your edit", "✎ Sam’s edit" or
    "✎ Edited".
  - `replace_warning(edits)`, one `ReplacedEdit { name, who }` per ticked
    edited row: "This replaces your edit: Title.", "This replaces 2 of
    Sam’s edits: Title, Cover.", "This replaces an edit: Title.", and for
    different people "This replaces 2 edits by Ann and Sam: Title,
    Author."; None when `edits` is empty.
  - `replace_button(who, ticked)`, with the editors of the ticked edited
    rows: "Nothing ticked", "Use 2 ticked", "Replace my edit and use 2",
    "Replace Sam’s edits and use 3", "Replace the edit and use 2",
    "Replace 2 edits and use 3".
  - `replace_tail(who)`: "What you wrote there will be gone, though you
    can always edit it again." ("What Sam wrote…", or "What was
    written…" for a removed profile or several people).
- `book_history` lists every change to a book, newest first:
  `HistoryLine { text, day, at_ms }`, such as "Sam changed author",
  "You took cover, year from Inventaire" or "You added this book by
  hand", with the day in the profile's date format.

---

## 5. Flows

### Search (the Add-a-book page)

1. A "Search by" choice: Anything, Title, Author, ISBN. Anything is the
   default.
2. Call `start_search(user, query, by, [])` and loop on
   `handle.next_update()` on a worker thread. On each update, back on the
   UI thread:
   - replace the result list with `update.results`;
   - show each `update.sources` entry's state beside its name, quietly:
     "Searching…", "Found 12", "Nothing found", the skip `reason`, or the
     `message`.
   Simpler, with no live statuses: `search_books(user, query, by, [])`
   waits for every source.
3. Give each row a pill, `book_source_pill(result.source)`, with its
   marker.
4. For each row with a `thumbnail_url`, call `search_thumbnail(user,
   url)`, a few at a time. A failure or `None` shows the blank cover. The
   core keeps answers for the session and fetches at most 3 at once.
5. Offer "Try the backups" under the results: the same search with every
   source where `usual` is false. Offer "Add it by hand" too.
6. On pick, call `save_search_result(user, result)` as now. It fetches
   the full description and a larger cover. For an Inventaire result the
   description is the Wikipedia article's opening. For a backup source's
   pick, missing pages, publisher and cover are looked up by ISBN from
   Open Library and Inventaire.

### "Search these every time" (settings)

List `book_sources()`, each with a check box, its name, note and marker,
and the usual ones first. Check the ones in `search_sources(user)`. Save
with `set_search_sources(user, checked)`; refuse to save none (the core
does too).

### Add a book by hand

1. The edit form, empty, with the same fields and cover choices.
2. Save with `add_book(user, edit)`. On `Invalid`, show the message by the form
   and keep it open; nothing was saved.
3. Add the returned book to a shelf with `add_to_shelf`.
4. The book's pill reads "Added by hand", with no marker. It isn't shown
   as edited: `is_edited` is false and `edited_fields` is empty. Later
   edits to it are recorded as usual.

### The book page

- Pill: `book_source_pill(book.source)`.
- If `edited_pill(book, viewer)` is set, show it, with the line from
  `edited_line(book, viewer, settings.date_format, offset)`.
- Under the description, show `book.description_credit` when set.
- Shelf cards: show the pencil badge when `entry.is_edited`, with
  `entry.edited_words` as its tooltip and spoken label.

### Edit details…

1. Fill the form from `BookInfo`.
2. For the cover, offer "Choose image…" (`FromFile` or `FromBytes`),
   "No cover" (`Remove`), or leave it (`Keep`).
3. Save with `edit_book(user_id, book_id, edit)`, passing the open profile. Show the returned `BookInfo`.
4. On an `Invalid` error, show its message by the form and keep the form
   open. Nothing was saved.
5. Books are shared, so the edit shows for every profile, with the
   editor's name. Say so on the form: "Changes this book for everyone who
   uses Bookshelf on this computer."

### Update from a source…

1. The user picks a source from `book_sources()`. Show the usual ones
   first; the backups can sit behind "More sources".
2. Call `find_source_match(user, book_id, source)`. It makes network
   calls; show a spinner. The Library of Congress may take half a minute.
   - `None`: "{name} has no match for this book."
   - Error: show its message.
3. Get `cmp = match.comparison()`. If `!cmp.has_changes`, say it's
   already up to date.
4. Otherwise show `cmp.found_title`, then one row per field where
   `offered` is true:
   - current → incoming, with a box ticked per `ticked`;
   - mark rows where `edited` is true with `edit_mark(row.editor ?? Someone)`;
   - for the cover row, show `current` (a file path) beside
     `search_thumbnail(cmp.incoming_cover_thumbnail_url)`.
5. On Apply, take `ticked = rows the user left ticked`. If
   `match.edits_among(ticked)` isn't empty, warn first with
   `replace_warning` and `replace_tail`, and label the button with
   `replace_button`.
6. Call `apply_source_match(user, match, ticked)` and show the returned
   `BookInfo`.
   - Exactly the ticked fields change.
   - A replaced field stops being the user's edit. When none is left,
     `is_edited` is false and `edited_at_ms` is None.
   - The book's own source and id don't change. A book added by hand
     stays "Added by hand".
   - If the cover is ticked, it's downloaded first. If it can't be had,
     the call fails and nothing is applied.

Which match is found:

- From the book's own source, the match is looked up by its stored id.
- From another source, or if that finds nothing, it's looked up by ISBN,
  then by title and author. A book added by hand always goes this way.
- A source that can't search that way is passed over: HathiTrust only
  tries the ISBN, and the Library of Congress only the title and author.
- Only Open Library is sent the profile's email. Every other source is
  sent nothing but the ISBN, title and author.

---

## 6. Errors and threading

All errors are `CoreError` (Swift) or `CoreException` (C#), with a
`message` that's a sentence ready to show.

| Variant | When |
|---|---|
| `Network` | A source couldn't be reached, was too slow, or answered with an error. The message names the source: "Couldn't connect to Inventaire (…)", "Crossref is turning requests away for now (it limits how many it answers). Please try again later." |
| `Invalid` | Refused input: a bad id, a search over 300 characters, a bad edit or new book (blank title, too long, bad ISBN or pages, a cover that isn't a usable image or file), a thumbnail URL that isn't a source's cover, no sources to save, or `AddedByHand` where a source is needed. |
| `NotFound` | No such profile or book. |
| `Database`, `Io` | As before. |

Errors by call:

- **`search_books`** fails only when every asked source fails. It then
  returns the first one's error (a `Network` one). Some sources failing
  is not an error: see each one's `state`. A source that was skipped
  hasn't failed.
- **`start_search`** fails only for a bad profile or query. Failures
  while searching show in the sources' states, never as an error.
- **`search_thumbnail`** is refused (`Invalid`) for any URL that isn't
  an https image on `covers.openlibrary.org` or Inventaire's image path
  (`inventaire.io/img/entities/…`). The check happens before any request.
- **`save_search_result`** never fails because of a description or cover
  that couldn't be fetched.
- **`edit_book`** and **`add_book`** check everything before writing. On
  an error, nothing is saved.
- **`apply_source_match`**: if a ticked cover can't be downloaded, it
  fails and nothing is applied.

Threading:

- The journal's lock is held only for database steps. Network calls, and
  reading and copying a picked cover file, happen outside it, so a slow
  source never holds up an autosave.
- `start_search` starts one thread per asked source. The handle can be
  read from any thread.
- Timeouts: the Library of Congress 45 s; the national libraries,
  Crossref and HathiTrust 20 s; Open Library and Inventaire 10 s.

---

## 7. The core, for the GTK app

The GTK app uses `bookshelf-core` directly. These are its building
blocks.

**Clients**

- `sources::Sources` is the client to hold; it is already in
  `Ctx.sources`. It is cheap to clone, and clones share the thumbnail
  cache.
- `Sources::new()`, `.with_contact(email)` (the email goes to Open
  Library only), `.open_library()` and `.inventaire()`.

**Search**

- `sources::Query::new(SearchBy, text)`, or `Query::anything(text)`.
- All at once, waiting: `Sources::search(&query, &providers) -> Search`.
  Then `search.results()`, `search.states()` and `search.failures()`;
  `search.into_result()` is an error only if every asked source failed.
- Streamed: build `Search::new(&providers)`, then on one worker thread
  per provider in `search.asked()` call `sources.ask(provider, &query) ->
  Answer`. Send each `(provider, answer)` to the main loop and
  `search.record(provider, answer)` there, then redraw from
  `search.results()` and `search.states()`. `ask` holds no lock, and a
  failure comes back as `Answer::Failed`, never as an error.
- `SourceState` is `Searching`, `Found(n)`, `NothingFound`,
  `Skipped(CantSearch)` (`.sentence()` gives the words) or
  `Unavailable(&Error)` (`.user_message()`).
- `search.rs` still calls `open_library().search()` through
  `Source::open_library`. Switch it to the above.
- `Sources::thumbnail(url) -> Result<Option<Vec<u8>>>` takes a
  `NewBook.thumbnail_url`. The `Source.thumbnail` callback is keyed by
  Open Library cover id today; key it by URL instead. Inventaire's
  thumbnails are WebP: GTK needs the WebP pixbuf loader
  (`webp-pixbuf-loader`) to show them.
- The profile's sources: `models::search_sources(conn, user_id) ->
  Vec<Provider>` and `models::set_search_sources(conn, user_id,
  &[Provider])`.

**Models**

- `NewBook.provider: Provider` and `NewBook.thumbnail_url` are new.
  `NewBook.open_library_ids` is used while merging and isn't stored.
- `Provider` is `OpenLibrary`, `Inventaire`, `ByHand`,
  `LibraryOfCongress`, `GermanNationalLibrary`, `FrenchNationalLibrary`,
  `Crossref` or `HathiTrust`, with `.name()`, `.pill()`, `.note()`,
  `.marker()` and `.is_usual()`. `Provider::ALL` lists the seven to
  search; `Provider::usual()` and `Provider::backups()` split them.
- `Book.source() -> Provider`, `Book.edited: EditedFields` (with
  `.is_empty()`, `.contains(f)` and `.fields()`), and
  `Book.edited_at: Option<DateTime<Utc>>`.

**Jobs** (`service`, taking `&Sources`)

- `save_book_from_search`, `refresh_book` (from the book's own source;
  skips edits; does nothing for a book added by hand) and
  `fetch_missing_covers` (skips books whose cover the user set or
  removed).
- `record_cover` replaces a bare `models::set_cover_path` after a
  download. `set_cover_path` returns `bool`: false when the user's cover
  was kept.
- `find_update(conn, sources, viewer, book_id, provider) ->
  Option<(NewBook, Vec<edits::FieldComparison>)>`, then
  `apply_update(conn, sources, paths, user_id, book_id, &candidate,
  &fields) -> Book`. Run both on a worker
  thread with its own connection, as `pick` does.

**Edits** (`edits`)

- `BookField` (with `.label()`), `BookEdit`, and `CoverEdit::{Keep,
  Remove, Image(Vec<u8>)}`.
- `edit_book(conn, paths, user_id, book_id, &edit) -> Book`.
- `add_book(conn, paths, user_id, &edit) -> Book` adds a book by hand.
- Each of these, and `apply_match`, writes one `book_changes` row
  (`history::record`).
- For a picked file, use `covers::read_image_file(path)` to read it,
  capped at 20 MB.
- `compare_for(conn, &book, &candidate, viewer)` returns the same rows as
  the FFI's `FieldComparison`, each edited row naming its `editor`. The cover
  row's `current` is a file name; resolve it with `paths.cover_file`.

**Presentation**

- `present::edited_line(&who, &fields, edited_at, date_format, &tz)`.
- `present::edit_mark`, `replace_warning`, `replace_button`,
  `replace_tail`: the update sheet's words, given each edit's
  `models::Editor`.
- `history::book_editors(conn, &book, viewer) -> Option<Editors>` (`pill`,
  and `edited_line` takes it); `history::book_history(conn, book_id,
  viewer)` with `present::change_line`/`change_day` for the history.

---

## 8. App code the API change breaks

These sites no longer compile and need updating. The line numbers are
from `main` as of this branch.

**Mac**

- `apple/BookshelfKit/Sources/BookshelfKit/JournalWorker.swift:160,162`:
  `searchBooks(userId:query:)` now needs `by:` and `sources:` and returns
  `BookSearch`. Pass `by: .anything, sources: []` for today's behavior,
  or move to `startSearch` for live statuses.
- `apple/Bookshelf/App/AppModel.swift:607`: uses that return value
  (`.results`).
- `SearchResult(...)` construction, which now needs `source:` first and
  `thumbnailUrl:` after `coverUrl:`:
  - `apple/BookshelfKit/Sources/BookshelfKit/DemoJournal.swift:66,95`
  - `apple/BookshelfKit/Tests/BookshelfKitTests/JournalWorkerTests.swift:20`
- `BookInfo(...)` and `ShelfEntry(...)` in
  `apple/BookshelfKit/Tests/BookshelfKitTests/PresentationTests.swift:7,95`.
  These need the new trailing fields.
- `searchCoverThumbnail` (`JournalWorker.swift`, `AppModel.swift`) still
  works. Move to `searchThumbnail(url:)` to show Inventaire's covers.
  macOS shows WebP natively.

**Windows**

- `windows/Bookshelf.Core/JournalService.cs:139-140`: `SearchBooksAsync`
  calls `SearchBooks(userId, query)` and returns `SearchResult[]`. It now
  needs `SearchBy` and `BookSource[]` and returns `BookSearch`.
- `windows/Bookshelf/Dialogs/AddBookDialog.xaml.cs:136`: uses that
  return value.
- `new SearchResult(...)`, which now takes `Source` first and
  `ThumbnailUrl` after `CoverUrl`:
  - `windows/Bookshelf.Core/DemoJournal.cs:149`
  - `windows/Bookshelf.Core.Tests/AppLogicTests.cs:140`
- `new BookInfo(...)` in `AppLogicTests.cs:145`, which needs the four new
  trailing fields.
- `SearchCoverThumbnailAsync` still works. Move to `SearchThumbnail`.
  Inventaire's thumbnails are WebP: WinUI's `BitmapImage` decodes WebP
  through the Windows WebP codec (Web Media Extensions), installed by
  default on current Windows 10 and 11. Check a stripped-down install.
- A `SearchHandle` is `IDisposable`: dispose it (after `Cancel()`) when
  a new search starts or the dialog closes.

**GTK**

- It still compiles. It searches Open Library only, through
  `Source::open_library(sources.open_library())` in
  `bookshelf-app/src/search.rs:68`. See section 7 to move it to every
  source.

---

## 9. Notes and decisions

### Decisions

- **Every change is kept in a history** (migration 10, `book_changes`):
  hand edits, updates from a source and adds by hand, each with the
  profile, the details and the time. Each edited detail belongs to
  whoever changed it last, so two people editing one book show as
  "Multiple editors", and the update sheet names each detail's editor.
  The history opens from that pill or from "Edit history…" on any edited
  book. Edits made before this change move into the history, and
  `books.edited_by` (migration 8) is dropped.

- **Google Books is gone**, replaced by Inventaire. Google refused every
  anonymous request with 429 (a daily quota of 0 on its shared project),
  and a key would have had to ship inside the app. Provider number 1 is
  now Inventaire. Google Books was never released, so no saved book
  needs changing.
- **Provider numbers** are stored: 0 Open Library, 1 Inventaire, 2 Added
  by hand, 3 Library of Congress, 4 German National Library, 5 French
  National Library, 6 Crossref, 7 HathiTrust. An unknown number reads as
  Open Library.
- **"Search these every time"** is stored per profile (migration 7,
  `user_settings.search_sources`). Empty means the usual two.
- **Ranking.** Results take turns between the sources, best first, in
  `book_sources()` order: OL1, Inv1, LoC1, …, OL2, Inv2, … A book two
  sources found (the same ISBN in either form, or the same Open Library
  work or edition, which Inventaire records) appears once, at its first
  place. It is shown as the fuller copy, with its gaps filled from the
  other. Two results from one source are never merged.
- **A book added by hand isn't shown as edited.** Every field is the
  user's, so a label would say nothing. Instead, comparisons treat every
  field it has a value in as edited (`edited`), so "Update
  from a source…" never starts any of them ticked and warns before
  replacing one. A field the source fills where the user left a blank
  starts ticked, as for any book. After an update it is still "Added by
  hand": the source and id stay as they were.
- **A book added by hand has its own id** as its external id, and is
  never refreshed from a source on its own.
- **Saving the same book from two sources makes two books.** A book is
  identified by (source, id). The merged search shows each book once, so
  this happens only when the user picks the other copy on purpose.
- **Applying a match keeps the book's source.** An Open Library book
  updated from Inventaire still says "From Open Library", and is
  refreshed from Open Library (edited fields aside).
- **Year.** Only the year is kept from any source's date, so comparisons
  don't flag "2015" against "2015-12-01".
- **Gap filling at pick time** mixes sources: an Open Library pick may
  take Inventaire's page count, and a backup pick may take Open Library's
  cover. The pill still names the picked source.
- **The Library of Congress can't search by ISBN**: its search returned
  nothing for ISBNs in testing, so it is skipped, as "Can't search by
  ISBN".
- **HathiTrust only looks up ISBNs**: it has no search API for books.
- **The German National Library's results are filtered to text**, by the
  record's MARC leader: a search for "Dune" also found a soundtrack and
  a film.
- **Apple Books is not a source**, as the owner decided.

### Privacy and security

- Only Open Library gets the profile's email (in the User-Agent, as it
  asks). Every other source gets a plain app User-Agent and nothing but
  the search text, ISBN, title or author. Crossref gets no `mailto`.
- No source needs an account or an API key.
- Every request is https. Redirects are followed only within the source's
  own site. No referrer is sent.
- Every answer is capped at 5 MB and every text field is clipped. Ids
  from an answer (Inventaire URIs, DOIs, BnF ARKs, LCCNs, record numbers)
  are checked before they go into a request. Search text is quoted for
  the libraries' CQL queries, so it can't add clauses.
- Images come only from Open Library's cover host and Inventaire's own
  image path. The catalogues have no covers; Wikimedia Commons images
  aren't fetched.
- XML (the national libraries, HathiTrust's MARC) is parsed with
  `roxmltree`, a small, safe-Rust parser that only reads. DTDs are
  refused and the number of nodes is capped, so an answer can't expand
  entities or exhaust memory.

### Inventaire's data

Tried on well-known books by ISBN, December 2026:

| Book (ISBN) | Edition found | Pages | Publisher | Cover |
|---|---|---|---|---|
| Pride and Prejudice (9780141439518) | yes | no | Penguin | yes |
| The Hobbit (9780547928227) | yes | 300 | no | yes |
| Piranesi (9781635575637) | yes | 272 | Bloomsbury | yes |
| Project Hail Mary (9780593135204) | yes | 476 | yes | yes |
| 1984 (9780451524935) | yes | 328 | no | not the edition's; the work has one |
| The Catcher in the Rye (9780316769488) | yes | 214 | no | yes |
| Sapiens (9780062316097) | yes | no | no | yes |
| Halo: New Blood, Titan (9781785650635) | no | | | |
| Halo: New Blood, Gallery (9781476796703) | yes | 200 | no | yes |

- Well-known books are well covered: editions, covers and often pages.
  Publishers are often missing.
- Descriptions come from the English Wikipedia article's opening, for
  works linked to one (every Wikidata work sampled was). Works that exist
  only on Inventaire, like Halo: New Blood, have none. Wikipedia's text
  is CC BY-SA; the owner may want an attribution line ("From Wikipedia")
  under such descriptions.
- A text search finds works, which have no ISBN or pages; an edition's
  details come only from an ISBN search or from the merge.
- Its text search matches loosely and mixes in paintings, TV plays and
  musicals. Results are kept only when the title, subtitle and author
  hold every word searched, and only books with an author count.
- A search costs three requests: the search, the works and their
  editions' details, and the authors' names.
- Covers are WebP, about 333 × 500 at the largest.

### The backups in testing

- **Library of Congress**: slow (12 to 32 s) and sometimes down (a 503
  after 45 s). No covers.
- **German National Library** and **French National Library**: fast and
  reliable. Good for German and French editions. No covers. The German
  library's text comes decomposed (and with sorting marks); it is
  normalized.
- **Crossref**: mostly academic books; few novels. It limits anonymous
  use and answered 429 at times.
- **HathiTrust**: ISBN only; good for older and academic books.
