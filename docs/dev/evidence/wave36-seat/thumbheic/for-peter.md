# Thumbnails: phone photos, big PDFs, and quicker phone films

This follows the thumbnail notes of this morning ([for-peter.md](../thumbmore/for-peter.md)).

## What is new

- **Photos saved as HEIC have a picture.** So do HEIF and AVIF. They had none, and the file browser did not know what they were.
- **A PDF of any size shows its first page.** Twelve scanned photos in one file, 35 MB, used to keep the plain icon. The page now takes 0.05 s, and only that page is read from the disk.
- **A 4K phone film has its picture in 0.4 s** instead of 1.5 to 2 s, with half the memory. Playing such films and opening HEIC photos needs less work too.
- **Films in Matroska files (.mkv, .webm)** are read from the disk about once when you play them with sound. Before, it was more than twice. The picture and sound are the same.
- **You can choose the quality of a JPEG** you export on the command line: `facet export photo.png --out photo.jpg --quality 80`. In a window it is still 92.
- **Drawings that a web page saves as JPEG** now go through our own JPEG writer, and keep their colour the way Chromium does.

## Which picture a HEIC shows

Phones are said to store a small copy of each photo inside the file. If that copy is large enough and has the photo's shape, it is what you see. It takes about 0.01 s.

**It can be out of date.** If a program edits the photo and leaves the small copy alone, the thumbnail shows the photo before the edit. The card says so: "Picture (HEIC), from the photo's own small picture".

Without such a copy the picture is made from the whole photo, which takes about 1 s each.

## The frame

[frames/1-cards.png](frames/1-cards.png) shows the cards for four files at three times their size: a HEIC by its small copy, a HEIC made from the photo, a 4K phone film, and the 35 MB PDF. The pictures are made by the tests, not real ones.

## What would help: two or three real HEIC photos

No photo from a real phone has been tried. Every file here was made by our own tools. One photo taken upright, one edited on the phone and one mirrored selfie would show:

- whether your phone stores the small copy, and how large it is
- whether upright photos come out upright
- whether the colours are right. iPhones usually save in a wider range of colours, which we do not convert for HEIC yet, so such a photo may look a little dull here and in Facet.

## Not done

- **You still cannot see any of this in a window.** No window with a file list can be built on this machine.
- **A mirrored HEIC** keeps its icon.
- **A damaged PDF over 32 MB** keeps its icon, as does a page with a kind of pattern we cannot draw yet.
- **A film at a low bit rate** asks the disk for data twice as often as before, in smaller pieces. You would only notice on a slow network drive.
