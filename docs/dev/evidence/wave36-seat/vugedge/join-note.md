# Joining a branch that adds a refusal

`doc_core::What`, `doc_core::Fault` and `make_core::Refusal` are said in one file, `unaos/libs/cad/doc_core/src/words.rs`, by matches with no `_` arm. A branch that adds a variant
does not compile after the join. That is meant. To mend it:

1. In `words.rs`, add one line to the match the compiler names: `What::NewOne(x) => format!("what is wrong; what to change")`. No program name, no brace,
   no full stop at the end; count from 1; lengths in mm.
2. In `unaos/libs/cad/doc_core/tests/words.rs`, add the variant to the list and to the match under it, and raise the count by one.
3. Add the row to `sentences.md` here.

If the branch wrote its sentence in `Display` of `doc_core::Refusal` (src/lib.rs) or of `Failure` (src/replay_study.rs), move the sentence into `words.rs` and leave the short
name before it out; those two only add the line and the column. A new kind of statement needs a line in `Kind::words` (src/lex.rs) in the same way.
