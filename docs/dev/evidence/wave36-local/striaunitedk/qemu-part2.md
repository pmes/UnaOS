# STRIAUNITEDK part 2: tests nleplan on b5961035d (serial lines, awk over [nleplan] / NLEPLAN / [nle] entry / [nle] help / [nle] history / [nle] note history)

```
1764: [nleplan] open path=/NLEPLAN.EDL tb=1001/30000 band=640x96
1768: [nle] help input shown=1 query=z rows=9
1769: [nle] help input shown=1 query=- rows=102
1770: [nle] help input shown=1 query=r rows=83
1771: [nle] help input shown=1 query=- rows=102
1773: [nleplan] help key=? shown=1 rows=102 held_rows=102 z: shown=1 query=z rows=9 backspace: query=- rows=102 r: roll_tool=0 ?: shown=0
1775: [nle] help input shown=0 query=- rows=102
1777: [nle] help input shown=0 query=- rows=102
1778: [nleplan] help press: taken=1 shown=1 release: shown=0 seek=0 return: shown_before=1 shown_after=0 playhead=0
1784: [nleplan] seek click at=1 ms=33 back=1 key=m marker_at_1=1
1789: [nleplan] shuttle l x4 rate=8x max=8x
1793: [nleplan] scrub press=10 move=20 step_ms=667 release_ms=667 want_ms=667
1795: [nleplan] point removed saved=1 restart_ms=667 want_ms=667 points=1:1
1796: [nle] entry open line=_
1797: [nle] entry line=s_ hint=55: split size save
1798: [nle] entry line=sp_ hint=5: split speed split-all
1799: [nle] entry line=spl_ hint=4: split split-all split-sel
1800: [nle] entry line=split_ hint=4: split split-all split-sel
1801: [nle] entry accept line=split
1803: [nle] entry open line=_
1804: [nle] entry line=q_ hint=-
1805: [nle] entry line=qz_ hint=-
1806: [nle] entry accept line=qz
1808: [nle] entry open line=_
1809: [nle] entry line=x_ hint=2: xfade xfade-curve
1810: [nle] entry cancelled
1811: [nleplan] entry open=_ typed=spl_ hint=4: split split-all split-sel tab=split_ return: restart=1 closed=1 clips=2->3 saved=1 qz: note=qz: not a face word escape: closed=1
1812: [nle] note history: 3 split | 2 (unnamed) | 1 mark
1813: [nle] history note cleared
1815: [nle] entry open line=_
1816: [nle] entry line=h_ hint=4: history headers heal
1817: [nle] entry line=hi_ hint=1: history
1818: [nle] entry line=his_ hint=1: history
1819: [nle] entry line=hist_ hint=1: history
1820: [nle] entry line=histo_ hint=1: history
1821: [nle] entry line=histor_ hint=1: history
1822: [nle] entry line=history_ hint=1: history
1823: [nle] entry line=history _ hint=-
1824: [nle] entry line=history 0_ hint=-
1825: [nle] entry accept line=history 0
1826: [nle] note history: "0" is not a count 1..=256
1827: [nleplan] history h: note=history: 3 split | 2 (unnamed) | 1 mark undo=3 key=l: cleared=1 rate=2x history 0: note=history: "0" is not a count 1..=256 stack=none
1828: :: NLEPLAN: help=1 seek=1 shuttle=1 scrub=1 point=1 entry=1 history=1 -> PASS ::
```
