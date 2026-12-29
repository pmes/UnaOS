DESIGN aetherwin item 1, new windows and tabs (SR1949; SR1950 the frame's half). No bandy message is missing.
ALIGN: Aether (CODEX web handler). Rule and tab model in handlers/aether (chrome/tabs.rs is the std-free model AETHER.ELF links); face-only: the shell's thread per tab. BP-shape-2, BP-handlers-4 kept. R104: no GTK or AppKit code is touched.
MEASURED (Chromium 158, sealed, cr/windows.py, w1.txt, w2.txt):
- Click, Enter or window.open: in front. Middle, Ctrl, Ctrl+Enter: behind; with Shift: in front. Shift alone: a window. Ctrl held while script calls open(): behind.
- _blank has no opener; rel=opener, target=name and open() have one; a middle or Ctrl click never has.
- One window per act: open() uses the act up, the 2nd is null. 1 s after a click yes, 5.5 s no, no act no, Escape no. Open in mousedown: the one in the click is null.
- auxclick prevented stops a middle click, click prevented a Ctrl click. javascript: opens nothing by either. file: from the web: null.
- Frames alike, by the frame's own act (a press on the page does not count). Sandbox needs allow-popups for open() and _blank, not for a person's middle click. Without allow-popups-to-escape-sandbox the new page is sandboxed too.
- Cause and cookies: Strict not sent across sites, Lax sent; a sandboxed frame is nobody.
SHAPE
1. New js/new_tab.rs: `NewTab { nav: OpenDocument, from: Initiator, front: bool }`, and ONE function ask(from context, nav, front) that all roads go through: link, form, open(), middle/Ctrl click. It refuses unless the tab is in front, the sandbox allows it, the address is http(s) (file: only from a file: page) and activation::consume() had an act. Refused: null, console line, status line. AetherEngine::take_new_tabs() drains, as take_copied().
2. Event gets Held(mods) and Middle(x, y, mods); both reach a frame's engine by Order::Event as presses do. click/mousedown/auxclick then tell the truth of ctrlKey and shiftKey.
3. A frame's engine: Mail::Open to the page, which holds it to its OWN record (Remote.given within 5 s, one per given act, the hub's sandbox, current engine) and stamps Initiator::frame(origin). One new road, counted in frame_wall.rs, named in SECURITY.md.
4. TabStrip::open_from(opener, front): to the right of the opener, after those it opened before, in its group; closing it goes back to the opener.
5. Status line, security/notice.rs, once a document: "This page tried to open a window. Aether did not let it."
SHELL LINES (vessels/aether-shell/src/main.rs; new code in new_tab.rs beside it): enum TabCmd +Go, enum TabReport +Open; handle(): +BrowserButton down (mods), +BrowserAuxButton middle; the POST/GET body after take_pending_nav (703-724) becomes one fn go(nav, from) that Go uses too; after_turn(): one drain line; open_tab(): split so a tab can be made without activating it; on_bus(): the two button messages join the to_active list; on_report(): one arm.
DEPARTURES, yours to pass or fail:
a. The new tab has NO opener, also for open() and rel=opener: every tab is an engine on its own thread. open() returns the engine's own window as today; when it gets a web address the tab is asked for and the page's window reads closed, which is what Chromium does when COOP cuts the two. Cost: "sign in with" pop-ups that answer by opener.postMessage do not finish. Owed AETHER-WINDOW-OPENER (with name reuse, close()).
b. A sandboxed frame with allow-popups but no -to-escape-sandbox: refused by name, since a tab cannot be sandboxed from outside yet. Owed AETHER-WINDOW-SANDBOX.
c. open() of about:blank, blob:, data: stays an unseen window in the engine as today, now under the popup rule. Owed AETHER-WINDOW-WRITTEN.
d. Shift+click and width=: a tab in front, Aether has one window.
PINS THAT TURN: engine_tests.rs audit_forms_target_blank_staged: old take_pending_nav "Get https://example.com/go?q=1", new none there and the same GET in take_new_tabs(). cookie_nav.rs:243: old an engine window that asks and a _blank POST by script that moves the page itself, new neither is sent (no act), and with a press each comes out with its cause. wpt3_gaps:450, wpt4_gaps:37, frame_gate:123 (and wpt_dom's runner): they open windows with no act; asserts unchanged, one line added that turns the popup rule off for the test (#[doc(hidden)] js::activation::any_popup, thread-local, as remote_frame::fault_next).
POST from a frame to _blank rides on NewTab in item 2; in item 1 it stays refused by name.
GO-REDS: act not consumed; 5 s; sandbox; the page's own record of the frame's act; front/behind; cause = person; auxclick prevented; file:.
