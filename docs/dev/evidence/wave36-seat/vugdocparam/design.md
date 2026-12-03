# VUGDOCPARAM (LEDGER SR1334) — design, measured at the cut 46b6b7a4a (exec-rmbp-vugdocparam)

ALIGN:
(a) CODEX §2 handler: Vug (3D) — "The Sculptor. CAD viewing, editing, and CAM/Slicing" (`docs/CODEX.md:45`). The
    design document (doc_core) is Vug's one persistent artefact (BP-vug-6). This arc gives it parameters and
    expressions (plan gap G6, decision RD-5, the DOC-PARAM half of row D3): "width = 2 x height" becomes sayable and a
    family of parts is driven from a few values.
(b) BP-shape-2 / BP-handlers-4 / R104: the capability lives in ONE no_std + alloc core, `unaos/libs/cad/doc_core`
    (`#![no_std]`, `#![forbid(unsafe_code)]`, lib.rs:49-50; geom_core reached through sketch_core / brep_core by path,
    libm 0.2 already its dep, Cargo.toml). No new crate, no new dependency, Cargo.toml / Cargo.lock unchanged.
    The two callers: the host face `vessels/vug-view` (links doc_core today, vessels/vug-view/Cargo.toml) and the
    UnaOS face `unaos/crates/user-vug`, which links no cad core today (plan 1.0) and reaches doc_core through
    `vugface_core` (arcs F1 / F2). What each face will call, identically, through vugface_core:
      - `read` / `read_with` / `Doc::reread` — a document with `param` lines and `(<expr>)` values reads, values
        evaluated (the numbers every existing consumer reads are in the same f64 fields);
      - `replay` -> `Replay::params` (`ParamOut { id, value, line }`) — the PARAMETER ROW: each param's id, its value,
        its line (to select the statement);
      - `Stmt::Param { expr }` + `Expr::text()` — the row shows the expression beside the value (`h = 30  (w*0.75)`);
      - `replay_with(&doc, tol, &[(id, value)])` — a row edit previewed (drag a value, the body follows) without
        touching the text; a design table / D4 study sweep: ONE road;
      - editing a param for real is the existing one road `intent::apply` with the line `param h value=(w*0.8)`
        (a statement of the same id replaces it in place, intent.rs:232-266) — no new edit API;
      - `diff` — names a param's expression change and a literal -> expression change (the history / undo rows).
    Lines outside the core in this arc: NONE. No file under vessels/, handlers/, unaos/crates/, no face file. The
    parameter row on the faces is the later F arc (listed in the hand-back).
