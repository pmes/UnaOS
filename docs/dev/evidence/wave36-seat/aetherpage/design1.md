aetherpage DESIGN 1: execCommand('copy') copies in the person's click, and a press counts as the person's action (AETHER-EXECCOMMAND-COPY + AETHER-ACTIVATION-PRESS: the same window of time)

ALIGN: (a) Aether, Web. (b) BP-handlers-4 / R104: this is the script binding and the shell's clipboard road, host only as all of js/ is; AETHER.ELF runs no script and has no clipboard native (aethercookie/for-bench.md 3), so there is no second face to share with and nothing goes into a core. (c) BP-handlers-4 kept. (d) LAWS 5 (measured, not argued), SECURITY.md clipboard rows.

MEASURED, Chromium 158, real events, in a namespace with loopback alone (exec_copy.txt, exec_focus.txt, exec_select.txt):
- true whenever it may run, also when nothing is copied; a trusted `copy` event is fired first; a listener that cancels says what is copied (cancel alone: clipboard untouched). Called again inside that event: false.
- may run: action of the person in the last 5 s, tab in front, and the document it is asked of has the focus (a page also while a frame in it has it). Else false.
- a field: what is selected in it; a password or disabled field: true and nothing copied.
- a frame of ANOTHER origin copies WITHOUT allow=clipboard-write. Only writeText() needs allow.
- select() on a field also focuses it; setSelectionRange() does not. Most copy buttons do t.select(); execCommand('copy') with no focus().
- text picked by script after the field was selected is what is copied, though the field still has the focus.
- pointerdown and mousedown already count as the action; the click after them does not count anew (held 5.6 s: refused). Escape and the wheel do not count.

BUILD:
1. new js/copy_command.rs (about 130 lines). run(vm, doc): the guard (has_transient, !behind, has_focus(doc), not inside itself), the event by the existing clip_event::fire, the text, clipboard::hand_over. enabled(doc) for queryCommandEnabled. The two rules "which element hears `copy`" and "what is copied" MOVE here from frame_copy.rs (clipboard_target, text_to_copy), which calls them: one rule for Ctrl+C and the command, no second copy.
2. js/window.rs exec_command and the two query functions: one arm / one word each, line-neutral.
3. js/controls.rs select_op: focuses the field by the road el.focus() takes, line-neutral.
4. js/mod.rs PageState: one field, `picked_over`: the field that had the focus when a script set a non-empty selection; set in selection::set_of, cleared when a selection is set in that field.
5. js/events.rs user_button: activation::note() and the close watcher's notice before pointerdown. click_with_activation notes only when no press came before it (keyboard, label, driver), by the click point that is there already.
6. Frames of another origin: Mail::Wrote gets a flag "by the command"; frame_wrote skips the `allow` test for it and keeps every other: the person's press or key in that frame in the last 5 s, the focus, the tab in front, 1 MB.

SAY IT PLAINLY: by 6, a frame that lacks allow=clipboard-write can put text on the clipboard after a click in it, by the command. So can it in Chromium, and `allow` never stopped it there. If you would rather keep ours stricter than Chromium, say so: then the command answers false in such a frame, and 6 falls away.

NOT DONE, owed by name: 'cut' (AETHER-EXECCOMMAND-CUT); over 1 MB we answer false, Chromium copies; a press in a foreign frame counts for the page too in Chromium, not here (AETHER-ACTIVATION-ANCESTORS, stricter); user-select:none text is copied here, by Ctrl+C too (AETHER-USER-SELECT); field blurred after select().

PIN THAT TURNS: tests/frame_wall.rs no_road_to_a_copy, "tried c,copy" -> "tried c,copy,copy": the person clicked in that frame, so its own command is now heard by its own window. take_copied() stays None there. By reading I found no other; select() focusing may turn one in engine_tests, and I would write to you before changing it.

TESTS: the rows above by real events in tests/clipboard.rs (396 lines) or a new tests/copy_command.rs, one through the shell (BrowserClipboardSet once, front tab only), go-reds for each guard. Ledger SR1945 (command), SR1946 (press).
