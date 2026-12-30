# What AETHER.ELF says about a PDF, and when (final, round 6)

DOCSIZE (LEDGER SR10656). `unaos/crates/user-aether/src/pdf.rs`: `refusal`, `sorry`, `View::status`. Each is one constant there; the
two change together. "Room" is what one document gets: half of what the program's memory can still give, less 4 MiB, 32 MiB at most
(some 25 MiB with one tab open).

## In place of the document ("This PDF cannot be opened")

| sentence | shown exactly when | word on the wire |
|---|---|---|
| This PDF is too large or complex for Aether to open. | the way to its first page takes more work or room than one document gets, its tables are not wrong, and the room was at least half of what one tab alone had at the start | too-large |
| There may be too little free memory to open this PDF. Closing other tabs or programs may help. | the same, and the room was less than half of that; or there was no memory for the bytes as they came in, or to decompress them | memory, net-memory |
| This PDF needs a password. Aether does not open password-protected PDFs yet. | it is encrypted, and an empty password does not open it | password |
| This PDF uses a kind of protection that Aether does not support. | its encryption is none that pdf_core reads | encrypted |
| This PDF has no pages. | it was read, and its page tree lists none | no-pages |
| This PDF could not be read from the disk. | the disk did not give bytes that are inside the file, while it was being opened | read |
| Aether could not read back its copy of this PDF. Load it again. | the same, of a PDF off the network over 4 MB, which lies in a file of Aether's own | read-own |
| Aether cannot read this PDF. It may be damaged. | anything else: no page tree, tables that are wrong and no catalog found without them, however long it is | syntax, missing, loop, depth, inflate, unsupported |
| This PDF is larger than 512 MB, the most Aether opens from the network. Aether opens larger ones from a disk. | the server said it is longer, or that many bytes came | net-over-cap |
| Aether keeps at most 512 MB of PDFs from the network at once, and this one does not fit beside those that are open or loading. Close one of them and try again. | it is not over 512 MB as far as known, but is with those of this Aether that are open or loading, each counted as long as its server said, and the files of this person's other Aethers. The one that came first goes on | net-no-room |
| This PDF is larger than 4 MB and the server sent it compressed. Aether opens such PDFs only up to 4 MB. | it is over 4 MB as sent, or becomes more than 4 MB when decompressed (want of memory is not this, nor bytes that do not decode) | net-compressed |
| This PDF is larger than 4 MB. To open it, Aether must keep it in your home folder for a while, and this session has none. | over 4 MB, and the kernel names no home for the session | net-no-home |
| This PDF is larger than 4 MB. To open it, Aether must keep it in your home folder for a while, and Aether is not allowed to write there. | over 4 MB, and the disk answered a write with -13: the system started from a FAT disk, where no person has a place of their own | net-no-write |
| This PDF could not be saved to the disk while it was loading. The disk may be full. | a write was refused for any reason but that one and a busy disk, which is waited for as long as the load has time (UnaFS keeps its last 2 %, 16 MiB at most, for itself); or there was no key, no name or no buffer for the file | net-disk |
| This PDF took too long to load. | no byte for 30 s, or not all of it on the disk in 120 s | net-timeout |
| This PDF did not arrive completely. Try again. | the connection or the answer broke off or was malformed, or its compressed bytes do not decode | net-lost |
| The server did not send the PDF you asked for. | over 4 MB, called a PDF, and the status is not 200 or `%PDF-` is not in its first 1024 bytes | net-too-large |

## On one page of an open document

| sentence | shown exactly when | word on the wire |
|---|---|---|
| This page is too large or complex for Aether to show. | the page itself, or a canvas for it, does not fit the work or the room | |
| There may be too little free memory to show this page. Closing other tabs or programs may help. | the same, with less than half the room that one tab alone had at the start | |
| This page could not be read from the disk. | the disk did not give bytes for its words or drawings, and the file is still there as it was. Tried again when the page comes back to the window; so is a page whose place in the file was lost to such a failure | read |
| Aether could not read back its copy of this PDF. Load it again. | the same, of Aether's own file | read-own |
| This PDF was changed after you opened it. Open it again. | the file is there; its size, id or time differ from when it was opened; and the page was not drawn yet | changed |
| This PDF was moved or removed after you opened it. | the disk answers and has no file of that name (ENOENT), and the page was not drawn yet | removed |
| The disk that this PDF is on is no longer there. | the whole volume is gone (ENODEV): a stick pulled or ejected; and the page was not drawn yet | no-disk |
| This PDF is damaged. Aether cannot find this page in it. | the document's tables are wrong and the page it names was not found without them | |
| Aether cannot read this page. | anything else: the page's object is damaged | |

## In the status line, after "Page p / n"

| words | shown exactly when |
|---|---|
| - this page could not be drawn | the page has one of the sentences above |
| - parts of it could not be drawn | something was left out and is named on the wire (`refused=`): a grey box for a picture, a disk that did not give one, work that ran out, a feature that is not there |