(c) Rows kept, each checked against this diff:
    - BP-shape-2: one core; nothing face-side (diff touches only unaos/libs/cad/doc_core/** + docs).
    - BP-handlers-4: the host face and the UnaOS face share doc_core; no host-only logic added.
    - BP-vug-1: every evaluated value is f64 in the existing f64 fields; expressions evaluate in f64 (libm).
    - BP-vug-2: the document's `Tol` is untouched; the unit is always mm (and radians for angles) — display units are a
      face / Principia preference, NOT this arc (owed); evaluation carries no epsilon (division refuses on an exact
      zero divisor, the domain checks are exact comparisons, the same rule core f64 uses).
    - BP-vug-3: an Op's numbers may be expressions; the Op stays on its feature, the Program stays make_core's.
    - BP-vug-4: pure — `read` / `replay_with` take values, return values or named refusals; no I/O, no clock; alloc
      only; `cargo check -p doc_core --no-default-features` rc 0 with a go-red.
    - BP-vug-5: a scan's `confidence=` may be an expression; nothing promotes a scan.
    - BP-vug-6: the document stays a text form a diff can read; it keeps the EXPRESSION (not its value).
    - BP-vug-7: a proposal is still one statement line through the one reader; `apply` / `verify` unchanged.
    - BP-shape-4 (subsystem names), BP-shape-10 (no new dependency).
    vug.md: one clause VUG-DOC-PARAM BUILT by SR1334 inserted in the VUG-DOC row after the VUG-DOC-BOOL clause (by exact
    substring after "VUG-FACE-BODIES (the faces draw `Replay::bodies`))"): the invariant that is new is "the document
    keeps the expression, never its value; a param names only earlier params; the unit is mm". No BP id changes.
(d) LAWS §3 (one arc, blueprint front gate, commit on the executor branch, never stash / rewrite), §4 (the executor
    builds and proves its own fixture, no battery), §5 (verification by execution: go-red by mutation, no pipe on a
    verdict, counts scoped to the sha), §8 (R131: this design is the first measure).

## 1. Measured at 46b6b7a4a (read whole: lib.rs, lex.rs, write.rs, replay.rs, diff.rs, intent.rs head, suggest.rs
##    Stmt sites, from_sketch.rs; tests/bool.rs; SR1332's commit body)

- Every number in a document is a literal: lex.rs `num` (:389) parses a `Val::Word` with core's f64 parse and refuses
  `BadNumber` / `NonFinite`; `nums` / `vec3` / `aabb` / `pts` / `polys` (:418-458) and `Fields::f64 / nums / vec2 /
  vec3 / pts / polys` (:489-516) all bottom out in `num`. No `param`, no expression (content search of src/ for
  `param` / `expr`: no hit).
- A value is lexed by `Cur::value` (:164): `"` string, `[` list, else a word ending at white space or `"[]#=`
  (`is_stop` :53). `(` is not a stop: today `length=(t)` lexes as the word `(t)` and `num` refuses it `BadNumber` at
  the value's column.
- The angle unit is RADIANS: arc `start` / `end` (lib.rs:208 "CCW from `start` to `end` (radians)"), revolve `angle`
  (lib.rs:213 "by `angle` radians"), the `angle` constraint; diff.rs:315 `angle_key` lists exactly these plus tool
  `sig` as the radian keys. The one degree key is tool `ramp=<deg>` (lex.rs:724, `ramp_deg`).
- THE f64 SLOTS, enumerated from the lexer (every `f64` / `num` / `nums` / `vec2` / `vec3` / `aabb` / `pts` /
  `polys` call in `statement`, `constraint`, `op_stmt`): sketch o z x [3 each]; point x y; circle r; arc r start end;
  extrude dir [3] length; revolve axis_o axis_d [2 each] angle; machine envelope [[3][3]] safe_z power_max ask_above;
  axis min max max_feed max_accel rapid; tool dc lf apmx sig ramp; stock size [3] radius height origin [3]; fixture
  keepout [[[3][3]]...]; drill points top depth peck feed plunge rpm; contour profile top depth feed plunge rpm;
  pocket outline islands top depth stepover chord feed plunge rpm; face lo hi top depth stepover feed plunge rpm;
  slice triangles layer_h first_layer width density filament print_feed first_layer_feed retract retract_feed
  retract_min_travel z_hop hotend_c bed_c; print_layers slices [[z polys]]; rest outline islands top depth stepover
  feed plunge rpm; laser_cut polylines; fillet r; chamfer d1 d2; scan confidence; photo pitch h [9]; constraints
  distance d, distance_point_line d, angle angle, radius r, diameter d, fix at [2]. (Header lin / ang read by
  `header` :266.) The INTEGER slots (`int` / `int_max` / `Fields::u32`): header version, machine loaded, tool number
  nof, every Op's tool, slice perimeters top_layers bottom_layers, rest after, laser_cut passes, the edge-name a b.
- The writer emits every f64 through `W::f` / `W::nums` (write.rs:88, :123) except print_layers' z (:519, a direct
  `f64_text`); integers through `W::u` / `name_words`. Within every f64-carrying key ALL leaves are f64 (checked
  against the list above), so "the n-th number inside key k" is the same position for the reader (left-to-right
  leaves of k's value) and the writer (the n-th f64 emitted after `key(k)`).
- `Doc` is built by struct literal outside the crate (vessels/vug-view journal.rs:323, :648, :1176, lib.rs:559,
  tests/photo.rs:1775, :1867): a new `Doc` field would break the face, so the expressions cannot live in `Doc`. Stmt
  has no exhaustive match outside the crate (vug-view / tools match with wildcards; SR1332 added two variants the same
  way). `What` likewise (vug-view journal.rs:398 a `matches!`). `Replay` is built only by `Replay::default()` in the
  crate (vein_core's `Replay` is another type).
- The SR1332 precedent this extends: `Stmt::Combined { feature: Box<Stmt>, .. }` WRAPS an unchanged statement so an
  older face never misreads it; `diff` reads every statement through the writer's text (`stmt_text`, diff.rs:31) so a
  new value form needs no diff code beyond `ordered`; `intent` reaches the document only through `write` + `read`.

## 2. The mechanism extended (by name) and what is NOT duplicated

- THE reader (`read_with` / `statement`) evaluates; THE writer (`write` / `stmt`) writes the expression back; THE
  replay (`replay`) regenerates; `replay_with` is `write` + THE reader (with the overrides) + `replay` — the override
  road re-uses `Doc::reread`'s shape (HeldLib, SR556) and is not a second evaluator. `intent::apply` stays the one road
  that edits a document (a param edit is a replacing line). `diff`'s generic field road names expression changes with
  no new code (only `ordered` unwraps). `f64_text` is the one number form inside an expression. No second lexer for
  numbers, no copy of the f64 writer, no evaluator outside expr.rs.

## 3. The shape (files)

### src/expr.rs (NEW module, `//! CHARTER: Vug ... shared-core: doc_core::expr`) — the expression language

```
pub enum Expr { Num(f64), Param(String), Neg(Box<Expr>), Bin(BinOp, Box<Expr>, Box<Expr>), Call(Func, Vec<Expr>) }
pub enum BinOp { Add, Sub, Mul, Div }
pub enum Func { Sqrt, Abs, Min, Max, Sin, Cos, Tan, Asin, Acos, Atan2, Pi, Deg }
impl Expr { pub fn text(&self) -> String /* canonical, no outer parens */; pub fn params(&self) -> Vec<&str> }
```
THE ONE TABLE (the doc comment of expr.rs and the README clause):

| form | meaning |
|---|---|
| `12` `0.75` `1e-7` `2.5E3` | an f64 literal: digits [`.` digits] [`e`/`E` [`+`/`-`] digits], core's parse; a `-` directly before a literal is part of it (`-2` is the literal -2) |
| `w` | an EARLIER `param` by id (`[A-Za-z_][A-Za-z0-9_]*`) |
| `a+b` `a-b` | lowest precedence, left-associative |
| `a*b` `a/b` | above + -, left-associative |
| `-a` | unary minus, above * / (`-a*b` is `(-a)*b`; `-(a+b)` negates the sum) |
| `( e )` | grouping |
| `sqrt(x)` `abs(x)` `min(a,b)` `max(a,b)` | libm `sqrt` (x < 0 refuses `Domain`), `fabs`, `fmin`, `fmax` |
| `sin(x)` `cos(x)` `tan(x)` | libm, x in RADIANS (the document's angle unit) |
| `asin(x)` `acos(x)` `atan2(y,x)` | libm, result in radians (|x| > 1 refuses `Domain`) |
| `pi()` | core::f64::consts::PI |
| `deg(x)` | x degrees in radians: `x * (PI / 180.0)` |

Why this set: lengths need + - * / sqrt abs min max (clearances, hypotenuses, "the smaller of"); angled geometry needs
sin cos tan in the document's radians and the inverse functions to get an angle back from lengths (draft from rise and
run: atan2); `pi()` and `deg()` because the document is radians and people think in degrees (`angle=(deg(90))`). A
call is written with `()` so a function name never shadows a param id (`pi` may be a param; `pi()` is the constant).
Nothing else: no power operator, no comparison, no conditional (a later arc can add them under this table).
Arity fixed per function (sqrt 1, abs 1, min 2, max 2, sin cos tan asin acos 1, atan2 2, pi 0, deg 1).

Internal: `parse(src, col0) -> Result<Node, Refusal-what+col>` (recursive descent over the bytes between the
parens, a spanned private `Node` carrying each operator's / call's / literal's 1-based byte column), nesting capped at
64 levels (`BadExpr` at the 65th `(`, so a hostile line cannot overflow the stack: never a panic); `resolve` (each
identifier: undeclared or declared later -> `UnknownRef(id)`, declared but not a param -> `WrongTarget(id)`, at the
identifier's column); `eval(&Node, &params) -> f64` checking after every node: divisor == 0.0 -> `DivisionByZero` at
the `/`; sqrt / asin / acos out of domain -> `Domain(func)` at the function's column; a non-finite result (overflow,
`1e999`) -> `NonFinite` at that node's column; then `strip(Node) -> Expr` (the public tree carries no columns, so two
spellings of one tree are equal).

CANONICAL SPELLING (the one writer form): `(` + the tree + `)`, NO spaces, the fewest parentheses that re-read to the
same tree (a child of a binary operator is parenthesised when its precedence is lower, or, as the RIGHT child, equal:
`a-(b-c)`, `a/(b/c)` keep theirs, `(a-b)-c` writes `a-b-c`; a `Neg` child is parenthesised when it is binary or a
literal: `-(a*b)`, `-(2)`), function arguments joined by `,`, every number by `f64_text` (so `0.750` writes `0.75`,
a negative literal `-2`). Justification: (1) no spaces keeps an expression ONE token for the writer's top-level
key=value split that `diff` reads (diff.rs:245 `split` at spaces outside brackets), so diff names `length: 10 -> (t)`
with no diff code; (2) parentheses normalised to the tree for the same reason `Doc` equality ignores comments and key
order (lib.rs:328): the document keeps the MEANING written, and `(w*0.75)`, `( w * 0.75 )` and `((w)*0.75)` are one
expression; (3) parentheses that change the tree are kept, so nothing is ever re-associated (`a-(b-c)` is not
rewritten). The reader accepts any spacing inside the parens. `write(read(t)) == t` holds for canonical text and
`read(write(d)) == d` for every Doc whose values are its expressions' evaluation (the reader's output always is).

### src/lib.rs
- `Stmt::Param { id: String, value: f64, expr: Option<Expr> }` — `param <id> value=<f64 | (expr)>`; `value` is the
  evaluated value; `expr` None for a bare literal. A param id is an expression identifier `[A-Za-z_][A-Za-z0-9_]*`
  (else `BadId` at the id): one namespace with every other id (a duplicate is `DuplicateId`).
- `Stmt::Driven { stmt: Box<Stmt>, exprs: BTreeMap<Slot, Expr> }` with `pub struct Slot { pub key: String, pub at: u32 }`
  (`at` = the 0-based index of the number among the numbers of `key`'s value, left to right): a statement any of whose
  f64 values is written `(<expr>)`; `stmt` holds the evaluated values in its ordinary fields and is never itself
  `Driven` (SR1332's wrapping precedent: an older face that matches `Stmt::Extrude` never reads an expression's value as
  a literal it could edit and save over the expression). `Combined` sits INSIDE `Driven` (the reader wraps last).
- `Stmt::plain(&self) -> &Stmt` (the statement under a `Driven`, else itself); `Stmt::id` / `refs` arms: `Param` its id
  / the params its expression names; `Driven` the inner id / the inner refs then the expressions' params (so
  `intent`'s set graph, SR551, sees the parameter edge).
- `What` gains: `DivisionByZero`, `Domain(&'static str)` (the function), `BadExpr` (a malformed expression: the column
  of the fault), `UnknownFunction(String)`, `ArgCount { func: &'static str, want: u8, got: u8 }`. Reused, as the brief
  asks: `UnknownRef` (an unknown, forward or self reference: a forward param is "not declared on an earlier line",
  exactly what a later-declared body gets under SR1332), `WrongTarget` (a sketch / body / anything not a param),
  `NonFinite`, `DuplicateId`, `Unterminated` (a `(` not closed on its line, at the `(`), `BadNumber` (a malformed
  literal inside an expression, at it).
- `pub use expr::{Expr, BinOp, Func}`, `pub use replay::{ParamOut, Overridden, replay_with}`, `Slot`.

### src/lex.rs
- `Val::Expr { src: String, col: u32, value: Option<f64> }`; `Cur::value` gains `Some(b'(')`: the bytes to the
  matching `)` on the line (depth counted) are the expression (`Unterminated` at the `(` when the line ends first).
  A document without `(` lexes byte-for-byte as before (no existing valid value starts with `(`).
- `statement`: an unknown verb refuses `UnknownVerb` first (unchanged refusal, moved before the evaluation); then a
  pre-pass over the items (not for `param`) evaluates every `Val::Expr` leaf in document order with the params declared
  so far (State gains `params: BTreeMap<String, f64>` and `Kind::Param`), records `Slot { key, at }` -> Expr, and sets
  the leaf's value; `num` takes an evaluated `Val::Expr` as its number. An expression in an integer slot (`int`) refuses
  `BadNumber` at the value, in a word / string / reference slot `BadValue { key }` (the slot's existing refusals), in
  the header `BadValue { key }`: integer slots, the header and library documents (a `param` or a driven statement in
  a `.vugmachine` refuses `NotLibrary`, lex.rs:1061) take no expression — owed VUG-DOC-PARAM-INT. After typing, a
  statement with any slot is wrapped `Stmt::Driven`.
- `param <id> value=`: id as above; `value` a literal (`num`) or an expression (parse, resolve, eval); declared after
  its value, so `param w value=(w+1)` refuses `UnknownRef("w")` at the `w` in the expression.
- The override road: `read_with` becomes a thin call of a private `read_in(text, lib, overrides)`; an overridden param
  takes the override as its value (its expression is parsed and resolved, never evaluated, and kept in the Doc), and
  every later expression reads the override.

### src/write.rs
- `W` gains the current statement's slots (`Option<&BTreeMap<Slot, Expr>>`), the current key and the number's index
  in it: `key()` resets the index; ONE `W::num(x)` writes `(` + `Expr::text` + `)` where a slot names (key, index),
  else `f64_text(x)`, and advances; `W::f`, `W::nums` and print_layers' z go through it. `Stmt::Param` writes
  `param <id> value=<f64_text | (expr)>`; `Stmt::Driven` writes its inner statement with its slots. A document without
  a Driven / Param writes byte-identically.

### src/replay.rs
- `replay`: the statements are read through `Stmt::plain` (a flattened copy of the Doc when it holds a `Driven`; the
  lines kept), so every step is unchanged; `machine_of` folds `plain` statements; `Replay::params: Vec<ParamOut>`
  (`ParamOut { id, value, line }`, document order).
- `pub fn replay_with(doc: &Doc, tol: Tol, overrides: &[(&str, f64)]) -> Result<Replay, Overridden>`;
  `pub enum Overridden { UnknownParam(String), Duplicate(String), NonFinite(String), Refused(Refusal) }`: every id must
  name a `param` of the document (else `UnknownParam`, which also covers a sketch or body id), no id twice, every value
  finite; the document is re-read from `write(doc)` through `HeldLib(doc)` with the overrides (THE reader evaluates;
  `doc` is borrowed immutably, its text never touched), the lines set back to `doc`'s, and a refusal the overrides cause
  (`h = 1/(w-40)` with w = 40) comes back as `Refused` at the document's line (the column is the canonical line's).

### src/diff.rs
- `ordered` reads `s.plain()`. Nothing else: a param's `value: (w*0.75) -> (w*0.8)` and `length: 10 -> (t)` come
  through the generic road (an expression token is never a number, so a literal -> expression change is always named).

### intent.rs / suggest.rs / from_sketch.rs
- Expected unchanged. No `Fault` variant is added (replay is unchanged), so `fault_name`'s exhaustive match needs no arm;
  if the compile shows otherwise the arm is added. suggest's matches on `Stmt::Point` / `Circle` / `Line` /
  `Constraint` skip a `Driven` statement: a value a parameter drives is never proposed rounded (the proposal would
  replace the expression with a literal) — stated in the README clause.

## 4. Format version (SR652 / SR1332 precedent, version 1 kept)

An older build (doc_core at 46b6b7a4a, `git archive` into scratch, run for real) is expected to refuse `param` by
`UnknownVerb("param")` at column 1 and a canonical `(expr)` value by `BadNumber` at the value's column (a spaced
non-canonical one by `Trailing`); the witness is filed as older-reader.txt with what it actually says.

