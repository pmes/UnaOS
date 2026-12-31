//! Where the unwinder finds the tables of the code it unwinds.
//!
//! Every program and every loaded object with std in it has its own copy of std, of the unwinder,
//! and of this. A copy looks at the object it is part of first, which needs nothing from the kernel
//! or a loader and is where nearly all frames are, and then at the others that a loader lists. No
//! state is kept that threads would share.
use crate::ops::ControlFlow;
use crate::sys::pal::objects::{self, Object, PT_GNU_EH_FRAME};

struct Finder;

static FINDER: Finder = Finder;

/// A constructor, because it is what runs both in a program, also in one where a C library has its
/// own `_start`, and in a loaded object. The number puts it before those that have none.
#[used(compiler)]
#[unsafe(link_section = ".init_array.00099")]
static SET_FINDER: extern "C" fn() = set_finder;

extern "C" fn set_finder() {
    // It fails only if a finder is set already, and nothing else in this copy of std sets one.
    let _ = unwind::set_custom_eh_frame_finder(&FINDER);
}

// SAFETY: what it answers is the `.eh_frame_hdr` that the linker made for the code at `pc`.
unsafe impl unwind::EhFrameFinder for Finder {
    fn find(&self, pc: usize) -> Option<unwind::FrameInfo> {
        let ours = |o: &Object| o.contains(pc);
        let object = Object::this().filter(ours).or_else(|| {
            objects::each(
                |o| if ours(&o) { ControlFlow::Break(o) } else { ControlFlow::Continue(()) },
            )
        })?;
        let table = object.headers.iter().find(|p| p.p_type == PT_GNU_EH_FRAME)?;
        Some(unwind::FrameInfo {
            text_base: None,
            kind: unwind::FrameInfoKind::EhFrameHdr(object.address(table)),
        })
    }
}
