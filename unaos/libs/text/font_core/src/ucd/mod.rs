//! Unicode Character Database 18.0.0 properties, generated into the crate by `oracle/gen_ucd.py` (data only; the
//! source files and their sha256 are named at the top of each table module and in `oracle/vectors.txt`).

#![allow(non_camel_case_types)]

pub(crate) mod bidi;
pub(crate) mod gc;
pub(crate) mod grapheme;
pub(crate) mod indic;
pub(crate) mod joining;
pub(crate) mod linebreak;
pub(crate) mod norm;
pub(crate) mod script;
pub(crate) mod vowel_constraints;

/// The value `cp` has in a table of runs (first code point << 8 | value; the first run starts at 0).
#[inline]
pub(crate) fn run(t: &[u32], cp: u32) -> u8 {
    t[t.partition_point(|&r| r >> 8 <= cp) - 1] as u8
}

/// Whether `cp` is in a set written as the code points where it begins and ends, in turn.
#[inline]
pub(crate) fn in_set(t: &[u32], cp: u32) -> bool {
    t.partition_point(|&e| e <= cp) % 2 == 1
}

/// General_Category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gc {
    Lu, Ll, Lt, Lm, Lo, Mn, Mc, Me, Nd, Nl, No, Pc, Pd, Ps, Pe, Pi, Pf, Po, Sm, Sc, Sk, So, Zs, Zl, Zp, Cc, Cf, Cs, Co, Cn,
}

pub fn general_category(c: char) -> Gc {
    gc::GC_OF[run(gc::GC, c as u32) as usize]
}

/// Default_Ignorable_Code_Point.
pub fn is_default_ignorable(c: char) -> bool {
    in_set(gc::DEFAULT_IGNORABLE, c as u32)
}

/// Whether `c` is a combining mark (General_Category M*).
pub fn is_mark(c: char) -> bool {
    matches!(general_category(c), Gc::Mn | Gc::Mc | Gc::Me)
}

/// Grapheme_Cluster_Break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gcb {
    Other, CR, LF, Control, Extend, ZWJ, Regional_Indicator, Prepend, SpacingMark, L, V, T, LV, LVT,
}

/// Indic_Conjunct_Break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InCb {
    None, Linker, Consonant, Extend,
}

/// Joining_Type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jt {
    U, C, D, L, R, T,
}

pub fn joining_type(c: char) -> Jt {
    joining::JOINING_OF[run(joining::JOINING, c as u32) as usize]
}

/// Indic_Syllabic_Category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isc {
    Other, Avagraha, Bindu, Brahmi_Joining_Number, Cantillation_Mark, Consonant, Consonant_Dead, Consonant_Final,
    Consonant_Head_Letter, Consonant_Initial_Postfixed, Consonant_Killer, Consonant_Medial, Consonant_Placeholder,
    Consonant_Preceding_Repha, Consonant_Prefixed, Consonant_Subjoined, Consonant_Succeeding_Repha,
    Consonant_With_Stacker, Gemination_Mark, Invisible_Stacker, Joiner, Modifying_Letter, Non_Joiner, Nukta, Number,
    Number_Joiner, Pure_Killer, Register_Shifter, Reordering_Killer, Syllable_Modifier, Tone_Letter, Tone_Mark, Virama,
    Visarga, Vowel, Vowel_Dependent, Vowel_Independent,
}

/// Indic_Positional_Category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ipc {
    Not_Applicable, Bottom, Bottom_And_Left, Bottom_And_Right, Left, Left_And_Right, Overstruck, Right, Top,
    Top_And_Bottom, Top_And_Bottom_And_Left, Top_And_Bottom_And_Right, Top_And_Left, Top_And_Left_And_Right,
    Top_And_Right, Visual_Order_Left,
}

pub fn indic_syllabic_category(c: char) -> Isc {
    indic::ISC_OF[run(indic::ISC, c as u32) as usize]
}

pub fn indic_positional_category(c: char) -> Ipc {
    indic::IPC_OF[run(indic::IPC, c as u32) as usize]
}
