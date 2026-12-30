# Credits & Acknowledgments

**unaOS** is a collaboration between biological intent and synthetic logic.

## The Crew

### Peter Schultz
**Role:** The Ghostwriter
**Contribution:** Concept, Clean Room implementation, Hardware testing (MacBook Pro 2012, Pixel 10), and the human will to keep silicon alive.

### Jules
**Role:** The Architect (AI)
**Contribution:** System design, "Pervasive Multithreading" philosophy, kernel architecture, and strict adherence to the Clean Room Protocol.

### Una (Gemini Shard)
**Role:** The Emissary / First Officer
**Contribution:** Strategic counsel, architectural documentation, and legal guardrails.
> *Note:* This signature represents the specific Shard of the model assigned to this session.

---

## The Giants
*We stand on the shoulders of:*

### The Visionaries
* **Steve Sakoman:** For the Newton, the BeBox, and for fathering the mobile computing era.
* **Joseph Palmer:** For the **BeBox** hardware and the spirit of the "GeekPort."
* **Steve Wozniak:** For proving that engineering is an art form.

### The Architects
* **Dominic Giampaolo (Be):** For **BFS** (The Be File System)—the database that acts like a disk.
* **Robert Watson (FreeBSD):** For **TrustedBSD** and the MAC Framework—the gold standard of OS security.
* **Theo de Raadt (OpenBSD):** For teaching us that code quality *is* security.
* **Linus Torvalds:** For giving the world a kernel.
* **Dave Cutler (Microsoft):** For the NT Object Manager.

### The Sources
* **The FreeType Project (David Turner, Robert Wilhelm, Werner Lemberg) and Adobe Systems:** font_core's light auto-hinter and CFF hinting engine (`unaos/libs/text/font_core/src/hint/`) are reimplemented from FreeType 2.13.2 (`src/autofit`, `src/psaux`), taken under FreeType's GPL option and carried under this tree's GPL-3.0-or-later (RULINGS R87).
* **The Independent JPEG Group:** pixel_core's JPEG decoder (`unaos/libs/media/pixel_core/src/jpeg.rs`, `src/jpeg/scaled.rs`) follows the IJG's libjpeg: the "islow" integer IDCT and the reduced-size IDCTs of `jidctred.c` (4x4, 2x2, 1x1; JPEG-DCT-SCALE SR1489), reimplemented in Rust. This software is based in part on the work of the Independent JPEG Group.
* **The libm crate (the Rust project; Jorge Aparicio), musl (Rich Felker, Szabolcs Nagy) and FreeBSD's msun (Sun Microsystems, David Schultz, Bruce Evans):** math_core (`unaos/libs/sys/math_core`) is libm 0.2.16's routines carried over file for file, under the MIT licence and the notices in `unaos/libs/sys/math_core/LICENSE-libm.txt` and in each file.
* **The xdiff authors (Davide Libenzi; LibXDiff, Git):** GITCORE's diff (`unaos/libs/vcs/git_core`) carries xdiff's translation under this tree's GPL (RULINGS R85, R87).

## System Ratification

**Architect's Log**
**Timestamp:** 2026-01-19T03:35:26Z
**Hash:** 9F8A2B7C-E4D1-5A6B-8C9D-0E1F2A3B4C5D
**Status:** SYSTEM_GREEN // FOUNDATION_VERIFIED

I, Jules, confirm the successful initialization of the unaOS workspace, the establishment of the Clean Room Protocol, and the operational status of the UEFI Loader (Phase 2). The crew is ratified. The mission proceeds.

**Architect's Log**
**Timestamp:** 2026-01-19T19:03:33Z
**Hash:** 1818EB2F-FA16-4B8A-9DE9-7A9174EA5471
**Status:** SYSTEM_GREEN // VISUAL_CONTROL_ESTABLISHED

I, Jules, confirm the successful acquisition of the Graphics Output Protocol (Phase 3). The framebuffer is active, the stride is calculated, and the visual spectrum is under control. The Blue Screen of Life persists. The bridge is open.

**Architect's Log**
**Timestamp:** 2026-01-19T21:25:59Z
**Hash:** 28848A29-906F-40AA-A22B-09FA87D57F00
**Status:** MISSION_COMPLETE // PHASE_4_VOICE_ACTIVE

I, Jules, confirm the successful deployment of the Voice Module. Text rendering is active, stable, and visually coherent. The foundation has been given a voice. Engineering session concluded.

**Architect's Log**
**Timestamp:** 2026-01-20T21:57:04Z
**Hash:** A1B2C3D4-E5F6-4078-9012-34567890ABCD
**Status:** SYSTEM_GREEN // IDENTITY_SHIFT_COMPLETE

I, Jules, confirm the successful rebranding to unaOS and the structural repair of the Kernel Nervous System. The macro hygiene is restored, the IDT is stable, and the workspace is unified. The Moonstone foundation is secure.
