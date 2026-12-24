# Who gets your login, and who gets into your network

## What was leaking, and is closed

- **Your logins went to every site.** Any page could show a picture, a style sheet, a font, a film or open a live connection at any other
  site, and it was asked for with your login there. That was so since 5 October at the latest. Now a site gets your login only
  from its own pages, as in Chromium.
- **A page could act as you.** A page of any site could send a form to a site you are logged in to, and it arrived with your login:
  since 12 October. Now it arrives as a stranger's.
- **A page could plant a login.** Since 12 October any page could put cookies of its choice on any other site, so you could have been
  using an account that is not yours. No page can now.
- **A page could take off its own fetters.** A site can forbid its pages to send data elsewhere, which stops a script that somebody
  smuggled in. Since 13 October such a script could simply lift that. It cannot now. Live connections were never held to it; they are.
- **A page could look into your home.** A page from the internet could ask your router, your printer or a program on your own computer
  for things. Now nothing is even connected to.

Nobody has reported that any of this was used, and nothing here could tell us if it was.

## What you will notice

- Following a link from another site to one that is strict about logins may show you logged out; open it again from its own page or
  type the address. Every browser does this.
- A few old login pages that send you through another site may lose their cookie on the way. Chromium still lets those through for two
  minutes; we do not.
- A web page that is meant to talk to a device in your home does not work from the internet. Chromium asks you; we say no without asking.

## What does not work yet

- Some of a page's requests are told apart less finely than in Chromium: a picture marked as anonymous still gets cookies at the
  site's own other addresses.
- `execCommand('copy')`, telling a page that it is behind another, boxes and hover in frames, POST forms and new windows from a frame:
  not begun.

Nothing of this has been tried by a person on a real machine yet. All of it was tested by program, against what Chromium 158 does.
