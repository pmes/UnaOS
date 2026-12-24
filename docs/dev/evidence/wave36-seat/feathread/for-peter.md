# Vug: does the bolt last, does it work loose, and what does warmth do to it?

The last pages let you tighten a bolt and load the joint. These four pieces make that answer one you can lean on. Every picture is in frames/, its words beside it in a .txt.
The part is the same steel bracket held down by one 6 mm bolt (../feabolt/parts/hold-down-bracket.vug; open it in Vug, `x`, then `r` to run).

## First, what was wrong
- **A joint that crept was given a life.** The last pages' pictures 03 and 04, the lift coming and going for ever, looked only at the forces. The bracket was sliding on a hair's breadth each time. In 03 the bolt is worse off than we
  said: 229 MPa and not 185, safety 1.03 against bending for good and not 1.27. In 04 (400 N) the bolt comes loose, and we had given it a life.
- **A bolt was judged by its smooth shank only.** Bolts break in the thread. The bracket pulled along and lifted, picture 01, is past what its thread can take: safety 0.59 there where the shank says 1.03.
- **A bolt clamping a sleeve in one closed face** pressed it by 4 % less than it pulled, on a coarse mesh. It is right now.
- **"28.6 % of the friction in hand"** (the last pages' 07) is 25.7 % on a finer mesh. A figure that still moves like that needs a finer mesh; look for the line that compares two meshes.
- **"0.00 % of its strain energy"** under every bolt was a slip in our sum. It should say about 37 %. That share decides whether we may give a safety figure at all; here it changes none.

## 1. Tight, or working itself loose (pictures 01, 02, 03)
The study now puts the lift on and takes it off until every place comes back to where it was, up to 1,000 times. If it never does, there is no life to give, and it says so. With the bolt at only 400 N:

> the joint works itself loose: each time the load comes and goes bracket slides on over stud, by 0.00005341 mm or so, the same in round 6 as in the rounds before it, and it does not stop. Tighten it more, let the load swing less, or stop
> it with a shoulder or a pin; a push along the face that stands all the time makes it worse

## 2. The thread (pictures 01, 02, 04)
You need not draw it. Say how it was made if you know (`thread=rolled`, or Left / Right on the bolt's row; nothing said counts as cut, the worse) and the pitch if it is odd. The screen gives three figures, thread, under the head,
shank, and says which is lowest. Lifted for ever with nothing pushing it along, over 1 lasts:
| bolt tightened to | thread | under the head | smooth shank |
|---|---|---|---|
| 4000 N (04) | **1.56** | 2.26 | 1.99 |
| 1500 N (02) | **1.09** | 1.85 | 2.36 |

The shank alone says the loose bolt is the better one. The thread says the truth: tighten it.

## 3. Heat through a joint (pictures 05, 06)
Two faces pressed hard let more heat across than two that barely touch. Write what you know, `conductance=5000 at=10` (5000 W/m2K where 10 MPa presses), and each place gets its own. A hot plate under a block: 13.1 W pressed flat, 11.3 W
when the block is tipped and 47 % of the face stands off. Where there is a gap we let nothing through; the air there would let a little, so what is behind it reads a bit hotter than it is.

## 4. A bolted joint in the cold and the warm (pictures 07, 08)
Give a heat, or a change of temperature, and it goes on after the bolt is tightened. Here the bracket is aluminium on the steel bolt, and everything gets 60 degrees colder. Aluminium shrinks about twice as much as steel:
| | as tightened | 60 degrees colder |
|---|---|---|
| the bolt pulls with | 4000 N | 2936 N |
| clamp left when the lift comes | 1185 N | 242 N |
| thread, for ever | 1.44 | 1.75 |

Look at both lines. The bolt itself looks better in the cold, because it is pulled less. The joint has all but let go.

## How it was checked
Each against a sum on paper, on plain test pieces: joints held at 0.99 of what they can hold and refused at 1.01; bolts warmed both ways round, right to a few parts in a million; heat through bars, blocks and rings within 0.2 %.
Not checked against any measured joint. The bracket's own figures are the study's, not a sum's.

## From memory, please read against a book
- How much a thread weakens a bolt that swings: 2.2 rolled, 2.8 cut, 2.1 under the head; for strong bolts 3.0, 3.8, 2.3 (Shigley's Mechanical Engineering Design, the table for threaded parts). Where strong begins, 600 MPa, is our reading
  of the bolt classes.
- The thread's section, a circle of the diameter less 0.9382 of the pitch (ISO 898-1), and the usual pitches (ISO 262).
- Heat across a joint growing as the pressure to the power 0.95 (Cooper, Mikic and Yovanovich, 1969).
- Growth per degree: steel 0.000012 (EN 1993-1-1), aluminium 0.0000236 (ASM Handbook Vol. 2). And the metals' strengths, as the screen says beside each.

## Where to be careful
- The nut is one piece with the bolt; the twist from the spanner, and what settles afterwards, are left out. Both take some of the pull away.
- Hot metal gets softer and creeps. That is not in it.
- Rims lift a little earlier than we say: 2 to 3 % on our test ring.
- Heat that is still changing with time, beside a bolt, is refused. So is a bolt in a wider hole that is closed all round: the mesh cannot be made yet. A pipe flange with its bolts needs that first, so that worked part is not here.
