# Merging exec-docsize with exec-pixelsize and exec-fontsize

DOCSIZE (LEDGER SR10650-SR10661). Made and tried against exec-pixelsize `78c29b02d` and exec-fontsize `a0e53bda7`. One merge, all
three and the patch: until then a progressive JPEG over some 2.2 Mpx is a grey box in AETHER.ELF, and the panic of SR10622 can be
reached from a PDF.

1. Merge the branches. git shows conflicts in docs/dev/LEDGER.md (keep every row) and in four files of code:

   **`unaos/crates/user-aether/src/main.rs`. Both picture decodes keep exec-pixelsize's budget and take exec-fontsize's `subresource`:**
   - in `favicon`: `Ok(bytes) => pixel_core::decode_first_frame_within(&bytes, &pixel_core::still_of(PICTURES - style::image_bytes().min(PICTURES)))`
   - in the loop over a page's pictures (after `style::set_images`): `let room = pixel_core::still_of(PICTURES);` before it, and in it
     `subresource(&page.path, s)`, then `pixel_core::decode_first_frame_within(&bytes, &room).ok()`

   exec-fontsize and exec-docsize alone have plain `pixel_core::decode(&bytes)` at both: a small compressed picture then asks for 256 MB
   and ends the browser. After the merge `pixel_core::decode` stands nowhere in user-aether (it is there for tests and the feature
   `host` only, so it should not compile). Also in this file: `page.pdf = None` first in `load`, `pdf::fetch`, and the page's `source`
   only of a `pdf::Got::Bytes`; `app.dirty = false; let mut more = false;` before the drawing and `app.dirty |= more;` after it; `quit`
   before the `#[cfg(not(test))]` of the panic handler.

   `user-aether/src/net.rs`: `go(url, may, sub)` is the one road, `fetch_by` calls it with `false`; `Elf` has both sides' fields, and `Long` is
   taken out of it after the hosts are noted.

   `user-aether/src/pdf.rs`: `refused_page(&got, r)` stays, and in that function `crate::esc(&crate::elide::address_text(got))`.

   `unaos/scripts/kernelwall.registry`: both rows; svg_core's is measured again (the patch adds to it).
2. `git apply docs/dev/evidence/docsize/after-pixelsize.patch` at the root of the repository.
3. layout_core (`apply_css_filter`), mesh_core and photo_core (`xml::Document::parse`) state their budgets, and `Budget::unstated` goes.

The branch touches no kernel file: `git diff --name-only 48f9cd707 <tip> -- unaos/crates/kernel` is empty.