## 5. Tests (tests/param.rs, new; closed forms and sources in the comments; tolerances measured then pinned)

1. The plate: `param w value=40`, `param h value=(w*0.75)`, `param t value=10`; the 40 x 30 rectangle drawn with
   `(w)` / `(h)`, extruded `(t)`; a hole of radius `(min(w,h)/8)` = 3.75 at `(w/2)`, `(h/2)` cut through (`as=cut`,
   cutter from z = -1 by `(t+2)`): volume w h t - pi r^2 t (box l w h, cylinder pi r^2 h) at SR1332's pin 1e-14
   relative (measured first); `Replay::params` = [(w, 40, line), (h, 30, line), (t, 10, line)].
2. `replay_with(w = 80)`: h = 60, r = 7.5, the closed form at 80; `write(&doc)` before and after equal to the text.
3. A 3 x 3 table of overrides (w in {40, 60, 80} x t in {5, 10, 20}), each to its closed form.
4. Precedence and associativity, 14 rows, each value against the same f64 operations in Rust and the canonical text:
   a-b-c, a/b/c, -a*b, -(a+b), a+b*c, (a+b)*c, a*b/c, a/b*c, a-(b-c), a/(b/c), --a, a- -b, 2*-3, -(a*b), and the
   spellings that normalise (`( a + b )*c` -> `(a+b)*c`, `((a))` -> `a`).
