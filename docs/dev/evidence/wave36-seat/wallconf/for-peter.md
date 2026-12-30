# Is the wall between web sites really there?

A page often shows other sites inside it: an advertisement, a payment form, a video. Each of them must be shut off from the others.
That wall was built in the last weeks, and each piece was tested by whoever built it. This is a second look, by someone who built none
of it: the rules were taken from the web's own standard, the same test pages were shown to Chromium and to Aether, and every answer
was compared. Nothing was repaired; what was found is written down, with a test that waits for each repair.

## The answer

**The wall itself holds.** But for its address (2 below), no site could read another's page, its text, its fields, its cookies, its storage, its clipboard or its
keys, straight or by a detour, also with seven pages inside each other from five different places. Where Aether and Chromium differ,
Aether nearly always gives less.

**Twelve things beside it are open.** By what they would mean for a person:

1. **A web page can read files on your computer.** It has to know the file's place and name. It gets the whole content of one kind of
   file (JSON, in which many programs keep their settings), can run a script file, and can find out whether any other file is there.
   You do not have to click anything. It has been so since 5 October. **This one should be cured before anybody uses Aether on the web.**
2. **A site inside a page can read the page's whole address.** The address can hold what you searched for, or a key that logs you in.
   No click is needed.
3. **A page can make the whole browser vanish**, with every tab in it: a small page of boxes inside boxes is enough, also from an
   advertisement. Nothing is stolen; what you had typed is gone.
4. **You can press something you do not see.** If a page moves or turns a frame in a certain way, it is drawn in one place and pressed
   in another. A site under an open dialog can be pressed, too.
5. **One site's frame can put a page of its own in the place of another's**, in one rare arrangement.
6. **A script that one site made can be run by another**, if it was given the script's address, which nobody can guess.
7. **A message from another site can carry a hidden default value** that a careless page could take for its own.
8. **A shut-in frame of the page's own site can send the page elsewhere.** The standard says itself that such a frame is not really shut in.
9. **Aether tells every page that it came by a safe road**, also when it did not.
10. **A page's wish to show only frames that agree to it is not followed.**
11. **A page can lose a message of its own**, now and then, when it hands one of its message lines on to a frame. Some pages would act
    strangely for no reason one could see.
12. **Two small ones**: a page can spoil its own view of another window; and the page believes a frame's engine in three things where it
    could look for itself. No web page can use the second.

## What was compared

| | What | Lines compared | Outcome |
|---|---|---|---|
| A | Another site's window and address, by every name and in every way | 121 | holds; one small finding (12) |
| B | What a frame tells the page of its content | 239 | holds |
| C | Messages, what is given away, channels, stores, blob addresses | 704 | holds; three findings (6, 7, 11); stores are kept apart more strictly |
| D | Every word of the sandbox; who may send whom elsewhere | 905 | holds; one finding (8) |
| E | Pages without an address, names, dialogs between hosts, embedding, files | 440 | whose they are holds; four findings (1, 2, 9, 10) |
| F | Seven pages, three deep, everyone tries everyone | 91 | holds; one finding (5) |
| G | What a frame's engine says to the page, forged by hand | 9 kinds | six are checked, three are believed (12) |
| H | Clicks on 26 arrangements; who has the keys after 21 tries to take them | 7,800 clicks | the keys hold, and are kept more strictly; one finding (4) |
| I | Twelve frames that ask for too much | 12 | the page goes on; one kind of excess ends the program (3) |

## Good to know

- Aether is stricter in many small things, and a few pages may notice: a frame is not told which page sent you there, stores of the same site
  in two different frames are not shared as widely, no page hears that a store has changed.
- One of my own tests failed in half its runs when the computer was busy. It would have been easy to let it wait longer; it was right, and
  that is how the lost messages (11) were found.
- New windows were left out: they are being built now.
- All of this was done by program, on one computer, with no other machine asked. Nobody has tried it by hand.
