# What STRIA.ELF says when something is not whole

(On exec-readers its place is taken by docs/dev/evidence/readers/stria-sentences.md, which has the reader's sentences too.)

For the owner to approve. Every sentence of `unaos/crates/user-stria/src/budget/words.rs`, and the few that stand elsewhere because
they name a reel or a file. NEW: written or changed in round seven (LEDGER SR10649); NEW 8: in round eight. No other text here changed in them.
Nobody has seen these in a window yet.

## A film

| Sentence | Exactly when |
|---|---|
| Some pictures of this film take too much work for Stria and are skipped. The picture may look wrong for a while. (NEW) | a packet needed more than its share of work and was left out; over the picture for 6 s, beside the name until the next keyframe that decodes |
| This film needs more memory than Stria has. Colour bars are shown instead. | the decoder found no room for its pictures; while the bars stand |
| The pictures of this film are too large for Stria. Colour bars are shown instead. | the stream has a picture of more than 64 million pixels; while the bars stand |
| Stria cannot show part of this film. Colour bars are shown instead. | the stream is, or became, of a kind no decoder here has; while the bars stand |
| Stria cannot show the picture of this film. Colour bars are shown instead. | no decoder took the video track at the open; to the film's end |
| Stria cannot play the sound of this film. | nothing here plays its sound track; to the film's end |
| This film cannot be played now. Close another program, then open the film again. | at the open, no thread to decode on |
| This computer is too slow to show every picture of this film. | once a film, 6 s: pictures were passed over beyond the set ratio or lateness, a start or a seek not counted |

## A file that does not open (a film, a sound, a clip of an edit; Quarry's poster of one)

| Sentence | Exactly when |
|---|---|
| This file needs more memory than Stria has. | what it needs before its first picture, or one of its tables, is over the room |
| The pictures of this film are too large for Stria. | a side its container states is over the limit |
| This file is too large for Stria. | it has to be held whole, and is over the cap |
| This file is empty. | it has no bytes |
| This file could not be read. | the disk refused it, gave less than it had, or the file changed meanwhile |
| This file is damaged, or of a kind Stria cannot play. | no container or sound Stria knows, or its tables do not hold together |
| Stria found nothing in this file that it can play. | a container with no picture, and no sound that plays |

## An edit that does not open, or stops

After "This edit stopped. " when it was playing; alone when it did not open.

| Sentence | Exactly when |
|---|---|
| This edit needs more memory than Stria has. | its reels, or its pictures, are over the room |
| The pictures of a clip in this edit are too large for Stria. | a clip states a size over the limit |
| A clip in this edit cannot be played. | a clip has no picture or no sound where the edit wants one (NEW for the scheduler's answer to it), states no size, or its decoder did not open |
| A file this edit uses is damaged or could not be read. (NEW) | the disk refused a reel while it played, or its tables do not hold together |
| A clip runs past the end of its file. | the edit asks for more of a reel than it has |
| This edit uses clips in a way that Stria cannot play. | any other refusal of the scheduler or the renderer |
| This edit cannot be played now. Close another program, then open the edit again. | at the open, no thread to decode on |
| This file is not an edit: it is not plain text. | the file is not UTF-8 |
| Line N of this edit has a time that Stria cannot read. | a time on that line is malformed, or its drop-frame form is not one Stria reads |
| Line N of this edit asks for something Stria does not know. | the line's frame code, transition or channel is unknown |
| On line N, the length of the clip and the length of its place in the edit are not the same. (NEW) | source out less source in differs from record out less record in |
| Stria does not understand line N of this edit. | the line is no header, comment or event, or a comment of Stria's own that is malformed |
| Stria cannot read the frame rate of this edit. | the rate's comment is malformed or zero |
| Stria cannot read the name of a reel in this edit. | the reader refuses a reel's name |
| There is no file for reel X beside this edit. | no movie, sound or folder of that name |
| Reel X: P is not the name of numbered pictures. / Reel X: there are no numbered pictures in P. / Reel X: its first picture could not be read or shown. | a reel of numbered pictures, at the open |
| The frame rate of reel X does not fit this edit. | numbered pictures: their rate is no whole step of the edit's; at the open, or (NEW) the word `seqrate` finds no next one |
| This edit uses N frames of reel X, which has M. | numbered pictures: too few of them |
| Reel X is not made of numbered pictures. (NEW) | the word `seqrate` on a clip of a film |

## An edit while it plays, and at its end

| Sentence | Exactly when |
|---|---|
| This edit had to pause, because its pictures were not ready in time. It may pause again. (NEW 8) | once an edit, 6 s: in the middle of play the clock stood for its pictures twice with less than 10 s of play between, or stood 2 s. The wait for the first picture after a start, a seek or a change of the edit does not count |
| Some pictures of this edit are shown less sharp, because there is not enough memory to prepare them at full size. (NEW 8) | once an edit, 6 s: the pictures made ahead are kept at a half or a quarter of their sides, and it plays from them. It waits for the sentence above to go |
| This edit is paused, because there is not enough memory to prepare its pictures in time. Close another program, then open the edit again. (NEW 8) | the clock stood twice with less than 10 s of play between, and a second of pictures, even at a quarter of their sides, has no room, at the start or since another program took it; over the picture until it is left |
| Some parts of this edit are damaged and were not shown or heard. | at the end: since the last start or move packets did not decode, all for damage |
| Some pictures of this edit are too large, or take too much work, for Stria and were not shown. (NEW) | the same, all refused memory or work |
| Stria could not show or play some parts of this edit. | the same, for more than one reason, for a kind no decoder here has, or files of numbered pictures that did not decode |

## Saving an edit

| Sentence | Exactly when |
|---|---|
| Not saved: an EDL file holds nine tracks of a kind at most. (NEW) | a tenth video or sound track has a clip |
| Not saved: a reel's name must be 1 to 8 letters or digits without spaces, and not BL. (NEW 8) | a reel's name is empty, longer, has a space, or is BL, the format's own word for black |
| Not saved: a transition is longer than 999 frames. (NEW) | that |
| Not saved: this edit has something in it that an EDL file cannot hold. | any other refusal of the writer |
| Not saved: NAME (WHY). The file is as it was. | a write was refused and the file kept what it had. WHY: "you may not write there", "the disk is full", or "it could not be written" (NEW) for every other code |
| Not saved: NAME (WHY). NAME may be damaged. Your edit is safe in NAME.stria-new, and Stria uses it when you open NAME again. (NEW) | the file was written over and that stopped half way |
| Saved, but one of the tags on NAME was lost. / N of the tags on NAME were lost. / the tags on NAME were lost. | saved, and attributes could not be carried over |

## An export

| Sentence | Exactly when |
|---|---|
| Exported N frames to PLACE. (NEW) | it was made. The sentences below follow it, on the band's line and over the picture |
| Stria cannot play the sound of one or more reels, so they are silent. (NEW) | a reel's sound has no decoder here |
| Stria cannot show the picture of one or more clips, so they are grey. (NEW) | a clip's picture has no decoder here |
| N pictures or pieces of sound were left out, because they are damaged. (NEW) | packets did not decode in the pass that wrote the export, all for damage |
| N pictures or pieces of sound were left out, because they are too large, or take too much work, for Stria. (NEW) | the same, all refused memory or work |
| N pictures or pieces of sound were left out, because Stria could not read or show them. (NEW) | the same, for more than one reason or a kind no decoder here has, or files of numbered pictures that did not decode |
| The sound of one or more clips stops early, because it is damaged. (NEW 8) | after one of the three above: eight pieces of a clip's sound in a row did not decode, and it is silent from there. That silence is counted in N, a piece for a piece |
| There is not enough memory to export this edit. | not begun: the encoder and the pictures are over the room |
| There is nothing to export. | not begun: no clip plays, or the range has nothing of the edit |
| The marks are past the end of this edit. (NEW) | not begun: that |
| This kind of export makes more than one file. Give it the name of a folder. | not begun: a movie's name with a kind that is many files |
| Give the range as two times, like 00:00:10:00..00:00:20:00. (NEW) | not begun: the typed range is not one |
| This edit's frame rate takes no times here. Set marks, or give the range as two frame numbers, like 250..500. (NEW 8) | the same, where the edit's frame rate is no whole number (29.97) |
| Stria does not know the word X. (NEW) | not begun: a word typed after `export` |
| The export was stopped. | Escape, or the window's close |
| The export could not go on. (NEW), then a sentence from "An edit that does not open, or stops" | a clip or a file failed on the way |
| The export could not be saved. / … : the disk is full. / … : you may not write there. | a write was refused |
| The export could not be made. | the encoder or the movie's writer refused |
| The sound quality asked for is too high for this kind of file. Choose a lower one. (NEW) | AAC: more bits a second than the format has room for |
| What was made so far is in PLACE. (NEW) | beside one of those: files were kept |
| Some files of the export could not be removed. | beside one of those: that |

Not in this table: export_core's own refusals of a value typed after `export` ("--pass takes 1 or 2"), which are the command line's
and shown as they are, and timeline_core's notes on the editor's words.
