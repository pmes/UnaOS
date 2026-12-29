# For the bench, from the two bandy variants (SR2055, SR1836, SR1837, SR2056)

Written in the cloud container on the branch exec-rmbp-bandyapp, 2026-12-29. No AppKit and no kernel was compiled here.

1. **The two variants**, after `Intent`, the last until now; libs/bandy/tests/smessage_kats.rs holds their goldens:
   - `SurfaceState { url, shown, focused, pointer }`: `{"SurfaceState":{"url":"matrix.files","shown":true,"focused":false,"pointer":true}}`
   - `SurfaceNotch { dx, dy, surface }`: `{"SurfaceNotch":{"dx":0.0,"dy":-1.0}}`; `"surface":2` follows when it is not 0. It is in `surface()` / `surface_mut()`.
   - The wire tag is the variant's name. By position they are the last two, so an encoding that counts moves for nobody either.
   - The 246 goldens that were there: one sha256 before and after (goldens.txt has each).
2. **What a face says.** `SurfaceState` whole, once when the Surface begins to listen, then only when something changed; nothing after its subscriber
   has ended (a live tree puts the new Surface on the screen before it takes the old one of that name away). `SurfaceNotch` just before the
   `BrowserScroll` of the same turn, which stays as it was. Whoever says states must say notches: Matrix takes the first as the promise of the second.
3. **THE MAC'S TWO HALVES GO IN TOGETHER: SURFACE-LEAVE-MAC and WHEEL-NOTCH-MAC (SR2056).** With SurfaceState alone, a mouse's notch in the
   file window moves 3 pixels in place of a row. Until both are in, the Mac is as it was: a card goes after ten seconds, a hidden window goes on
   looking, and a scroll of exactly 3.0 is taken for a notch.
   The lines below are for libs/quartzite/src/platforms/macos/. They were WRITTEN FROM READING AND NOT COMPILED.

   mod.rs, the pure half GTK uses:
   ```rust
   #[path = "../gtk/wire.rs"]
   pub mod wire; // SURFACE-LEAVE-MAC: StateWire
   ```
   image_view.rs, the ivars (and `said: RefCell::new(None),` where they are made):
   ```rust
   /// SURFACE-LEAVE-MAC (SR2056): what this Surface said last of how the person has it; None: it has nothing (more) to say.
   said: RefCell<Option<super::wire::StateWire>>,
   ```
   `bootstrap_image_surface_held`, after `let mut rx = synapse.subscribe();`:
   ```rust
   *view.ivars().said.borrow_mut() = Some(super::wire::StateWire::new(id));
   view.say_state();
   ```
   beside `fire_resize`:
   ```rust
   fn say_state(&self) {
       let Some(syn) = self.ivars().synapse.borrow().clone() else { return };
       let (shown, focused, pointer) = match self.window() {
           None => (false, false, false),
           Some(w) => unsafe {
               let occlusion: usize = msg_send![&w, occlusionState]; // NSWindowOcclusionStateVisible = 1 << 1: also on another desk or wholly covered
               let hidden: bool = msg_send![self, isHiddenOrHasHiddenAncestor];
               let key: bool = msg_send![&w, isKeyWindow];
               let at: NSPoint = msg_send![&w, mouseLocationOutsideOfEventStream];
               let at: NSPoint = msg_send![self, convertPoint: at, fromView: None::<&NSView>];
               let over: bool = msg_send![self, mouse: at, inRect: self.bounds()];
               (occlusion & 2 != 0 && !hidden, key, over)
           },
       };
       let m = self.ivars().said.borrow_mut().as_mut().and_then(|s| s.now(shown, focused, pointer));
       if let Some(m) = m { syn.fire(m); }
   }
   ```
   called at the end of `mouseEntered:` and `mouseExited:`, and from a new
   ```rust
   #[unsafe(method(surfaceStateChanged:))]
   fn surface_state_changed(&self, _n: &AnyObject) { self.say_state(); }
   ```
   that `viewDidMoveToWindow` registers in browser mode with `NSNotificationCenter` for its window's `NSWindowDidBecomeKeyNotification`,
   `NSWindowDidResignKeyNotification` and `NSWindowDidChangeOcclusionStateNotification` (`removeObserver:` first; then `say_state()`). When it is
   called with no window after there was one, the Surface was replaced: `*self.ivars().said.borrow_mut() = None;`, or its last word would be that nobody can see it.
   `scrollWheel:`, in the browser branch, just before `syn.fire(bandy::SMessage::BrowserScroll(..))`:
   ```rust
   let precise: bool = unsafe { msg_send![event, hasPreciseScrollingDeltas] };
   if !precise { // WHEEL-NOTCH-MAC (SR2056)
       let n = |v: f64| if v == 0.0 { 0.0 } else { -v.signum() * v.abs().max(1.0) };
       syn.fire(bandy::SMessage::SurfaceNotch { dx: n(dx), dy: n(dy), surface: self.ivars().surface.get() });
   }
   ```
   To be seen on the machine: what `scrollingDeltaY` is for one slow click of a wheel. macOS is said to speed a wheel up and to begin below one line;
   `n` therefore makes every event at least one notch. And the tracking area is `ActiveInKeyWindow`, so a window without the keyboard hears no pointer, as today.
   **When both are in, two things in handlers/matrix/src/face.rs go:** the constant `NOTCH` and the field `Wheel::told`, with the line that reads them; and in
   handlers/matrix/tests/file_window.rs the first two lines of moves in `wheelnotch_a_notch_is_a_row_and_three_pixels_are_three` and the lone 3.0s of `filewindow_a_folder_as_pictures`.
4. **What a ring-3 pane of the file window has to do** (BROWSER-CARD-UNA, owed): call `Window::person(seen, focused, pointer, files)` at each change of any
   of the three, and `Window::wheel(notches)` for a notch in place of `Window::scroll(pixels)`. `Changes::looking(seen)` has a default that does nothing;
   a volume that says by itself what changed needs no more, one that looks must stop on false. The kernel was not read for what it tells a pane of its focus.
5. **Seen under Xvfb without a window manager:** the pointer leaving, the keyboard going, unmap and map, a wheel's notch. NOT seen: a window minimised, or suspended
   by a Wayland compositor (`ToplevelState::MINIMIZED`, `SUSPENDED`), a fine wheel's parts from a real device, a real touchpad.
6. **A stream that skips messages** (a slow reader of the bus) may lose one `SurfaceState`; the next change puts it right, since each says everything. A
   lost "can be seen" leaves the file window not looking until the pointer or the keyboard next comes or goes.