5. Every function against libm's own value to the bit (`to_bits`), deg against `x * (PI / 180.0)`, pi against PI.
6. Every refusal by name, line and column: UnknownRef (unknown, forward, self), WrongTarget (a sketch, a body),
   DivisionByZero, NonFinite (overflow, `1e999`), Domain (sqrt -1, asin 2), BadExpr (`(w*)`, `()`, `(w w)`, `(2w)`, 65
   levels), UnknownFunction, ArgCount (min of 1, pi of 1), DuplicateId (param twice; param over a sketch id), BadId
   (`param a-b`), Unterminated, BadNumber (an expression in `tool number=`), BadValue (in the header), and the
   statement's own refusal of a computed value (a negative radius `(w-100)`: replay's existing refusal at the circle's
   line, measured and pinned); `replay_with`'s four `Overridden` names.
7. Round trip: `write(read(t)) == t` and `read(write(d)) == d` on every fixture of this file AND every `vug-doc`
   literal in tests/doc.rs, diff.rs, from_sketch.rs, intent.rs, intent_scan.rs, bool.rs (each existing one also writes
   byte-identically: no statement there becomes Driven).
8. An expression in EVERY f64 slot of the enumeration in section 1 (one document holding every verb, every f64 value
   `(..)` over params), read equal (through `plain`) to the literal twin, the Driven slot set equal to the enumeration,
   canonical round trip; an expression in an integer slot refuses.
