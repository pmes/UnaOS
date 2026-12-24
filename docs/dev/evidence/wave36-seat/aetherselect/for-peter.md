# Pages inside pages, and the clipboard: what is different now

## What you can do now

- **Select and copy in a frame.** Drag, double-click for a word, triple-click for a paragraph, Ctrl+A, Ctrl+C: they work in a page shown
  inside another page, of the same site or another. Ctrl+C takes what is selected where you last clicked, never what the page around
  it still has marked.
- **Copy out of a text field.** Before, Ctrl+C in a field copied nothing, or words elsewhere on the page. Now it copies what you
  selected in the field. A password is never copied.
- **Copy buttons work.** "Copy link" and the like said yes and copied nothing. Now the text is on the clipboard.
- **Editors hear a paste.** Web editors that handle pasting themselves now can.

## What keeps you safe

- **A leak is closed.** Since 13 October any web page could read the text you had last pasted, even when you had pasted it into another
  page, and without you doing anything. No page can read the clipboard now. AETHER.ELF never had this fault.
- A page can put text on the clipboard only in the five seconds after you clicked or typed in it, and only while you look at it. So a
  page you just used can replace what you copied before. Chromium allows the same.
- A frame from another site can do that only if the page around it allows it. It cannot make you copy, cannot see what you paste
  elsewhere, and cannot have a paste come to it unless you clicked in it.
- Once you have clicked in a frame, it can choose what its own text is, and so what your Ctrl+C there copies. That is so in every browser.

## Something the tests did

The tests of Aether asked other machines for things: thirty requests on every run, three of them to Google (www.gstatic.com), because a
saved copy of its front page is one of the test pages. Nobody noticed, since the tests passed all the same. They ask nobody now, and a
guard makes the run fail if one ever does.

## What does not work yet

- Ctrl+X does not cut. The window has no message for it.
- Pictures, style sheets, fonts, sound, video and live connections still send every cookie to every site. The cure is designed and
  approved, and not built.
- A page from the internet can still ask for pictures and the like from your router or printer. Same: designed, not built.
- A form in a frame that sends by POST, a link in a frame that opens a new window, scrollbars in frames.

Nothing of this has been tried by a person on a real machine yet. All of it was tested by program, against what Chromium 158 does.
