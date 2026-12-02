# AETHERFACES — design (cut 99a98dab6, branch exec-aetherfaces)

## ALIGN

(a) CODEX handler. Aether = Web (`docs/CODEX.md:27`, Amendment II `:22`): the web browser. The faces it draws with are
not Aether's own: the type roles are DESIGN-LANGUAGE §2.2 / R124 (Inter, JetBrains Mono, Noto Sans as script
fallback), the same faces the kernel desktop (`video::text`, charter Kernel — wm) and the other ring-3 apps (Lumen = Vein,
Midden = Shell, Una = Tabula) draw with. The capability built here is "which file fills which text role, and which role a
CSS family list asks for": a text capability, owned by the text core every face already links.

(b) ONE core: `unaos/libs/text/font_core` (`no_std` + alloc, zero deps), module `font_core::ui` — it already holds
`Role` (`ui.rs:57`) and the `Engine` every face draws with. Two capabilities land in it, both appended at the `ui.rs`
tail (no line above moves; BP-video-19's anchor `ui.rs:303` was ALREADY stale at the cut — `Engine::stack` is at `ui.rs:325` — and the commit that edits BP-video-19 corrects it to `:325`):
  1. THE ROLE TABLE `font_core::ui::FACES` — moved, not copied, from the kernel's `video/text.rs:407` `tt::FACES`
     (same tuple type `(file, wire name, Role, bold)`), plus `FONT_DIRS`, the row rules and ONE ring-3 loader.
  2. THE GENERIC-FAMILY TABLE `font_core::ui::Generic` (css-fonts-4 keywords) + `role_of_family_list` + the named-family
     table + `STANDARD_ROLE`, and the one stand-in rule `Engine::draw_role`.
  Why font_core and not layout_core: the callers that must link it are the kernel (`video/text.rs`, `lumen.rs`), the
  four ring-3 ELFs (user-aether, user-lumen, user-midden, user-una), the builder (host, stages the table's files),
  layout_core, svg_core, handlers/aether and libs/text_host. ALL of them already link font_core; the kernel and user-lumen /
  user-midden / user-una do NOT link layout_core, and layout_core already depends on font_core (its Cargo.toml), never
  the reverse. `Role` lives in font_core. So font_core is the only crate every caller reaches.
  Callers (both faces): svg_core (`FontSet::generic` keyword match, reached on UnaOS through pdf_core / svg in
  user-aether and by the host); host = handlers/aether (`fonts::Generic::keyword`, `fonts::generic_of` read the shared keyword
  table) and the builder (stages exactly the table's rows); ring 3 / kernel = user-aether, user-lumen, user-midden,
  user-una (`txt::load` -> `font_core::ui::load_faces` / `load_first` with the roles each draws), the kernel
  (`tt::FACES = font_core::ui::FACES`, `restyle`'s two stand-in lines -> `Engine::draw_role`, `lumen.rs` LUMENUX face
  name from the table), layout_core (`Host::intern_family_list` default -> `role_of_family_list`).
  Lines that land OUTSIDE the core, each face-only:
  - each app's `txt.rs`: its read closure over its own syscall surface (user-aether `sys::read_file`, the others
    `vein_ring3::files::path_read`) and which roles it draws (aether: every UI role + scripts; Lumen: Sans, Mono;
    Midden/Una: Mono, then Sans) — the platform arm (file access) and the app's own choice of roles. Their private
    `FACES`/`NAMES`/`DIRS` arrays are DELETED.
  - user-aether `txt.rs::fstyle`: maps the layout id to a role through `layout_core::family_role` and `draw_role`, and
    passes the CSS weight as the variable face's `wght` — the drawing call, face-only.
  - layout_core `lib.rs`: `family_id(Role) -> u16` / `family_role(u16) -> Role` — the fixed family-LIST ids
    (0 sans, 1 serif, 2 mono, 3 standard) are layout_core's own interning, so their mapping to `Role` sits beside them;
    the decision of WHICH role a family list asks for is font_core's.
  - the builder: reading the repo's `fonts/<dir>/` files, `firmware/fonts.pins`, the licence, the optional script-face
    directories, writing the volume — file access on the build host (platform arm).
  - kernel `video/text.rs` (GUARDED FILE): only the mechanical reads of the shared table, listed line by line in §3.2.
  - handlers/aether `fonts/mod.rs`: the host's six-variant `Generic` enum stays (every host test names it); its
    `keyword()` and `generic_of()` read the shared table. libs/text_host is NOT changed: its `LINUX_GENERICS` /
    `MACOS_GENERICS` (`db.rs:605-621`) answer a different question — which INSTALLED family plays a generic on that
    host OS — a platform arm over the OS's installed faces, keyed by the keyword strings the host's `Generic::keyword`
    now takes from the shared table. No host test expectation is touched (the other seat's branch
    exec-rmbp-aetherfonthermetic owns those).
  - svg_core `fonts.rs:160-169` `FontSet::generic` (a FOURTH keyword match, reached on UnaOS through pdf_core / svg in
    user-aether; svg_core already links font_core): it maps a keyword to a family NAME in its own face set (like text_host),
    so its mapping stays, but its keyword match reads `font_core::ui::Generic::parse` (mechanical: five arms keyed by the
    shared enum; cursive / fantasy / serif / sans-serif / monospace exactly as today; ui-* and the rest -> None as today).
  No capability is built in one face only: the role table and the family table are read by the host builder, the host
  browser, the kernel and ring 3 from the one core.

(c) Blueprint rows (checked against the diff, one by one):
  - BP-shape-2 (capability both rings need = ONE no_std core in unaos/libs): KEPT — the two tables live in font_core.
  - BP-shape-10 (built in UnaOS, no new crate): KEPT — no dependency added anywhere except the builder taking font_core
    (in-tree path dep, the crypto_core shape already at `builder/Cargo.toml`).
  - BP-shape-11 (fonts.pins digests in-tree, no vendor firmware): KEPT — the builder now REFUSES the build on a
    vendored face whose pin is missing or mismatched (was: skipped the face).
  - BP-handlers-4 (host handler and on-UnaOS face share ONE no_std core): KEPT and extended — the host's generic
    keyword words are font_core's.
  - BP-handlers-2/-1: KEPT (no manifest change).
  - BP-video-19 (ONE fallback chain in the loader's table order: Inter -> Noto Sans -> Noto scripts -> DejaVu Sans ->
    font8x8): CHANGED in the same commit — DejaVu Sans leaves the chain (not vendored, no licence in fonts/); the table
    is `font_core::ui::FACES`, which `tt::FACES` names; anchor `ui.rs:303` corrected to `ui.rs:325` (stale at the cut), `text.rs:407` stays valid.
  - the BP-handlers Aether row (`handlers.md:90`: "`generic_of`, which reads `Generic::keyword()` as the one word
    table") and the PDF row (`handlers.md:114`: "`Fallback` from the DejaVu faces txt.rs reads"): CHANGED in the commit
    that changes them (the word table is font_core's; the PDF fallback is the table's Sans / Mono).
  - BP-ring3-*: KEPT (no ABI change; apps read faces over the same SYS_PATH_READ).

(d) LAWS: §3 (blueprint front gate; one arc; commit on the executor branch; licence — OFL faces only with their LICENSE,
no download, nothing copied from /usr/share/fonts into the repo), §3 "Dependencies" (R83), §4 (executor builds its own
fixture, one QEMU per fixture, go-red by mutation), §5 (verification by execution; `cmd > log 2>&1; echo rc=$?`; awk on
serial logs; a truncated run is never a pass; artifact certified with `LC_ALL=C grep -a -o -F`; a measurement carries
its base), §8 (THE SECOND MEASURE, R131). R104 (core inserted beside the host faces, host faces stay), R124 (the type
language), R85 item 12 (Noto script faces from the builder host — kept as the OPTIONAL path).

## 1. Measurement (at 99a98dab6, re-measured this session)

M1 Host-font dependence, the builder. `unaos/builder/src/main.rs:105-120` `KFONT_FACES` (14 files) and `:121-131`
`KFONT_DIRS` (9 host package dirs). `stage_fonts` (`:201`) searches `UNAOS_FONT_DIRS`, then the repo's three
`fonts/<family>/`, then the host dirs; a face not found is printed and SKIPPED (`:211`), a pin mismatch SKIPPED
(`:225`); nothing fails the build. Of the 14, only InterVariable.ttf, JetBrainsMono-Variable.ttf, NotoSans-Variable.ttf
are in the repo (`git ls-files fonts/`: 3 faces + 3 LICENSE). The other 11 (6 DejaVu, 4 Noto script, 1 CJK) come from
the build host or not at all. This host has DejaVu + the four Noto script faces under /usr/share/fonts/truetype, no CJK.
M2 Host-font dependence, the apps. user-aether `txt.rs:27-33` (DejaVuSans required + Bold + Mono + Mono Bold),
user-lumen `txt.rs:24` (DejaVuSans required + Bold + Mono), user-midden `txt.rs:20` and user-una `txt.rs` (identical
copy: DejaVuSansMono, then DejaVuSans). Each has its own DIRS. So on a build host without DejaVu every one of the four
apps draws font8x8. The kernel's `video/text.rs:407-422` table loads Inter / JetBrains Mono / Noto Sans first and
DejaVu only as stand-ins and as the chain tail (`DejaVuSans.ttf` Fallback) and the Serif role (`DejaVuSerif*.ttf`).
kernel `lumen.rs:416` names LUMEN.ELF's face by probing `DejaVuSans.ttf`.
M3 What the host-searched faces are for today:
  - DejaVu Sans / Bold: kernel chain tail after Noto (Role::Fallback), and the KERNELFONT stand-in sans when Inter is
    absent; the four apps' text face. DejaVu Sans Mono / Bold: the apps' mono; the kernel's grid only when JetBrains Mono
    is absent. DejaVu Serif / Bold: the kernel's Role::Serif (Settings `system.display.font = serif`); no app loads it.
  - Noto Sans Arabic / Hebrew / Devanagari / Thai: kernel Role::Script, `tests glyphs` (GLYPHS B676) and any
    non-Latin text on the desktop. CJK (.ttc, 18.6 MiB): kernel, read late (GLYPHSCARD B1010), `tests glyphs`' cjk line.
  - What an image loses without DejaVu (measured, `fc-query` charsets): DejaVu Sans covers 5918 code points; the three
    vendored faces 4453 together; 2566 DejaVu code points are covered by no vendored and no Noto script face — Braille
    256, Canadian syllabics 404, Georgian 82, Armenian 86, Misc Symbols 176, Dingbats 151, Math Operators 137, Arrows
    69, Geometric Shapes 52 (Box Drawing and Block Elements: 0 lost, JetBrains Mono has them). Those draw as `.notdef`
    / the font8x8 terminal. Every non-ASCII character inside a string literal of the kernel and the user-* crates was
    scanned: none falls outside the vendored set except the `tests glyphs` fixture's Arabic / Hebrew / Devanagari /
    Thai, which the optional Noto script faces cover. The Serif role has no face (no serif is vendored).
M4 Four generic-family keyword decisions (svg_core's `FontSet::generic`, `svg_core/src/fonts.rs:160-169`, is the fourth: keyword -> family name in its own face set, default serif): layout_core `lib.rs:193-204` (first family only, substring mono / courier /
consolas -> MONO, serif / times / georgia -> SERIF, else SANS); user-aether `txt.rs:133` (MONO id -> Role::Mono, every
other id incl. SERIF and STANDARD -> Role::Sans: `serif` draws sans); the host handlers/aether `fonts/mod.rs:81-90`
`Generic::keyword` + `:685-691` `GENERICS` / `generic_of` (six keywords; text_host maps them to installed families).
The kernel `video/text.rs:605-606` has its own stand-in rule (`if eng.has(r) { r } else { Role::Sans }`).
M5 font_core variable support: `Font::set_variation` / `with_variations`, `Engine::weight_for` instances `wght` from
`Style::weight` (else `bold_weight` 600 when `bold`), `opsz` from the size (`ui.rs:360-381`). Inter: wght 100-900 +
opsz 14-32; JetBrains Mono: wght 100-800; Noto Sans: wght 400-700 (fonts.pins header). No italic face and no `ital`
axis is vendored: italic stays the apps' shear (synthesized oblique).
M6 Pinned numbers that can move with the faces (UnaOS side): x86-aether.spec `:: AETHER: justify` (`lines=2`, regex
otherwise), `justify-paint` (`runs=6/6`, regex otherwise; its 4-blank-column split is calibrated in `main.rs:1438` for
DejaVu Sans 16px), `fixed=10/10 flow=900/500 sticky=300/0 hit=11` (boxes with explicit heights; text only for the hit
points), `radius ... row0_x=23 col0_y=8 covered=9324` (no text), `wheel -> PASS panel=60 page=0`, `pdf -> PASS pages=2
page=1/2` (PDF fallback faces). The start line `font=dejavu-sans font_kib= faces=` is unpinned by any spec. No x86 or
Pi spec pins `[kfont]` / `[font]` chain or `faces=`. MIDDENAPP / UNAAPP / LUMENUX: no spec row; the app lane's wire is
read by hand. font_core's own `tests/kernelfont.rs` / `tests/fontscraft.rs` are ENGINE oracles over named host DejaVu
files (SKIP when absent): they pin the engine on a named face, not the image's roles — not changed here, listed owed.
Base captures: `UNAOS_WC=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1 ./arroyo test 300` and the app lane at 99a98dab6 (scratch
base-*.log) give the old values quoted in §4.

## 2. Design

### 2.1 The role table (font_core::ui tail)
```
pub type FaceRow = (&'static str, &'static str, Role, bool);        // (file, wire name, role, bold) — tt::FACES' type
pub const FACES: &[FaceRow] = &[
  ("InterVariable.ttf", "inter", Sans, false),            // vendored fonts/inter/
  ("JetBrainsMono-Variable.ttf", "jetbrains-mono", Mono, false),  // vendored fonts/jetbrains-mono/
  ("NotoSans-Variable.ttf", "noto-sans", Fallback, false), // vendored fonts/noto-sans/
  ("NotoSansArabic-Regular.ttf", "noto-arabic", Script, false),   // optional (R85 item 12)
  ... hebrew, devanagari, thai, ("NotoSansCJK-Regular.ttc", "noto-cjk", Script, false)
];
pub const FONT_DIR: &str = "/system/fonts";  pub const FONT_DIR_CARD: &str = "/boot/system/fonts";
pub fn vendored_dir(row) -> Option<&'static str>   // Some(wire name) = fonts/<name>/ in the repo, REQUIRED; None for Script
pub fn row(name) -> Option<&'static FaceRow>; pub fn primary_row(role) -> Option<&'static FaceRow>
pub fn load_faces<E>(eng, roles: &[Role], read: &mut dyn FnMut(&[u8]) -> Result<Vec<u8>, E>) -> Result<Loaded, LoadErr<E>>
pub fn load_first<E>(... same ...)          // Midden / Una: the first role whose row loads
```
Row rule (one sentence, in code): a non-Script row is VENDORED at `fonts/<wire name>/<file>` with `LICENSE` beside it
and a `firmware/fonts.pins` row, REQUIRED by the builder; a Script row is an optional extra. DejaVu rows are deleted
(not vendored, no licence in fonts/). No serif row: no serif face is vendored (owed, §5).
Loader: rows of `roles` in role order, table order within a role, from the first of FONT_DIR / FONT_DIR_CARD holding the
first row (later rows from that dir only — today's aether / lumen rule); a `.ttc` collection is skipped (the CJK face is
over every ring-3 face cap; the kernel alone reads it, late); the first row is required (its read error / parse refusal
is returned, so the app's `font_why=` stays), later rows are optional; bytes leaked to `'static` as today; `Loaded`
carries faces, bytes, the names in load order and the regular Sans / Mono bytes (pdf.rs's `Fallback`).

### 2.2 The generic-family table (font_core::ui tail)
```
pub enum Generic { Serif, SansSerif, Monospace, Cursive, Fantasy, SystemUi, UiSerif, UiSansSerif, UiMonospace,
                   UiRounded, Emoji, Math, Fangsong }   // css-fonts-4 §4.2 + §4.3 (ui-*)
impl Generic { pub fn keyword(self) -> &'static str; pub fn parse(word) -> Option<Generic> /* ASCII case-insensitive, as CSS
  keywords are and as the host's generic_of and svg_core's lower-cased match already are */; pub fn role(self) -> Role }
  role: serif, ui-serif, math, fangsong -> Serif; monospace, ui-monospace -> Mono; sans-serif, system-ui, ui-sans-serif,
  ui-rounded, cursive, fantasy, emoji -> Sans (no cursive / fantasy / emoji face: Chromium Linux's own picks for
  cursive and fantasy are sans faces, Comic Sans MS and Impact).
pub fn named_family_role(name) -> Option<Role>   // a table of well-known names (Times New Roman, Georgia, ... -> Serif;
   Courier New, Consolas, Menlo, ... -> Mono; Arial, Helvetica, Inter, Segoe UI, ... -> Sans), then the name's own
   words (mono / code / courier / consol -> Mono; serif without sans -> Serif; sans -> Sans); None = undecided.
pub const STANDARD_ROLE: Role = Role::Serif;      // Chromium's standard font is Times New Roman; the host's id 3 too
pub fn role_of_family_list(value: &str) -> Option<Role>
   None for an empty value or a CSS-wide keyword (inherit / initial / unset / revert / revert-layer) — the cascade
   keeps inheriting; else the first entry that decides (a generic keyword always does, a named family when the table or
   its words decide), else STANDARD_ROLE (css-fonts-4 §5: no family matched -> the UA default).
impl Engine { pub fn draw_role(&self, role: Role) -> Role }   // role when a slot of it is loaded, else Role::Sans —
   the ONE stand-in rule (what `Engine::stack` already does for a missing primary; the kernel's restyle reads it).
```
With no serif vendored, `serif`, `ui-serif`, "Times New Roman" and the standard font ask for Role::Serif and DRAW with
`draw_role(Serif)` = Sans = Inter: said on the wire (`serif_face=owed`), one place.

### 2.3 Callers
- layout_core `lib.rs`: default `intern_family_list` = `role_of_family_list(value).map(family_id)`; new
  `family_id(Role)` (Serif->SERIF, Mono->MONO, else SANS) and `family_role(id)` (SANS->Sans, SERIF->Serif, MONO->Mono,
  STANDARD->STANDARD_ROLE, other -> Sans). Appended at the file tail except the default body, rewritten in place.
- user-aether `txt.rs`: FACES / NAMES / DIRS deleted; `load` = `font_core::ui::load_faces(eng, &[Sans, Mono, Serif,
  Fallback, Script], read_file closure)`; `fstyle` = `draw_role(family_role(sel.family))` with `.with_weight(sel.weight)`
  (CSS 700 draws wght 700 on a variable face, as text_host instances it); `name()` = the loaded primary sans name;
  new `face_names()` and `face_of(sel) -> (asked, drew, face)` for the witness. pdf.rs's Fallback reads `Loaded`'s
  regular Sans / Mono (comment updated).
- user-lumen `txt.rs`: `load_faces(&[Sans, Mono])`, `name()` = the loaded sans name. user-midden / user-una `txt.rs`:
  `load_first(&[Mono, Sans])`, `name` = the loaded row. Each keeps its `Why` (the loader's error maps into it).
  `load_first` keeps Midden / Una's own rule (`user-midden/src/txt.rs:87-118`): every row tried in BOTH directories, no
  directory pinning, a parse refusal moves on to the next directory / row; only `load_faces` pins the directory.
  user-aether's start reads 2,433,356 B of faces (Inter 879,708 + JBM 303,144 + Noto Sans 712,460 + the four Noto
  script faces 538,044) where it read 2,146,048 B of DejaVu: ~0.29 MB more; the start's font time / heap is MEASURED
  base vs tip from the wire (`font_kib`, the page report's timing), not assumed.
- user-lumen `main.rs:120` SYSTEM prompt: the face names become Inter / JetBrains Mono (the 40-characters figure is not
  re-measured, owed). prefs_core `schema.rs:301` doc: the table's faces.
- kernel `video/text.rs` (guarded, mechanical, §3.2), kernel `lumen.rs:413-416`: the face LUMEN.ELF draws = the table's
  Sans primary file / name (`font_core::ui::primary_row(Role::Sans)`).
- builder: `KFONT_FACES`, `KFONT_DIRS`, `kfont_tree_dirs`, the DejaVu licence paths deleted. `stage_fonts_from(repo,
  extra, host, volume) -> Result<Vec<String>, String>` iterates `font_core::ui::FACES`: a vendored row is taken ONLY from
  `<repo>/fonts/<name>/<file>` with `<repo>/fonts/<name>/LICENSE` and its fonts.pins row; missing face, missing licence,
  missing pin row or pin mismatch -> `Err("FONTS: REQUIRED vendored face … — build refused")` and the builder exits 1;
  a Script row is searched in `UNAOS_FONT_DIRS` (arroyo's pinned-.deb leg exports it, with its LICENSE beside the
  faces) then the host package dirs (R85 item 12): `KFONT_DIRS` is KEPT, renamed `SCRIPT_FONT_HOST_DIRS` and cut to the
  Noto directories (the DejaVu ones go), and the Noto copyright lookup `kfont_licences`' noto arm is KEPT, renamed
  `SCRIPT_FONT_LICENCES` (`/usr/share/doc/fonts-noto-core/copyright` …: on this host the Noto faces have no LICENSE
  beside them, so without it the four would drop off the image and `tests glyphs` would regress). `UNAOS_SCRIPT_FONT_HOST_DIRS`
  (colon list), when set, REPLACES that host directory list (an empty directory = the host unreachable; the licence
  lookup is then only `<dir>/LICENSE`). A script face is staged only with a licence, else named absent with the reason. Banner: one `FONTS: ui <name> <- fonts/<name>/<file> sha256=…
  pin=MATCH` line per vendored face, one `FONTS: script faces (optional, R85 item 12) staged=<n>/<m> from <dirs>:
  <names>; absent: <names>` line. MANIFEST.txt gains the `source` column `repo` / `script`.
- handlers/aether `fonts/mod.rs` (host, minimal, §3.3): `Generic::keyword` returns `font_core::ui::Generic`'s word via a
  private `shared()` map; `generic_of` matches through `font_core::ui::Generic::parse`. The host enum keeps its six
  variants: ui-* / emoji / math / fangsong still do not parse on the host (AETHER-UIGENERICS stays owed). No host test
  edited.

### 2.4 Witnesses
- `:: AETHER: start src=… bytes=… font=inter font_kib=<n> faces=<n> face_names=inter+jetbrains-mono+noto-sans[+noto-…] ::`
- NEW `:: AETHER: families -> PASS|FAIL [reason=…] str=Hamburgefonstiv size=16 serif=<asked>><drew>/<face>/<adv>
  sans-serif=… monospace=… times=… arial=… courier=… serif_face=<face|owed> ::` from a const page (six `<p>` with
  `font-family: serif | sans-serif | monospace | "Times New Roman" | Arial | "Courier New"`, 16px, the same string) laid
  out through the window's own road (cascade -> layout_core intern -> id -> `fstyle` -> engine); `adv` = the text
  fragment's laid-out width (2 decimals). PASS = asked roles serif, sans, mono, serif, sans, mono in that order, each
  drew = `draw_role(asked)`, the mono face differs from the sans face and the mono advance from the sans advance, and the
  serif probe drew a Serif slot if one is loaded (else `serif_face=owed`).
- `x86-aether.spec`: REQUIRE the start shape (face_names starting `inter+jetbrains-mono+noto-sans`) and the families
  line's roles and faces (advances as `\d+\.\d\d`); FORBID `:: AETHER: families -> FAIL`.
- kernel LUMENUX `font=<the table's sans name|font8x8>` (its doc `lumen.rs:324` updated with it).
- app lane, base vs tip: `:: MIDDEN: start … font=`, `:: UNA: start … font=`, Lumen's start `font= font_kib=`, the
  cell / size they print (LH_TT 14 / 15 stay: fixed line boxes the face is fitted into; the advance moves).

## 3. Files and the exact shape

3.1 `unaos/libs/text/font_core/src/ui.rs` tail: §2.1 + §2.2 + host tests in a new
`unaos/libs/text/font_core/tests/aetherfaces.rs` (role table: every vendored row's file exists in `<repo>/fonts/<name>/`
with LICENSE and a pin row; Script rows are not vendored; no DejaVu row; the generic table: every keyword round-trips,
each role, named families, list fall-through, CSS-wide -> None, standard; `draw_role`). Mutations that must go red
(run, reverted): drop the serif arm of `Generic::role`; make `role_of_family_list` read only the first entry; add a
DejaVu row to FACES; point `vendored_dir` at a wrong dir; `draw_role` returning the asked role.
3.2 `unaos/crates/kernel/src/video/text.rs` (GUARDED): `:67`/`:69` `DIR`/`DIR_CARD` = `font_core::ui::FONT_DIR` /
`FONT_DIR_CARD` (their doc lines `:66`/`:68` corrected in place: the builder stages them from the repo); `:402-406` doc
of the table -> a pointer to `font_core::ui::FACES`; `:407-422` the 14-row literal -> `pub const FACES: &[(&str, &str,
Role, bool)] = font_core::ui::FACES;`; `:605-606` `let fam = eng.draw_role(t.family); let mono = eng.draw_role(Role::Mono);`.
Nothing else in the file changes (the DejaVu stand-in branches in `load` at `:763`, `:784-788` and `font_witness`'s
`DejaVu` word become unreachable on any image this builder makes and are left as they are — named, not edited).
3.3 `handlers/aether/src/fonts/mod.rs` (HOST): `:81-90` `keyword` body + a private `shared()`; `:683-691` `generic_of`
body (the `GENERICS` array kept). libs/text_host: no change.
3.4 `unaos/libs/web/layout_core/src/lib.rs`: `:191-204` default `intern_family_list`; tail `family_id` / `family_role`.
3.5 user-aether `txt.rs`, `main.rs` (start line, families witness, the justify-paint comment re-measured), `pdf.rs`
comment; user-lumen `txt.rs`, `main.rs:120`; user-midden `txt.rs`; user-una `txt.rs`; their Cargo.toml / .ld comments
naming DejaVu.
3.6 `unaos/crates/kernel/src/lumen.rs:324` (doc) and `:413-416`.
3.6b `unaos/libs/media/svg_core/src/fonts.rs:160-169` `generic` keyword match -> `font_core::ui::Generic::parse`.
3.7 `unaos/builder/src/main.rs` (`:94-150`, `:174-243`, the two callers `:1590`, `:1701` exit on Err, tests `:2874-2912`),
`unaos/builder/Cargo.toml` (font_core path dep). The pins file is `unaos/firmware/fonts.pins`.
3.8 `unaos/arroyo`: the KERNELFONT2 comment naming `KFONT_FACES / KFONT_DIRS` (comment only, after no gate runs it).
3.9 `unaos/libs/sys/prefs_core/src/schema.rs:301` doc.
3.10 `unaos/scripts/specs/x86-aether.spec` rows; blueprint `video.md` BP-video-19, `handlers.md:90`, `:114`;
LEDGER SR10252; evidence `docs/dev/evidence/wave36-local/aetherfaces/`.

## 4. How each point is shown
1. Builder output of a real `./arroyo test` build: one `FONTS: ui …` line per vendored face naming `fonts/<name>/`; the
   staged MANIFEST.txt; then the builder package-only with `UNAOS_SCRIPT_FONT_HOST_DIRS=<empty scratch dir>` and `UNAOS_FONT_DIRS` unset
   (it is searched first and arroyo exports it): the same
   three UI faces at the same sha256, script faces absent and said so. A builder test with the repo fonts root pointed at
   an empty dir returns the REQUIRED error (go-red), and a test with a mismatched pin likewise.
2. `cargo test -p font_core --test aetherfaces` + the mutations above going red; the kernel, the four apps and the
   builder compile against the one table (`./arroyo check`).
3. The same test file for the family table; layout_core host test for `family_id` / `intern_family_list`; the
   `:: AETHER: families` line on the wire; `cargo test -p aether --lib font_family_quoted_generic` (the host's own tests
   over `generic_of`, unchanged) green.
4. Each M6 number from the base capture vs the tip capture, quoted; justify `lines`, `right` vs `box`, `runs`, `fixed`,
   `pdf`, the start line, the app lane's `:: MIDDEN: start … font=`, `:: UNA: start … font=`, LUMENUX `font=`.
Gates: `./arroyo gates` before each commit; QEMU one at a time (`pgrep -a qemu`, load stated);
`cd unaos && CARGO_BUILD_JOBS=4 ./arroyo check` whole on the committed tip, clean tree. aarch64 compile-checked only.

## 5. Owed (written now, re-checked at the end)
- AETHERFACES-SERIF: no serif face is vendored; serif draws Inter. Candidate Noto Serif (variable, OFL 1.1, the Noto
  family R124 already uses): its LICENSE into fonts/noto-serif/, a fonts.pins row, a Serif row in FACES — a download,
  Peter's.
- AETHERFACES-ITALIC: no italic face (InterVariable-Italic, JetBrains Mono Italic) is vendored; italic is sheared.
- AETHERFACES-SYMBOLS: 2566 DejaVu code points (Braille, Canadian syllabics, Georgian, Armenian, symbols, dingbats,
  math, arrows) have no vendored face; candidates Noto Sans Symbols / Symbols 2 / Math / Georgian / Armenian (OFL).
- AETHER-CJK-RING3: the CJK collection is kernel-only (late read); ring-3 apps skip it.
- KERNELFONT-ORACLE-FACES: font_core `tests/kernelfont.rs` / `tests/fontscraft.rs` still measure the engine on host
  DejaVu files (engine oracles, SKIP without them).
- LUMEN-PROMPT-WIDTH: the "about 40 characters a line" in Lumen's system prompt was set for DejaVu; not re-measured.
- AETHER-UIGENERICS (existing): the host parser does not take ui-* / emoji / math / fangsong.

- The arroyo pinned-.deb leg (`kfont_deb_stage`, `curl` at `arroyo:10055`) on the optional script path IS a download.
  It predates this arc (R85 item 12), is not run by `./arroyo test`, and this arc does not run it (no `esp-*` verb run).
- libs/text_host deliberately unchanged (reported): its per-OS tables key on keyword strings to pick an INSTALLED family.
