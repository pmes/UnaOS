# ONEFACE-STRUCTS (SR1414): DESIGN — the second-home gate reads type declarations too

Base 3dc80af7e. Script work only: unaos/scripts/oneface-check.py (the gate), unaos/scripts/oneface.registry,
unaos/scripts/oneface.baseline. No Stria source changes; no cargo (no Rust file touched).

## Today
oneface-check.py `DECL` matches `const NAME:`, `static NAME:` and `fn name`, in code: comments and strings are stripped by
neutral-check's `lex`. A declaration becomes a finding only if its NAME matches a registry word.
- **Rule 1 (kernel):** a `distinct` word declared in any kernel file; a `word` only in a kernel file tied to the app (its
  CHARTER, or it names the core crate). The rule also flags a kernel file that names a face module.
- **Rule 2 (rings):** in the app's `scope`, a registered word declared outside its `core`.

So a planted `struct` / `enum` / `trait` / `type` is invisible, which was measured at SR1355: the planted `struct WordState`
passed. And a face-side copy of a core type under an unregistered name is invisible as well.

## Added
1. **DECL also matches `struct`, `enum`, `union`, `trait` and `type` NAME**, so rules 1 and 2 see registered words declared as
   types. Measured: this newly flags nothing at this tip; the control count kernel_decls goes 36098 -> 37985.
2. **RULE 3 (types).** The vocabulary is the core's own public types: `pub struct|enum|union|trait|type NAME` in the core's
   `src/`, minus test files (175 names for timeline_core). A finding is a type declared with one of those names:
   - in the app's scope outside the core;
   - or in a kernel file tied to the app.

   A `type` counts only when it is `pub`: an associated type in an `impl … for` (`type Error = io::Error;`) is never `pub`,
   and it is a binding, not a declaration.
3. **No `impl` rule.** An inherent `impl` can only be written for a type in its own crate, so a face's `impl` is on a face
   type, which rule 3 sees. A trait impl's behaviour is its fns, which DECL already scans.
4. **Registry:**
   - a new field, `samename`, written as `app | samename | <file>:<Name>  # why`: a face type that only shares a name with a
     core type, never a finding;
   - `stria | distinct | ring_key ring_byte  # census 0 (3dc80af7e)`: keyname_core's names, outside rule 3's single core.

## What rule 3 newly flags at 3dc80af7e (read-only, measure.py; measure-3dc80af7e.txt)

The rings (handlers/stria, vessels/stria-view, tools/nle, user-stria): 7 hits. vessels/stria-view and tools/nle have none.

| file | declaration | core namesake | verdict |
|---|---|---|---|
| handlers/stria/src/media.rs:44 | `trait FrameSink` ("where presented frames (and the audio meters) go") | render.rs:171 `pub trait FrameSink` ("where pictures go") | OWED ONEFACE-FRAMESINK: two picture sinks in one app; baselined. Whether the host player presents through `render::FrameSink` is the render line's call |
| handlers/stria/src/nle_export.rs:106, :118 | `type Error = std::io::Error;` | render.rs:205 `pub enum Error` | not a declaration: an associated type in an `impl … for`. Excluded by the `pub type` rule, so it is not flagged |
| unaos/crates/user-stria/src/bar.rs:31 | `enum Hit` (Play / Seek / Mute / Vol: the control bar) | view.rs:61 `Hit` (the canvas) | samename: the ring-3 player's bar, not the timeline canvas |
| unaos/crates/user-stria/src/main.rs:110 | `struct Line` (a console line buffer) | face/says.rs:28 `enum Line` | samename |
| unaos/crates/user-stria/src/main.rs:243 | `struct Refusal` (why a file did not open) | render.rs:220 `Refusal` (a budget layer) | samename |
| unaos/crates/user-stria/src/media.rs:258 | `struct Sound` (the decoder and its PCM) | render.rs:608 `enum Sound` (a render result) | samename |

The kernel's tied files: 7 hits.

| file | declaration | core namesake | verdict |
|---|---|---|---|
| audio/mixer.rs:66, audio/mod.rs | `struct Source` (a mixer stream) | lib.rs `Source` (a timeline source) | samename |
| video/export.rs:88 | `struct Report` (frames, bytes, ms an export wrote) | render.rs:230 `Report` | OWED ONEFACE-KEXPORTREPORT: the kernel export's accounting beside the render core's; retired by the bench's adoption of STRIARENDER / STRIAEXPORT; baselined |
| video/export.rs:497 | `type Error = String;` | render.rs `Error` | associated type: excluded |
| video/player.rs:84 | `enum Drag` (scrubber / volume knob) | view.rs `Drag` (the editor's drag) | samename: the media player's pointer |
| video/player.rs:90 | `struct State` (file playback) | face.rs `State` | samename |
| video/vplay.rs:76 | `struct Facts` (codec, size, fps a source has) | render.rs:125 `Facts` ("what a source is") | OWED ONEFACE-KFACTS: a second source-facts type; retired by the bench's adoption; baselined |

**Result:**
- **Baseline:** 20 -> 23 rows. They are the three owed findings, each row carrying its plan step after `  #`.
- **Samename rows:** 8. They are Hit, Line, Refusal and Sound in user-stria; Source ×2, Drag and State in the kernel.

The gate stays only-down:
- a NEW declaration goes red;
- a removed owed type goes STALE, and its row is deleted;
- a samename row whose declaration disappears goes STALE too. This is a new control, so the list cannot rot.

## Go-red (live plants in nle_face.rs, restored by copy with sha256 -c)
Each plant is one line and must make the gate NEW on its own:
- `struct WordState;` (a registered word, rule 2);
- `pub struct Layout;` (rule 3, a struct);
- `enum Answer {}` (rule 3, an enum);
- `union Clip { a: u8 }` (rule 3, a union);
- `trait SourceIndex {}` (rule 3, a trait);
- `pub type Facts = u8;` (rule 3, a pub type);
- `type Facts = u8;` (NOT flagged: a private alias. This is a control).

The self-test (`--selftest`, in memory) gains the same cases: a red per kind, and the samename and associated-type controls
green. It also stays green after the change. Then `./arroyo gates` once.
