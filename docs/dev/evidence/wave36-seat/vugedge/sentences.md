# Every refusal as a sentence (SR1758)

Left: what the program printed, or its own name for it. Right: what a person reads now. The words in the examples (`s1`, `plate`, `5.5`) are whatever
stands in the document. To change a wording: one line in `unaos/libs/cad/doc_core/src/words.rs`.

## A. A line that does not read

| was | is |
|---|---|
| `NoHeader` | the document does not begin with its header; make the first line vug-doc version=1 lin=1e-6 ang=1e-9 |
| `Version(2)` | this document is version 2, and this program reads version 1; open it with a newer program |
| `BadVerb` | a line begins with a statement's word in small letters, such as sketch, line or hole; check the first word here |
| `UnknownVerb("frob")` | there is no statement called frob; check its spelling |
| `BadId` | the name after the first word is missing, or holds something other than letters, digits, - and _, or stands where none goes; write one, or take it away |
| `DuplicateId("a")` | the name a is taken by an earlier line; give this one another |
| `UnknownRef("p0")` | there is no p0 on an earlier line; check the name, or move its line above this one |
| `CrossSketch("p1")` | p1 belongs to another sketch; name one of this sketch |
| `WrongTarget("s1")` | s1 is a sketch, and a body goes here; name one |
| `Unterminated` | a quote, a bracket or a parenthesis opened here is not closed on this line; close it |
| `BadEscape` | in quoted text a \ must be followed by \, ", n, r, t or u{..}; for a plain \ write it twice |
| `BadNumber` | this is not a number that goes here; write one like 12.5, and a count as a whole number from 0 up |
| `NonFinite` | nan and inf are not sizes; write a figure |
| `BadValue { key: "at" }` | at= takes two numbers in brackets, as [40 25]; a thread's and a point support's takes three |
| `BadValue { key: "zeta" }` | zeta= does not take this; check its words, and how many numbers it takes |
| `UnknownKey("zz")` | this statement takes no zz=; check its spelling, or take it away |
| `DuplicateKey("x")` | x= stands twice on this line; keep one |
| `MissingKey("y")` | y= is missing; add it |
| `SecondMachine` | a document has one machine; take one of the two lines away |
| `SecondStock` | a machine has one piece of stock; take one of the two lines away |
| `Orphan` | an axis, a tool, stock or a fixture belongs to a machine; put the machine's line above this one |
| `Trailing` | a key=value goes here, with a space before it; check what stands here, or take it away |
| `UnknownLib("shop")` | there is no machine library called shop; check the name, or put its file beside the document |
| `BadLib { name: "shop", at: Refusal { line: 3, col: 7, what: UnknownKey("dq") } }` | the machine library shop does not read: line 3, column 7: this statement takes no dq=; check its spelling, or take it away |
| `NotLibrary` | a machine library holds one machine, first and without loaded=, then its axes and tools; take the rest away |
| `SecondPhoto` | a document has one photo; take one of the two lines away |
| `IntoOnNew` | a new body goes into nothing; take into= away, or write as=join, as=cut or as=common |
| `SameBody("plate")` | body plate is named twice; name each body once |
| `Consumed { body: "pin", by: "b1" }` | the body pin was used up by b1 on an earlier line; name b1 instead |
| `DivisionByZero` | this divides by zero; change what stands after the / |
| `Domain("sqrt")` | sqrt takes 0 or more; change the figure inside it |
| `Domain("asin")` | asin takes -1 to 1; change the figure inside it |
| `Domain("acos")` | acos takes -1 to 1; change the figure inside it |
| `BadExpr` | the sum does not read from here; check its signs, its names and its parentheses |
| `UnknownFunction("foo")` | there is no function called foo; there are sqrt, abs, min, max, sin, cos, tan, asin, acos, atan2, pi and deg |
| `ArgCount { func: "min", want: 2, got: 1 }` | min takes 2 figures, and has 1 here |
| `NotPatternable("f0")` | a pattern repeats a cut, a join or a hole, and f0 is none of these; name one |
| `NotAnInteger { key: "count", value: 5.5 }` | count= is a whole number, and this comes to 5.5; change the sum |
| `TooManyInstances { count: 6000, max: 100 }` | a pattern makes 100 at most, and this asks for 6000; make it fewer, or split it in two |
| `SecondMaterial { body: "plate", first: "m1" }` | body plate already has its material from m1; a body has one material (edit m1 instead) |
| `NoMaterial { study: "t1", body: "plate", near: [] }` | study t1 is of body plate, which has no material, and no body it was made from has one; write `material <id> of=plate lib=<library id>` before the study |
| `NoMaterial { study: "t1", body: "u", near: [("plate", "steel")] }` | study t1 is of body u, which has no material (plate has steel; a joined, cut or mirrored body takes none of theirs); write `material <id> of=u lib=<library id>` before the study |
| `LoadKind { load: "l", found: ["force", "pressure"] }` | load l carries 2 of the load keys (force, pressure); a load carries exactly one of force, pressure, bearing, remote, moment, gravity |
| `Modes { study: "t1", asked: 40 }` | study t1 asks for 40 modes; a study takes 1 to 20 |
| `UnknownStd("M7")` | no size M7 in the table (ISO 273, M1.6 to M30); write the diameter as d=<mm> |
| `HoleKeys("a hole takes a counterbore or a countersink, not both")` | a hole takes a counterbore or a countersink, not both |
| `ThreadKeys("no such size in the table")` | no such size in the table |
| `ModesOnStatic { study: "t1" }` | study t1 has modes= but no kind=; modes are for kind=modal or kind=buckling |
| `KindOfSeveral { study: "t1", kind: "modal" }` | study t1 is of several bodies and kind=modal; a frequency or buckling study takes one body |
| `ContactBodies { contact: "c1", found: 3 }` | contact c1 is between two bodies, and of= names 3; write of=[<body> <body>] |
| `ContactFit { contact: "c1" }` | contact c1 has both interference= and clearance=; a fit is tight or loose, so keep one |

`at= takes ..` stands for every key that takes one thing: the document says what, for each (`takes` in the same file). A key it has no words for gets the general
sentence, the `zeta=` row.
