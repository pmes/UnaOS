# SR1635 on the iterative road: a multigrid set-up kept only while the contact state is unchanged

ASKED: does it give the same bits? YES, and it would never be used, so it is not built.

Same bits: the set-up is worked out from the matrix alone, in one order, with no clock, thread or random start. The same state gives the
same ties, so the same matrix, so the same set-up.

Never used, read in fea_core contact.rs (`settle` and `turn`): a pass is solved again only because at least one corner changed. `turn`
returns the next state only where it differs from this one (no change is the settled answer), and where the states go round it changes the
one corner that is worst off. So no two passes in a row have one state. The pin joint's five changes were of 148, 65, 16, 10 and 4 corners
of 151 (design-pass-cost.md): six passes, six states.

Two places where one state does come twice, and why neither is worth it:
- a state gone through before (the passes went round): the set-up of every pass would have to be held to be found again. The pin joint
  has none.
- the second solve of a study whose forces missed the balance by rounding (SR1472): the whole run of passes again, at a tighter stop. Rare,
  and again every pass's set-up held.

What is left for this road is what sr1635.md says: the FIRST set-up kept for all passes saves 2.6 s of about 14 and moves the 9th digit.
SR1635 stays open for the seat to choose that or not. This was read, not run: no figure here is new.
