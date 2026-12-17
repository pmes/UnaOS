# QUARTZITE-MAC-ESC-TAB (owed, for the bench): on macOS, Escape and Tab never reach a surface's controller

WHERE:
- `libs/quartzite/src/platforms/macos/image_view.rs`, `key_down` (the `#[unsafe(method(keyDown:))]` override).
- At 493947db6 these are lines 416-430, the path a surface with a synapse takes (vug-view's window, `main.rs:234`):

```rust
                let mut it = text.chars();
                match (it.next(), it.next()) {
                    (Some('\u{7f}'), None) | (Some('\u{8}'), None) => {
                        syn.fire(bandy::SMessage::BrowserKey("BackSpace".into()));
                    }
                    (Some('\r'), None) | (Some('\n'), None) => {
                        syn.fire(bandy::SMessage::BrowserKey("Return".into()));
                    }
                    (Some(c), _) if !c.is_control() => {
                        syn.fire(bandy::SMessage::BrowserText(text));
                    }
                    _ => {}
                }
                return;
```

WHAT IS DROPPED:
- `charactersIgnoringModifiers` is "\u{1b}" for Escape and "\t" for Tab. Both are control characters, so they fall to `_ => {}`.
- Nothing is sent. The study screen's Escape (stop a solve, cancel a pick, unpin a reading) and Tab never arrive on a Mac.
- Shift+Tab (NSBackTabCharacter "\u{19}") is dropped the same way.
- The keys carry no modifier flags except Cmd.

WHAT IT SHOULD SEND: two arms before the `!c.is_control()` arm. These are GTK names, which vug-view's edge passes through as they are (vug-view `keys::name` would also name the raw characters):

```rust
                    (Some('\u{1b}'), None) => {
                        syn.fire(bandy::SMessage::BrowserKey("Escape".into()));
                    }
                    (Some('\t'), None) => {
                        syn.fire(bandy::SMessage::BrowserKey("Tab".into()));
                    }
```

WHY NOT DONE HERE:
- The mapping is inline in an objc method of a `#[cfg(target_os = "macos")]` module. There is no pure function a Linux unit test could exercise.
- The grant was for a pure mapping function and its test only, and the ruling said not to edit blind.
- Extracting a pure `fn mac_key_message(text, flags) -> Option<SMessage>` and testing it is the bench's change, made where it can be built and run on a Mac.
