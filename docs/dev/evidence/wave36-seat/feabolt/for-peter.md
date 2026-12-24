# Read this first: pictures 03 and 04 below were wrong
These two pages, the lift coming and going for ever, read the bolt too low. They said the joint "came back to where it was" after two rounds. It had not: each time the load came and went the bracket slid on a hair's
breadth, and the study looked only at the forces, which repeat, and not at where the parts are.
- **03, bolt tight.** The bracket goes on sliding for some 250 rounds, until the bolt, bent sideways, carries 230 N of the 300 N push. The highest stress in the shank is 229 MPa and not 185, its safety figure against
  bending for good 1.03 and not 1.27, and the one for lasting 1.55 and not 1.91.
- **04, bolt barely tightened.** It never comes to rest: the joint works itself loose, and the study now says so and gives no life.
The right pictures and the whole story are in ../feathread/for-peter.md. Pictures 01, 02 and 05 to 08 stand.

# Vug: tighten a bolt, then load the joint

A bolt works because it is tightened before anything pulls on it. Until now a study put everything on at once, so it could not say whether a bolted joint would open, slide, or wear its bolt out. Now it can.
Every picture is in frames/, with its words beside it in a .txt; the part is parts/hold-down-bracket.vug and opens in Vug (`x`, then `r` to run).

The part is a steel bracket with two arms, held down by one 6 mm bolt. A steady 300 N pulls it along. Then 3000 N lifts it by its arms.

## What you type
- In the load list, pick "a bolt tightened to a force", click the bolt's round shank, type the force: `preload=4000`.
- Each load can say which step it goes on in: `step=2`. Say nothing and the bolt goes first and everything else after it.

## What the screens say
- **01, tightened, pulled, lifted.** The bolt was tightened to 4000 N. Lifted by 3000 N it pulls with only 154 N more. The rest comes off the clamp under the bracket: 1154 N of it is left. Friction holds the
  300 N easily.
- **02, lifted by 5000 N.** Too much: the screen says the joint has opened, and the bolt now carries all 5000 N. By a sum on paper it opens at about 4265 N.
- **03, the lift comes and goes for ever, bolt tight.** The bolt feels a swing of 199 N out of 3000. Its stress moves by 4 MPa up and down.
- **04, the same, bolt barely tightened (400 N).** Now it feels 2650 N of the 3000, and its stress moves by 51 MPa. That is why bolts are tightened: same load, a thirteenth of the wear.
- **05, barely tightened and pulled along by 600 N.** Refused: friction there can hold 160 N, and the screen says the load asks about 274 % too much.

The page-2 and page-3 pictures are the rest of the words of 03 and 04.

Checked against the sum an engineer does by hand for a bolted joint: within 1 part in 10,000 on a plain test joint, and all of the load in the bolt once it is open.

## Where to be careful
- **The thread is not in it, and the thread is where bolts break.** For the smooth shank alone, the safety figure in 03 (1.91) is no better than in 04 (2.10), because a tight bolt is stretched all the time. Put
  in the usual factor of 3 for a thread by hand and it turns round: 1.76 tight, 0.96 loose, which means it breaks. The screen says the thread is left out; it cannot put the factor in for you yet.
- The nut is drawn as one piece with the bolt. The twist from the spanner is left out, and so is what the parts settle afterwards. Both take some of the pull away, so tighten for more than you need.
- When a bolt also bends to stop the parts sliding, the screen says not to count on that. Count on friction.
- The bracket's own safety figure is not given: its sharp inside corners need rounding first, and the screen says so.
- Bolts and heat in one study are refused for now.
- A drawing where the bolt sits in a wider hole that is closed at both ends cannot be meshed yet. Leave the hole open somewhere.

# A heat study asks how long (frame 06)

Until now you typed `time=` or `reach=` in the document. Now press Enter on the study's row and answer its questions. If the study has heat, the last one is "after how long". Type 60 for "how warm after a minute".
Type nothing and it asks the other question: how long until every place is so many kelvin warmer. Nothing there either means the settled heat, as before. There is no new key to learn.

# A shaft with a shoulder (frames 07 and 08)

Friction used to be refused where two pressed faces meet at an edge, and a shaft with a shoulder is just that. Now it works. The part is parts/shouldered-shaft.vug: a steel shaft shrunk into an aluminium hub, its
shoulder against the hub's end.
- **07, turned by 20 N m.** It holds, with 28.6 % in hand. The same sum by hand, both faces together, gives 28.6 % too.
- **08, turned by 30 N m.** Refused, and it says why: the load asks about 7 % more than friction has.

Where to be careful: the edge has to be square. Where three faces meet at one point, like a block in the corner of a box, it is still refused.

# A wrong answer found and put right: a flange that was turned

If you ran a study of a flat ring, a washer or a flange held by friction and turned it, and it said "it holds", run it again. It could say so at one and a half times what friction can hold. That is right now: checked
against the sum by hand, it holds at 99 % and is refused at 101 %. Shafts in hubs, and parts with straight-sided faces, were not touched by it. No picture you have been given shows a wrong figure from this.

# Another wrong answer put right: flat round joints that open

If you ran a study of two parts touching on a flat face with a round edge, a flange for one, and part of the face opened, run it again. The gap still pulled a little where it should carry nothing, and the stress could
read about a quarter too low. In a test flange tipped until over half of it opens, 115 MPa became 159 on the same mesh. Joints that stay shut were right. No picture you have been given shows a wrong figure from this.
A joint that opens like that needs a fine mesh too: the study tells you when its figure is still moving, so read that line.