9. diff: a param's expression change, a literal -> expression change, a param value change.
10. Every EXISTING doc_core test unchanged (92 at 46b6b7a4a, measured in the baseline run), and the ten-crate suite
    name sets identical apart from the added tests.
Go-red by mutation, one per new table, logged and restored by sha256: (m1) unary minus below * (precedence table
red); (m2) drop the division-by-zero check (the refusal table red); (m3) the writer skips the slot lookup (round trip
red); (m4) `replay_with` ignores the overrides (the 3 x 3 table red); (m5) a function mapped to the wrong libm call (the
to-the-bit table red); plus the no_std go-red.

## 6. Guards

Baseline before any edit (running now): `cargo test --offline --locked --no-fail-fast -p doc_core -p sketch_core
-p brep_core -p make_core -p geom_core -p mesh_core -p vug-view -p photo -p scan -p doc_host` (SR1332's set); after:
the same, name sets identical apart from tests/param.rs; `cargo check -p doc_core --no-default-features` rc 0 + go-red;
`./arroyo gates` (deps the known red); `bash unaos/scripts/ledger-check.sh` count before / after; evidence under
docs/dev/evidence/wave36-seat/vugdocparam/; LEDGER row SR1334 at the end (owner `rmbp (Vug)`, `fixed-unflown — ...`);
README doc_core row gains the clause; vug.md clause as in (c). Files: unaos/libs/cad/doc_core/src/{lib,lex,write,
replay,diff}.rs, src/expr.rs (new), tests/param.rs (new), unaos/libs/cad/README.md, docs/dev/LEDGER.md,
docs/dev/blueprint/vug.md, docs/dev/evidence/wave36-seat/vugdocparam/**. Not brep_core / sketch_core / geom_core /
vug-view / vugface_core / exec-branches.txt.

## 7. Departures from the brief's wording, for the measure to judge

- "evaluation at replay in document order": the evaluation runs in THE reader, in document order, at `read` and again
  at `replay_with` (which re-reads the document with the overrides and then replays). Reason: the f64 fields every
  existing consumer reads (vug-view, diff, intent, replay) must hold numbers, and only the reader has the column every
  refusal must name; `replay` itself then needs no evaluator, so there is one evaluator, not two. The order rule (a
  param names only earlier params) is the same.
- Integer slots, the header and library documents take no expression (owed VUG-DOC-PARAM-INT); every f64 slot of every
  statement does.
