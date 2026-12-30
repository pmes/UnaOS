# What AETHER.ELF says about a PDF, and when

DOCSIZE (LEDGER SR10656). `unaos/crates/user-aether/src/pdf.rs`: `refusal`, `sorry`, `View::status`. Each is one constant there; the
two change together. "Room" is what one document gets: half of what the program's memory can still give, less 4 MiB, 32 MiB at most
(some 25 MiB with one tab open).

## In place of the document ("This PDF cannot be opened")

| sentence | shown exactly when | word on the wire |
|---|---|---|
| This PDF is too large or complex for Aether to open. | the way to its first page takes more work or room than one document gets, its tables are not wrong, and the room was at least half of what one tab alone had at the start | too-large |
| There may be too little free memory to open this PDF. Closing other tabs or programs may help. | the same, and the room was less than half of that; or there was no memory for the bytes as they came in | memory, net-memory |
| This PDF needs a password. Aether does not open password-protected PDFs yet. | it is encrypted, and an empty password does not open it | password |
| This PDF uses a kind of protection that Aether does not support. | its encryption is none that pdf_core reads | encrypted |
| This PDF has no pages. | it was read, and its page tree lists none | no-pages |
| This PDF could not be read from the disk. | the disk did not give bytes that are inside the file, while it was being opened | read |
| Aether cannot read this PDF. It may be damaged. | anything else: no page tree, tables that are wrong and no catalog found without them, however long it is | syntax, missing, loop, depth, inflate, unsupported |
| This PDF is larger than 512 MB, the most Aether opens from the network. Aether opens larger ones from a disk. | the server said it is longer, or that many bytes came | net-over-cap |
| Aether keeps at most 512 MB of PDFs from the network at once, and this one does not fit beside those that are open. Close one of them and try again. | it is not over 512 MB as far as known, but is with the files that are in the folder already, of any Aether of this person | net-no-room |
| This PDF is larger than 4 MB and the server sent it compressed. Aether opens such PDFs only up to 4 MB. | it is over 4 MB as sent, or becomes more than 4 MB | net-compressed |
| This PDF is larger than 4 MB. To open it, Aether must keep it in your home folder for a while, and nobody is signed in. | over 4 MB, and the kernel names no home | net-no-home |
| This PDF could not be saved to the disk while it was loading. The disk may be full. | a write was refused (UnaFS keeps its last 2 %, 16 MiB at most, for itself); or there was no key, no name or no buffer for the file | net-disk |
| This PDF took too long to load. | no byte for 30 s, or not all of it in 120 s | net-timeout |
| This PDF did not arrive completely. Try again. | the connection or the answer broke off or was malformed, or its compressed bytes do not decode | net-lost |
| The server did not send the PDF you asked for. | over 4 MB, called a PDF, and the status is not 200 or `%PDF-` is not in its first 1024 bytes | net-too-large |

## On one page of an open document

| sentence | shown exactly when |
|---|---|
| This page is too large or complex for Aether to show. | the page itself, or a canvas for it, does not fit the work or the room |
| There may be too little free memory to show this page. Closing other tabs or programs may help. | the same, with less than half the room that one tab alone had at the start |
| This page could not be read from the disk. | the disk did not give bytes for its words or drawings. It is tried again when the page comes back to the window |
| This PDF was changed or removed after you opened it. Open it again. | size, id or time of the person's own file differ from when it was opened, or it is gone, and the page was not drawn yet |
| This PDF is damaged. Aether cannot find this page in it. | the document's tables are wrong and the page it names was not found without them |
| Aether cannot read this page. | anything else: the page's object is damaged |

## In the status line, after "Page p / n"

| words | shown exactly when |
|---|---|
| - this page could not be drawn | the page has one of the sentences above |
| - parts of it could not be drawn | something was left out and is named on the wire (`refused=`): a grey box for a picture, a disk that did not give one, work that ran out, a feature that is not there |
