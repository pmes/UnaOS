// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 5670-6473,
//! the blocks STRIAKEYMAPSTORE to STRIAHELPSEARCHLIVE, moved whole.

use super::*;

// ---- STRIAKEYMAPSTORE (LEDGER SR917): the key map's Principia row (named tail block) ----
// The key map's HOME is Principia's store (`stria.keys`, prefs_core SCHEMA): stria-view reads it once at a window's open
// through quartzite `chrome_rows::stored_str` and hands the text to [`Face::with_keys`]; `--keys` on the command line wins.
// The face reads no store; the witness never reads the person's store.

/// STRIAKEYMAPSTORE (SR917): Principia's namespace for the key map row.
pub const KEYS_NS: &str = "stria";
/// STRIAKEYMAPSTORE (SR917): Principia's key for the key map row (`stria.keys`).
pub const KEYS_KEY: &str = "keys";

/// STRIAKEYMAPSTORE (SR917): the key map text a window opens with: the `--keys` flag when given (even empty; the store is
/// then not asked), else the stored row, else "" (the built-in KEYS table alone).
pub fn keys_text(flag: Option<&str>, stored: impl FnOnce() -> Option<String>) -> String {
    match flag {
        Some(t) => t.to_string(),
        None => stored().unwrap_or_default(),
    }
}

// ---- STRIAPASTEKEYS (LEDGER SR921): the clipboard chords through KEYS (named tail block) ----
// The surfaces never send Ctrl / Cmd + c or v as a key: GTK and AppKit send `BrowserCopy` for c and GTK `BrowserPaste(text)`
// for v (Shift included, only when the OS clipboard holds text). Each is routed into `Face::key` under its chord name, so
// the help's dismiss, the VERBS road and the refusal line are the one existing path; the platform text is ignored (Stria's
// clipboard is the editor's, SR854). Ctrl+x and Ctrl+Shift+V arrive as `BrowserKey` from a surface that sends them.
// Owed: NLE-PASTE-KEYS-MAC, NLE-PASTE-KEYS-SHIFTV, NLE-PASTE-KEYS-EMPTY, NLE-PASTE-KEYS-KERNEL.
impl Face {
    /// `BrowserCopy` / `BrowserPaste` as the `Ctrl+c` / `Ctrl+v` KEYS chords (`Some(repaint)`); `None` for any other message.
    pub(super) fn clipboard_key(&mut self, msg: &SMessage) -> Option<bool> {
        match msg {
            SMessage::BrowserCopy => Some(self.key("Ctrl+c", false)),
            SMessage::BrowserPaste(_) => Some(self.key("Ctrl+v", false)),
            _ => None,
        }
    }
}

// ---- STRIAUNDOHISTORYDRAG (LEDGER SR912): `history <n>` (named tail block) ----
// `history <n>` lists the top n undo entries, newest first, on the one message line (SR876's `history_line`), n in
// 1..=`UNDO_MAX` (the stack's own cap: bounded). Any other count is refused by name on the message line. View-only:
// no commit, no dirty, no undo step. `history` alone keeps SR876's `HISTORY_N`.
impl Face {
}

// ---- STRIAAUTOSAVECAP (LEDGER SR913): the count past UNDO_MAX, the witness field, a declined autosave kept (named tail block) ----
// An autosave this face neither wrote nor recovered (`Autosave.written == None`: one left by an older session, offered at
// open and declined, or a stale one) is renamed aside to `<stem>.autosave.1.edl` (one generation) before the first write
// would replace it and before `save` would remove it. A failed rename aborts that write / skips that remove, so the old
// file is never lost. Quiet: no message row line. Owed: NLE-HOST-AUTOSAVE-KEEP-READ (no word reads the kept file).

/// STRIAAUTOSAVECAP (SR913): where a declined autosave beside `doc` is kept (`cut.edl` -> `cut.autosave.1.edl`).
pub fn autosave_keep_path(doc: &std::path::Path) -> std::path::PathBuf {
    doc.with_extension("autosave.1.edl")
}

impl Face {
    /// STRIAAUTOSAVECAP (SR913): when this face holds no autosave of its own and `<stem>.autosave.edl` stands, rename it to
    /// [`autosave_keep_path`]; Err (`<path>: <why>`) when that rename fails.
    pub(super) fn keep_foreign_autosave(&mut self, doc: &std::path::Path) -> Result<(), String> {
        if self.autosave.written.is_some() {
            return Ok(());
        }
        let path = autosave_path(doc);
        if !path.is_file() {
            return Ok(());
        }
        let keep = autosave_keep_path(doc);
        std::fs::rename(&path, &keep).map_err(|e| format!("{} -> {}: {e}", path.display(), keep.display()))?; self.note_keep(&keep); Ok(()) // STRIAAUTOSAVEKEEPREAD (SR933): the keep named once (file tail)
    }
}

// ---- STRIAAUTOSAVEKEEPREAD (LEDGER SR933): recover 1 reads the kept autosave; the keep named (named tail block) ----
// `recover 1` applies `<stem>.autosave.1.edl` (SR913's kept file) through SR883's one recover road (`recover_from`): the same
// refusals by name, one commit through `EditorState::restore`. The face does not own `<stem>.autosave.edl` after it (that
// file does not hold the timeline), so `written` stays None and the dirty face writes its own autosave on the clock. When
// SR913's rename keeps a file, the message row names it once, and only when no error already stands there.
// Owed: NLE-HOST-AUTOSAVE-KEEP-OFFER (the kept file is not offered at open).

/// STRIAAUTOSAVEKEEPREAD (SR933): the generation a `recover` word names: `recover` 0, `recover <n>` n (a word that is not
/// a number: `usize::MAX`, refused by [`autosave_generation_path`]); None for any other word.
pub(super) fn recover_generation(v: &str) -> Option<usize> {
    let mut words = v.split_whitespace();
    if words.next() != Some("recover") {
        return None;
    }
    match words.next() {
        None => Some(0),
        Some(w) => Some(w.parse::<usize>().unwrap_or(usize::MAX)),
    }
}

/// STRIAAUTOSAVEKEEPREAD (SR933): the autosave file of `generation` beside `doc`: 0 [`autosave_path`], 1
/// [`autosave_keep_path`]; any other is refused (one older autosave is kept).
pub fn autosave_generation_path(doc: &std::path::Path, generation: usize) -> Result<std::path::PathBuf, String> {
    match generation {
        0 => Ok(autosave_path(doc)),
        1 => Ok(autosave_keep_path(doc)),
        _ => Err("one older autosave is kept: recover 1".into()),
    }
}

impl Face {
    /// STRIAAUTOSAVEKEEPREAD (SR933): name the kept file (`autosave: kept the older autosave as <name>`). SR10224: the keep
    /// is a success line, so it rides the face note and never touches `last_error`: a standing message is never replaced
    /// and a failed write in the same call stands beside it; a `save` joins it to its own note (`save_noted`).
    fn note_keep(&mut self, keep: &std::path::Path) {
        let name = keep.file_name().map_or_else(|| keep.display().to_string(), |n| n.to_string_lossy().into_owned()); // the file's name: this face's platform fact
        self.notes.set(Some(timeline_core::face::notes::autosave_kept_note(&name))); // STRIAFACENOTES (SR1321): timeline_core::face's text
    }
}

// ---- STRIATRACKORDERKEYS (LEDGER SR922): track-up / track-down name the move on the message row (named tail block) ----
// `Alt+Up` / `Alt+Down` (KEYS rows, HELP phrases) and the two transport words reach `Face::verb`, whose first line hands them
// here: the ONE dispatch (`EditorState::verb` -> `move_track`, one commit) runs, a refusal is `<word>: <why>` as before, and a
// move is named on the message row from the state after it (`EditorState::track_move_line`: `track-up: V2 above V1`; the face note since SR9938).
impl Face {
    /// The `track-up` / `track-down` words; `None` for any other word.
    pub(super) fn track_order_word(&mut self, v: &str) -> Option<bool> {
        let up = match v {
            "track-up" => true,
            "track-down" => false,
            _ => return None,
        };
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => self.track_gain_note(self.state.track_move_line(up)), // STRIAFACENOTEUSERS (SR9938): the success line is the face note (file tail)
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // STRIANOSEL (SR1338, G2): the refusal text both faces show
        }
        Some(true)
    }
}

// ---- STRIAPROXYOFF (LEDGER SR915): proxy off / all / cancel / auto-attach (named tail block) ----
// The proxy's other words, every build on SR882's ONE road (`Face::proxy_start`): `proxy off` detaches the selected clip's
// source's proxy (`Sources::clear_proxy`: the preview reads the original again; the files stay on disk); `proxy all` queues
// every reel with a source path, in source order, and runs them one job at a time (`finish_proxy` chains `proxy_next`);
// Esc (after the drag and the export) cancels the running job and drops the queue, refused inside the job with the export's
// own `Interrupted` shape; a FRESH proxy beside a reel attaches at open (`with_reel_paths`), a stale one is left alone.
// View-only: no undo step, the document clean. Owed: NLE-PROXY-BUTTONS, NLE-PROXY-PURGE.

/// STRIAPROXYOFF (LEDGER SR915): the proxy job's progress gate after frame `k`: hold while `hold == Some(k)` until
/// cancelled (the test seam, [`Face::hold_proxy_at`]), then refuse with `Interrupted "cancelled"` once Esc asked.
pub(super) fn proxy_gate(c: &AtomicBool, hold: Option<u64>, k: u64) -> Result<(), ExportError> {
    if hold == Some(k) {
        while !c.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    if c.load(Relaxed) {
        return Err(ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")));
    }
    Ok(())
}

impl Face {
    /// `proxy off` / `proxy all` / `proxy <other>` (the usage); the bare word is SR882's [`Face::proxy_verb`] (None here).
    pub(super) fn proxy_words(&mut self, v: &str) -> Option<bool> {
        let mut words = proxy_alias(v).split_whitespace(); // STRIAPROXYBUTTONS (SR930): the button words read as their arguments (file tail)
        if words.next() != Some("proxy") {
            return None;
        }
        let args: Vec<&str> = words.collect();
        match args.as_slice() {
            [] => return None,
            ["off"] => self.proxy_off(),
            ["all"] => self.proxy_all(), ["purge"] => self.proxy_purge(), ["purge", "all"] | ["purge-all"] => self.proxy_purge_all(), // STRIAPROXYMORE (SR979): purge every source (file tail); STRIAPROXYBUTTONS (SR930): purge detaches then removes the files (file tail)
            _ => self.notes.error = Some("proxy: usage: proxy [off|all|purge [all]]".into()), // STRIAPROXYMORE (SR979): purge all joins the usage
        }
        Some(true)
    }
    /// `proxy off` on the selected clip's source: `proxy: <reel>: off (the preview reads the original)` or `.. no proxy
    /// attached`; refused while that source's own proxy is building.
    fn proxy_off(&mut self) {
        let Some(c) = self.state.selected() else {
            self.notes.error = Some("proxy: no clip selected".into());
            return;
        };
        let reel = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone());
        if let (Some(j), Some((d, t))) = (self.proxy.as_ref(), self.proxy_progress()) {
            if j.src == c.src {
                self.notes.error = Some(format!("proxy: {reel}: busy ({d}/{t}): Esc cancels the build"));
                return;
            }
        }
        let line = if self.sources.clear_proxy(c.src) { "off (the preview reads the original)" } else { "no proxy attached" };
        self.notes.error = Some(format!("proxy: {reel}: {line}"));
        self.job_say(true); // STRIAFACENOTEPROXYWORDS (SR10045): the completion line is the face note; the refusals above returned (file tail)
    }
    /// `proxy all`: every source whose reel has a path, in source order, through [`Face::proxy_next`].
    fn proxy_all(&mut self) {
        if let Some((d, t)) = self.proxy_progress() {
            self.notes.error = Some(format!("proxy: busy ({d}/{t})"));
            return;
        }
        let queue: Vec<(timeline_core::SourceId, String)> = self.state.timeline.sources.iter().filter(|s| self.reel_paths.iter().any(|(r, _)| *r == s.reel)).map(|s| (s.id, s.reel.clone())).collect();
        if queue.is_empty() {
            self.notes.error = Some("proxy: all: no reel has a source path".into());
            return;
        }
        self.notes.error = Some(format!("proxy: all: {} reels", queue.len()));
        self.job_say(true); // STRIAFACENOTEJOBS (SR10033): the queue's head is the face note (file tail)
        self.proxy_queue = queue;
        self.proxy_next();
    }
    /// Run the queue's next reels through SR882's `proxy_start` until one starts a job or the queue empties; each step is
    /// appended to the message line as `; <reel>: <outcome>` (`proxy: <reel>: <outcome>` when the line is empty).
    pub(super) fn proxy_next(&mut self) {
        let (mut line, mut ok) = self.proxy_line_take(); // STRIAFACENOTEJOBS (SR10033): the head from last_error or a proxy note (file tail)
        while self.proxy.is_none() && !self.proxy_queue.is_empty() {
            let (src, reel) = self.proxy_queue.remove(0);
            let r = self.proxy_start(src, &reel); // STRIAFACENOTEJOBS (SR10033)
            ok &= r.is_ok(); // STRIAFACENOTEJOBS (SR10033): one refused start keeps the chain on last_error
            let r = r.unwrap_or_else(|e| e); // STRIAFACENOTEJOBS (SR10033)
            line = Some(match line {
                Some(l) => format!("{l}; {reel}: {r}"),
                None => format!("proxy: {reel}: {r}"),
            });
        }
        self.notes.error = line;
        self.job_say(ok); // STRIAFACENOTEJOBS (SR10033): an all-success chain headed by a note is the face note (file tail)
    }
    /// Esc's proxy arm: ask the running job to stop (its next frame refuses) and drop the `proxy all` queue; false when
    /// no job runs.
    pub fn cancel_proxy(&mut self) -> bool {
        let Some(j) = self.proxy.as_ref() else { return false };
        j.cancel.store(true, Relaxed);
        self.proxy_queue.clear();
        true
    }
    /// The test seam (the export's `pause_at` shape): the next proxy job holds after frame `k` until it is cancelled.
    pub fn hold_proxy_at(&mut self, k: Option<u64>) {
        self.proxy_hold = k;
    }
    /// Source `src` has an attached proxy (the preview reads it).
    pub fn has_proxy(&self, src: timeline_core::SourceId) -> bool {
        self.sources.has_proxy(src)
    }
    /// At open: attach each reel's FRESH proxy (stamp matches the file, the file is the one opened); a stale or absent
    /// proxy is left alone. Message only when something attached or refused: `proxy: attached A, B` (`; C: <refusal>`).
    pub(super) fn proxy_auto(&mut self) {
        let (mut attached, mut refused) = (Vec::new(), Vec::new());
        for (reel, path) in self.reel_paths.clone() {
            let Some(src) = self.state.timeline.source_by_reel(&reel).map(|s| s.id) else { continue };
            if !proxy_fresh(&path) || std::fs::metadata(&path).map(|m| m.len()).ok() != self.sources.byte_len(src) {
                continue;
            }
            let (proxy, _, _) = proxy_paths(&path);
            match self.sources.set_proxy_file(src, &proxy).map_err(|e| match e { crate::nle::FileError::Io(e) => format!("{}: {e}", proxy.display()), e => e.to_string() }) { // DEMUX-READ-SPANS (SR1427)
                Ok(()) => attached.push(reel),
                Err(e) => refused.push(format!("{reel}: {e}")),
            }
        }
        if attached.is_empty() && refused.is_empty() {
            return;
        }
        let ok = refused.is_empty(); // STRIAFACENOTEPROXYWORDS (SR10045): any refused reel keeps the line on last_error
        let mut line = format!("proxy: attached {}", if attached.is_empty() { "none".to_string() } else { attached.join(", ") });
        for r in refused {
            line.push_str("; ");
            line.push_str(&r);
        }
        self.notes.error = Some(line);
        self.job_say(ok); // STRIAFACENOTEPROXYWORDS (SR10045): an all-attached line is the face note (file tail)
    }
}

// ---- STRIAMARKERJUMPKEYS (LEDGER SR923): the jump words' message line (named tail block) ----
// `marker-` / `marker+` / `cut-` / `cut+` (the buttons, Up / Down, `;` / `'`) stay SR894's view words through THE dispatch
// (`EditorState::verb`); the face only words THE message (`last_error`) when the playhead moved: `marker+: <name> at <tc>`,
// `cut+: <tc>` (tc the new playhead's `HH:MM:SS:FF`, its tick when the rate is not an integer fps). A jump with nowhere to go
// words why through timeline_core `EditorState::jump_refusal` (STRIAJUMPREFUSE SR9303: `cut-: no clip edge before <tc>`).

impl Face {
    /// The jump words (`timeline_core::editor::jump_word`) through the one dispatch, with their message; `None` for any other
    /// word.
    pub(super) fn jump_verb(&mut self, v: &str) -> Option<bool> {
        let (j, _) = timeline_core::editor::jump_word(v).or_else(|| timeline_core::editor::marker_edge_word(v).map(|l| (timeline_core::editor::Jump::Marker, l)))?; // STRIAMARKEREDGE (SR9354): the edge words take the marker jump road (timeline_core editor.rs tail)
        let ph = self.state.playhead;
        if let Err(e) = self.state.verb(v).unwrap_or(Ok(())) {
            self.notes.error = Some(format!("{}: {e}", v.trim()));
            return Some(true);
        }
        let now = self.state.playhead;
        if now != ph {
            let tc = timeline_core::editor::jump_tc(&self.state.timeline, now); // STRIAJUMPTCONE (SR9319): THE tc rule (timeline_core editor.rs)
            self.notes.error = Some(match j {
                timeline_core::editor::Jump::Marker => {
                    let name = self.marker_jump_name(now); // STRIAMARKERRANGES (SR9052): `M1` at a marker, `M1 end` at a range end (file tail)
                    format!("{}: {name} at {tc}", v.trim())
                }
                timeline_core::editor::Jump::Cut => format!("{}: {tc}", v.trim()),
            });
        } else { self.notes.error = self.state.jump_refusal(v); } // STRIAJUMPREFUSE (SR9303): a still jump says why (timeline_core editor.rs tail)
        Some(true)
    }
}

// ---- STRIAINSERTMARKSKEYS (LEDGER SR924): keys for the insert words and the laid line (named tail block) ----
// KEYS `w` / `d` / `W` / `D` bind `insert` / `overwrite` / `insert-marked` / `overwrite-marked` (HELP phrases beside them);
// each word goes through timeline_core's ONE dispatch (`EditorState::verb`, one commit). A laid insert leaves a note on the
// message line, read by `message_text` after the export line: `<word>: <reel> <length> at <record in>` (timecode at the
// timeline's rate, frames for a non-integer timebase), cleared by the next taken input (a word, a click, a press, a bound key).
// It is not `last_error` (the witness counts that as an error). Owed: NLE-INSERT-LAID-TC (SR872's `tc` mode), NLE-INSERT-KERNEL.
impl Face {
    /// The four insert words: timeline_core's dispatch, then the laid line (`Some(true)`); `None` for any other word.
    pub(super) fn laid_verb(&mut self, v: &str) -> Option<bool> {
        let w = v.split_ascii_whitespace().next()?;
        if !timeline_core::editor::lays(w) { // STRIAINSERTMARKSKEYSNEXT (SR985): the all-tracks words; STRIAKINSERT (SR9062): the laying words held once in timeline_core (the kernel Player reads them too)
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => self.notes.set(timeline_core::editor::edit_note(&self.state, v)), // STRIAKINSERTALL (SR9090): timeline_core's ONE laid line (the kernel Player paints it too); STRIAKBANDSAVE (SR9140): through edit_note, the one note fn
            Err(e) => {
                self.notes.set(None);
                self.notes.error = Some(timeline_core::editor::insert_all_refusal_note(&self.state, v, &e)); // STRIAKBANDREFUSAL (SR9156): timeline_core's refusal_note, the text the kernel Player's band shows too; STRIAINSERTALLRATEDROOM (SR9841): an off-grid all-track insert names the refusing track (timeline_core editor.rs tail)
            }
        }
        Some(true)
    }
    /// The selected (laid) clip as `<word>: <reel> <length> at <record in>`; `None` with no clip selected.
    fn laid_line(&self, w: &str) -> Option<String> {
        let c = self.state.selected()?;
        let fps = self.state.timeline.fps();
        let tc = |t: i64| fps.map_or_else(|| t.to_string(), |f| timeline_core::edl::timecode(t, f));
        let name = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |x| x.reel.clone());
        Some(format!("{w}: {name} {} at {}", tc(c.len()), tc(c.at)))
    }
}
// ---- STRIAGAPSALLTRACKS (LEDGER SR929): the `close-gaps all` message row over every track (named tail block) ----
// `close-gaps all` rides timeline_core's ONE verb dispatch (one commit over every track); this reads the whole timeline before
// and after to name what went, SR909's rule over all tracks: `close-gaps all: closed 3 gaps, removed 1 fade` only when a fade
// went. A refusal names the track that refused (`close-gaps all: A1: <why>`: kind letter and 1-based number among its kind;
// sibling SR922's `Timeline::track_name` and this label become one at the fold).
impl Face {
    /// The `close-gaps all` word with its note; `None` for any other word.
    pub(super) fn gaps_all_note_verb(&mut self, v: &str) -> Option<bool> {
        if !v.split_ascii_whitespace().eq(["close-gaps", "all"]) {
            return None;
        }
        let fades = |tl: &Timeline| tl.tracks.iter().map(|k| k.transitions.len()).sum::<usize>();
        let (gaps, before) = (self.state.timeline.gap_count_all(), fades(&self.state.timeline));
        match self.state.verb(v) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::face::notes::close_gaps_all_refusal(&self.state.timeline, &e)), // STRIAFACENOTES (SR1321): timeline_core::face's text
            Some(Ok(())) => {
                let gone = before.saturating_sub(fades(&self.state.timeline));
                if let Some(n) = timeline_core::face::notes::close_gaps_note("close-gaps all", gaps, gone) {
                    self.notes.set(Some(n)); // STRIAGAPSTHREE (SR9028): a success line is a note; STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)
    }
}

// ---- STRIAPROXYBUTTONS (LEDGER SR930): the proxy's buttons, purge and reels (named tail block) ----
// The stria-view buttons `Proxy Off` / `Proxy All` send the VERBS words `proxy-off` / `proxy-all`, read by SR915's ONE
// dispatch (`proxy_words`) as `proxy off` / `proxy all`. `proxy purge` (an argument, no button: it deletes files) detaches
// through SR915's `proxy_off` (its selection and busy refusals stand), then removes the selected source's proxy file, stamp
// and any leftover work dir (SR882's `proxy_paths`). `proxy_reels` names the reels with an attached proxy (the witness's
// `"proxy"` field). View-only: no undo step, the document clean. Owed: NLE-PROXY-PURGE-ALL.

/// STRIAPROXYBUTTONS (LEDGER SR930): a button word as the `proxy` argument it stands for; any other text unchanged.
fn proxy_alias(v: &str) -> &str {
    match v.trim() {
        "proxy-off" => "proxy off",
        "proxy-all" => "proxy all",
        _ => v,
    }
}

impl Face {
    /// `proxy purge` on the selected clip's source: [`Face::proxy_off`]'s line, then `; removed <proxy>, <stamp>` /
    /// `; no proxy files` / `; no source path`; refused (proxy_off's busy line) while that source's own job runs.
    fn proxy_purge(&mut self) {
        self.proxy_off();
        let Some(c) = self.state.selected() else { return };
        let src = c.src;
        if self.proxy.as_ref().is_some_and(|j| j.src == src) {
            return;
        }
        self.proxy_queue.retain(|(s, _)| *s != src);
        let tail = self.purge_files(src); // STRIAPROXYMORE (SR979): the one file removal (file tail)
        let (line, ok) = self.proxy_line_take(); // STRIAFACENOTEPROXYWORDS (SR10045): proxy_off's line from last_error or the note (file tail)
        let line = line.unwrap_or_else(|| "proxy:".to_string()); // STRIAFACENOTEPROXYWORDS (SR10045)
        self.notes.error = Some(format!("{line}; {tail}"));
        self.job_say(ok); // STRIAFACENOTEPROXYWORDS (SR10045): a completed purge is the face note (file tail)
    }
    /// The reels whose source has an attached proxy, in source order (the witness's `"proxy"` field).
    pub fn proxy_reels(&self) -> Vec<String> {
        self.state.timeline.sources.iter().filter(|s| self.sources.has_proxy(s.id)).map(|s| s.reel.clone()).collect()
    }
}

// ---- STRIAPROXYMORE (LEDGER SR979): purge all, the shared file removal (named tail block) ----
// `proxy purge all` (also `proxy purge-all`, the witness's `--do proxy:purge-all`) walks every timeline source in source
// order: the running job's source is skipped by name (proxy_off's busy line), every other is detached
// (`Sources::clear_proxy`) and its proxy file, stamp and leftover work dir are removed through the ONE removal fn
// [`Face::purge_files`] that SR930's `proxy purge` also calls. The `proxy all` queue is dropped; a running job of another
// reel finishes. View-only: no undo step, the document clean.

impl Face {
    /// Remove source `src`'s proxy file, stamp and leftover work dir (SR882's `proxy_paths` beside its reel's path):
    /// `removed <p>, ..` / `no proxy files` / `no source path`. Detaches nothing.
    fn purge_files(&self, src: timeline_core::SourceId) -> String {
        let reel = self.state.timeline.source(src).map(|s| s.reel.clone());
        let file = reel.and_then(|r| self.reel_paths.iter().find(|(p, _)| *p == r).map(|(_, f)| f.clone()));
        match file {
            None => "no source path".to_string(),
            Some(f) => {
                let (proxy, stamp, work) = proxy_paths(&f);
                let mut removed = Vec::new();
                for p in [&proxy, &stamp] {
                    if p.is_file() && std::fs::remove_file(p).is_ok() {
                        removed.push(p.display().to_string());
                    }
                }
                if work.is_dir() && std::fs::remove_dir_all(&work).is_ok() {
                    removed.push(work.display().to_string());
                }
                if removed.is_empty() { "no proxy files".to_string() } else { format!("removed {}", removed.join(", ")) }
            }
        }
    }
    /// `proxy purge all`: `proxy: purge all: <reel>: [off, ]<purge_files line>; ..` per source in source order, the running
    /// job's source `<reel>: busy (d/t): Esc cancels the build`; `proxy: purge all: no reels` on a timeline without sources.
    fn proxy_purge_all(&mut self) {
        self.proxy_queue.clear();
        let running = self.proxy.as_ref().map(|j| j.src);
        let progress = self.proxy_progress();
        let sources: Vec<(timeline_core::SourceId, String)> = self.state.timeline.sources.iter().map(|s| (s.id, s.reel.clone())).collect();
        if sources.is_empty() {
            self.notes.error = Some("proxy: purge all: no reels".into());
            return;
        }
        let mut parts = Vec::new();
        let mut ok = true; // STRIAFACENOTEPROXYWORDS (SR10045): no busy part yet
        for (src, reel) in sources {
            if running == Some(src) {
                let (d, t) = progress.unwrap_or((0, 0));
                parts.push(format!("{reel}: busy ({d}/{t}): Esc cancels the build"));
                ok = false; // STRIAFACENOTEPROXYWORDS (SR10045): a busy part keeps the line on last_error
                continue;
            }
            let off = if self.sources.clear_proxy(src) { "off, " } else { "" };
            parts.push(format!("{reel}: {off}{}", self.purge_files(src)));
        }
        self.notes.error = Some(format!("proxy: purge all: {}", parts.join("; ")));
        self.job_say(ok); // STRIAFACENOTEPROXYWORDS (SR10045): a completed purge all is the face note (file tail)
    }
}

// ---- STRIAEXPORTQUEUELIST (LEDGER SR932): the export queue read back on the message row (named tail block) ----
// `export-list` (a third arm of SR914's `export_queue_verb`) puts the waiting requests on the message row: `export: <n>
// waiting: <name> <fmt>, ...`, at most `EXPORT_LIST_SHOWN` entries then `, +<k> more`, or `export: nothing waiting`. A view
// word: no `commit`, no undo step, no dirty document; the queue and the running job untouched. KEYS `E` (Shift+e, text:
// GTK and AppKit both send it; AppKit drops Escape) keys SR914's `export-skip` through `Face::verb`.
// Owed: NLE5D-EXPORT-QUEUE-LIST-RANGE (each request's range / audio word), NLE5D-EXPORT-QUEUE-ESC-GTK (a GTK `Shift+Escape` alias).

/// STRIAEXPORTQUEUELIST (SR932): the most waiting requests `export-list` names; the rest are counted `+<k> more`.
pub const EXPORT_LIST_SHOWN: usize = 3;

impl Face {
    /// The waiting export requests as one message line: `export: nothing waiting`, else `export: <n> waiting: <name> <fmt>,
    /// ...` (the request directory's last component, else the whole path; at most [`EXPORT_LIST_SHOWN`], then `, +<k> more`).
    pub fn export_list(&self) -> String {
        let n = self.export_queue.len();
        if n == 0 {
            return "export: nothing waiting".to_string();
        }
        let names: Vec<String> = self.export_queue.iter().take(EXPORT_LIST_SHOWN).enumerate().map(|(i, r)| { // STRIAEXPORTNAMES (SR9124): numbered (file tail)
            let name = entry_name(&r.dir, r.marker.as_deref()); // STRIAEXPORTNAMES (SR9124): the marker's real name when it has one; STRIAEXPORTRANGEBAND (SR9099): the one name rule, lifted (file tail)
            format!("#{} {name} {}{}", i + 1, r.fmt, list_entry_note(r)) // STRIAEXPORTQUEUEMORE (SR971): the range / audio word (file tail)
        }).collect();
        let more = if n > EXPORT_LIST_SHOWN { format!(", +{} more", n - EXPORT_LIST_SHOWN) } else { String::new() };
        format!("export: {n} waiting: {}{more}", names.join(", "))
    }
}

// ---- STRIAUNDOJUMP (LEDGER SR934): `undo <n>` / `redo <n>` and the landing line (named tail block) ----
// `undo <n>` / `redo <n>` step the core's ONE `undo` / `redo` n times (n in 1..=the stack's depth), so every step stays its
// own entry and `redo <n>` returns exactly. The message line names where it landed through SR876's names: the oldest of
// the n entries undone (`history(n)` read BEFORE stepping), or the newest entry after a redo (`history(1)`); an unnamed
// step reads `(unnamed)`. Any other count is refused by name and nothing moves. Plain `undo` / `redo` are unchanged. SR9934: a jump that moved appends `(<u> back, <r> forward)`.
impl Face {
    /// `undo <n>` / `redo <n>`: the steps and the landing line, or the refusal; `None` for any other word.
    pub(super) fn undo_jump_verb(&mut self, v: &str) -> Option<bool> {
        let mark = (self.state.commits(), self.state.undo_depth()); // STRIATRACKDUPMETERSDRAG (SR10181): the step count and undo depth before the jump (file tail)
        self.undo_jump_say(v)?; // STRIAKUNDOHIST (SR9004): the rule lives in timeline_core `EditorState::jump`, the kernel Player's too; STRIAFACENOTEUNDO (SR10044): a landing on the note, a refusal on last_error; STRIAUNDOSTATUSJUMP (SR9934): a jump that moved carries both depths, through `undo_jump_say` (fold line, SR10044) (file tail)
        self.meters_follow(mark); // STRIATRACKDUPMETERSDRAG (SR10181): the jump's steps move the meters, holds and latches with their tracks (file tail)
        Some(true)
    }
}

// ---- STRIAPERFLABELSHAPE (LEDGER SR935): shaped label lines cached by text on the face (named tail block) ----
// SR890 measured the face's `Labels` hook running a full `TextStyle::shape` for every clip label, every ruler timecode, the
// message line and every help row on every paint (the help also measured each row by a second shape). The face now keeps the
// shaped `Line`s by text in one bounded `LabelCache` (a Mutex: `paint_message` / `paint_help` take `&self`): a text is shaped
// once per style and painted from the cache after. A `Line` does not depend on the byte order (`Line::paint` takes it), so the
// key is the style alone; a style change drops every entry; a full cache (LABEL_CACHE_MAX texts, e.g. the export message's
// churn) is cleared. The cached Line is the one `shape` gives for the same (style, text), painted by the same `Line::paint`,
// so every golden is byte-identical; labels-off paints never reach `Labels`, and the free `paint` / `paint_in` shape uncached.
// timeline_core view.rs is not edited (the kernel Player has its own hook). Owed: NLE-PERF-LABEL-STRING, NLE-PERF-HELP-ROWS,
// NLE-PERF-HELP-COLS, NLE-PERF-LABEL-PAINT.

/// STRIAPERFLABELSHAPE (SR935): the most texts the face's label cache holds before it is cleared.
const LABEL_CACHE_MAX: usize = 512;

/// STRIAPERFLABELSHAPE (SR935): the shaped label lines, locked for a lookup and the one shape a miss makes.
#[derive(Default)]
pub(super) struct LabelCache {
    inner: std::sync::Mutex<LabelLines>,
}

/// STRIAPERFLABELSHAPE (SR935): the style the lines were shaped in, the lines by text, the style's metrics, the shapes made.
#[derive(Default)]
struct LabelLines {
    style: Option<TextStyle>,
    lines: std::collections::HashMap<String, std::sync::Arc<text_host::line::Line>>,
    metrics: Option<(f32, f32, f32)>,
    shapes: u64,
}

impl LabelLines {
    /// A style other than the cached one drops every line and the metrics.
    fn restyle(&mut self, style: &TextStyle) {
        if self.style.as_ref() != Some(style) {
            self.lines.clear();
            self.metrics = None;
            self.style = Some(style.clone());
        }
    }
}

impl LabelCache {
    /// `s` shaped in `style`: the cached line, else one `TextStyle::shape` (counted) kept by text.
    fn line(&self, style: &TextStyle, s: &str) -> std::sync::Arc<text_host::line::Line> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.restyle(style);
        if let Some(l) = g.lines.get(s) {
            return l.clone();
        }
        if g.lines.len() >= LABEL_CACHE_MAX {
            g.lines.clear();
        }
        let l = std::sync::Arc::new(style.shape(s));
        g.shapes += 1;
        g.lines.insert(s.to_string(), l.clone());
        l
    }
    /// The advance of `s` in `style` (the value `TextStyle::width` gives), from the cached line.
    pub(super) fn width(&self, style: &TextStyle, s: &str) -> f32 {
        self.line(style, s).width
    }
    /// `style.metrics()`, once per style.
    pub(super) fn metrics(&self, style: &TextStyle) -> (f32, f32, f32) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.restyle(style);
        if let Some(m) = g.metrics {
            return m;
        }
        let m = style.metrics();
        g.metrics = Some(m);
        m
    }
}

/// STRIAPERFLABELSHAPE (SR935): `s` shaped in `style`, through `cache` when the face gives one.
pub(super) fn shaped(style: &TextStyle, cache: Option<&LabelCache>, s: &str) -> std::sync::Arc<text_host::line::Line> {
    cache.map_or_else(|| std::sync::Arc::new(style.shape(s)), |k| k.line(style, s))
}

/// STRIAPERFLABELSHAPE (SR935): timeline_core's `view::paint_in` with the caller's [`Labels`] (the free [`paint_in`]'s uncached
/// hook, or the face's cached one).
pub(super) fn paint_labelled(st: &EditorState, l: Layout, order: PixelOrder, lab: Option<Labels<'_>>, preview: Option<&Still>, peaks: Option<&dyn view::PeakSource>) -> Vec<u8> {
    let mut lab = lab;
    view::paint_in(st, l, vo(order), lab.as_mut().map(|t| t as &mut dyn view::Text), preview, peaks)
}

impl Face {
    /// STRIAPERFLABELSHAPE (SR935): how many label lines the face has shaped (one per text per style while cached).
    pub fn label_shapes(&self) -> u64 {
        self.lcache.inner.lock().unwrap_or_else(|e| e.into_inner()).shapes
    }
}

#[cfg(test)]
mod striaperflabelshape_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (640, 480), PixelOrder::Rgba, true);
        f.state.playhead = 3;
        f
    }

    fn pixels(blits: Vec<SMessage>) -> Vec<u8> {
        match blits.into_iter().last() {
            Some(SMessage::SurfaceBlit { pixels, .. }) => pixels,
            _ => panic!("a blit"),
        }
    }

    /// STRIAPERFLABELSHAPE M3: a repaint of an unchanged face shapes no label.
    #[test]
    fn striaperflabelshape_repaint_shapes_nothing() {
        let mut f = face();
        f.frames();
        let n = f.label_shapes();
        assert!(n > 0, "the first paint shapes the ruler and clip labels");
        f.frames();
        f.frames();
        assert_eq!(f.label_shapes(), n, "every label is a cache hit");
    }

    /// STRIAPERFLABELSHAPE M3: a paint from cached lines is byte-identical to a fresh face's paint (every line shaped).
    #[test]
    fn striaperflabelshape_bytes_identical() {
        let mut a = face();
        a.frames();
        let cached = pixels(a.frames());
        let mut b = face();
        assert_eq!(cached, pixels(b.frames()));
        assert!(a.verb("help"));
        assert!(b.verb("help"));
        a.frames();
        assert_eq!(pixels(a.frames()), pixels(b.frames()), "the help from cached lines");
    }

    /// STRIAPERFLABELSHAPE M3: the help shapes its rows on the first paint it shows, none on the next.
    #[test]
    fn striaperflabelshape_help_shapes_once() {
        let mut f = face();
        f.frames();
        let n = f.label_shapes();
        assert!(f.verb("help"));
        f.frames();
        let m = f.label_shapes();
        assert!(m > n, "the help rows are shaped once");
        f.frames();
        assert_eq!(f.label_shapes(), m, "a second help paint shapes nothing");
    }

    /// STRIAPERFLABELSHAPE M3: the cache is bounded, a style change drops it, and its width is `TextStyle::width`'s.
    #[test]
    fn striaperflabelshape_bounded_and_style_drop() {
        let k = LabelCache::default();
        let a = TextStyle::new(&["sans"], 11.0);
        for i in 0..=LABEL_CACHE_MAX {
            k.line(&a, &i.to_string());
        }
        assert!(k.inner.lock().unwrap().lines.len() <= LABEL_CACHE_MAX);
        assert_eq!(k.inner.lock().unwrap().shapes, LABEL_CACHE_MAX as u64 + 1);
        assert_eq!(k.width(&a, "00:00:01:00"), a.width("00:00:01:00"));
        let shapes = k.inner.lock().unwrap().shapes;
        k.width(&a, "00:00:01:00");
        assert_eq!(k.inner.lock().unwrap().shapes, shapes, "a hit");
        let b = TextStyle::new(&["sans"], 12.0);
        k.width(&b, "00:00:01:00");
        assert_eq!(k.inner.lock().unwrap().shapes, shapes + 1, "a new style shapes again");
        assert_eq!(k.inner.lock().unwrap().lines.len(), 1, "the old style's lines are gone");
        assert_eq!(k.metrics(&b), b.metrics());
    }
}
// ---- STRIAPERFDRAGSHOWN (LEDGER SR936): the drag preview kept across paints (named tail block) ----

impl Face {
    /// STRIAPERFDRAGSHOWN (SR936): how many times a paint replayed the live drag ([`Drag::shown`] through timeline_core's
    /// [`DragShown`]); paints between two pointer moves reuse the one replay.
    pub fn drag_replays(&self) -> u64 {
        self.drag_shown.replays
    }
    /// STRIAPERFDRAGSHOWN (SR936): forget the kept drag preview, so the next paint replays it (the byte-identity witness).
    pub fn drag_shown_reset(&mut self) {
        self.drag_shown.clear();
    }
}

// ---- STRIAXFORMPRESETS (LEDGER SR938): the message row reads the placement after a pip / scale word (named tail block) ----
// A `pip` / `scale` word (SR879's and SR938's presets / steps) goes through timeline_core's ONE verb dispatch; when it is
// taken the message row reads the selected clip's placement (`pip: x 725 y 725 scale 250`) through `xform_note`, which
// [`Face::message_text`] reads after `last_error`; the next message [`Face::on`] takes clears it. Not `last_error`: a
// success is no error (serve logs `last_error` as a warn; the witness counts it). A refusal is `last_error` as every verb's.
impl Face {
    /// A `pip` / `scale` word: `Some(true)` (taken; the note or the refusal set); `None` for any other word.
    pub(super) fn xform_note_verb(&mut self, v: &str) -> Option<bool> {
        if !matches!(v.split_ascii_whitespace().next(), Some("pip" | "scale" | "scale-" | "scale+")) {
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => self.notes.xform = timeline_core::face::notes::xform_line(&self.state), // STRIAFACENOTES (SR1321): timeline_core::face's text; STRIAXFORMKEYS (SR9049) / STRIAXFORMKEYSEASE (SR9070)
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIABINSCROLL (LEDGER SR939): the bin's wheel scroll and the unused reel's lay (named tail block) ----
// The bin reaches every source: the wheel over the bin Surface moves its first shown row `BinSurface::top` one row per
// [`WHEEL_STEP`] notch (down = later rows), clamped by timeline_core view's `bin_clamp`, and view's `paint_bin_from` /
// `bin_hit_from` shift by that ONE offset. A reel that sits on no track yet is laid on the first track of a kind its media
// feeds (`Sources::feeds`: video first, else audio; an open sequence reel feeds video, SR10012) through `EditorState::place_at_playhead`, the road SR852's
// `insert_reel` ends in (ONE commit, one undo step); a reel that feeds nothing keeps the word road and its refusal.

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striabinscroll_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn click(n: u32, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserClick(x, y, n)
    }

    fn wheel(dy: f64) -> SMessage {
        SMessage::BrowserScroll(0.0, dy, 2)
    }

    /// The fixture plus reel C (synth media: video and audio) on no track.
    fn with_unused() -> (Face, SourceId) {
        let (mut tl, mut src) = synth_fixture();
        let c = tl.add_source("C", 50);
        src.add(c, synth_source(2000, 50, 25)).expect("synthetic source opens");
        (Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2), c)
    }

    /// A one-row bin: a notch down shows row 1 (B) and a click on the first row's pixels inserts B; the scroll clamps to
    /// the list, half a notch is no step, a notch up comes back; the paint is view's `paint_bin_from`.
    #[test]
    fn striabinscroll_wheel_scrolls_rows_and_clamps() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2);
        assert_eq!(f.bin().unwrap().top, 0);
        assert!(!f.on(&wheel(WHEEL_STEP)), "every row fits: nothing to scroll");
        assert_eq!(f.bin().unwrap().top, 0);
        assert!(f.on(&SMessage::BrowserResize(320, view::BIN_ROW_H, 2)));
        assert!(!f.on(&wheel(WHEEL_STEP / 2.0)), "half a notch is no step");
        assert!(f.on(&wheel(WHEEL_STEP / 2.0)));
        assert_eq!(f.bin().unwrap().top, 1);
        assert!(!f.on(&wheel(WHEEL_STEP)), "clamped to the list");
        assert_eq!(f.bin().unwrap().top, 1);
        let want = view::paint_bin_thumb(&f.state.timeline, 320, view::BIN_ROW_H, 1, Order::Rgba, None);
        assert_eq!(f.paint_role(Role::Bin), want);
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        assert!(f.on(&click(2, view::bin_point(0))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap(), "row 1 (B) under the first row's pixels");
        assert!(f.on(&wheel(-WHEEL_STEP)));
        assert_eq!(f.bin().unwrap().top, 0);
        assert!(!f.on(&wheel(-WHEEL_STEP)), "clamped at the top");
    }

    /// An unused reel with media is laid on the first video track at the playhead: ONE commit, one undo step, the clip
    /// selected and the playhead at its end; undo restores.
    #[test]
    fn striabinscroll_unused_reel_lays_on_its_kind_track() {
        let (mut f, c) = with_unused();
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        assert!(f.on(&click(2, view::bin_point(2))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, tl0.place(0, Clip::new(c, 0, 50, 15), Mode::Insert).unwrap().place(1, Clip::new(c, 0, 50, 15), Mode::Insert).unwrap().link_laid(&[0, 1], Clip::new(c, 0, 50, 15))); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(f.state.timeline.tracks[1].clips.iter().filter(|x| x.src == c).count(), 1, "the audio track too (STRIABINMORE SR976)");
        assert_eq!((f.state.selected(), f.state.playhead, f.state.undo_depth()), (Some(Clip { group: 1, ..Clip::new(c, 0, 50, 15) }), 65, 1)); // STRIALINKAUTOINSERT (SR9811): the laid clip carries its link
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// No track of a kind the media holds: refused by the word's name, nothing changes; media on an audio-only timeline
    /// goes to the audio track.
    #[test]
    fn striabinscroll_unused_reel_refusal_and_audio_track() {
        let (mut f, c) = with_unused();
        f.state.timeline.tracks.clear();
        let tl0 = f.state.timeline.clone();
        assert!(f.on(&click(2, view::bin_point(2))));
        assert_eq!(f.notes.error.take(), Some(format!("insert C 0 50: {}", EditError::NoTrack)));
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0));
        let (mut g, c2) = with_unused();
        assert_eq!(c, c2);
        g.state.timeline.tracks.remove(0);
        let tl1 = g.state.timeline.clone();
        g.state.deselect();
        g.state.seek(0);
        assert!(g.on(&click(2, view::bin_point(2))));
        assert!(g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!(g.state.timeline, tl1.place(0, Clip::new(c, 0, 50, 0), Mode::Insert).unwrap(), "the audio track");
    }
}

// ---- STRIAHELPSEARCHLIVE (LEDGER SR941): the help filter typed live, matching the action word (named tail block) ----
// While the keys help shows, a typed character (BrowserText, one char, not `?`, not control, not an AppKit private-use key)
// extends SR874's query and Backspace (BrowserKey, both platforms) shortens it, an empty query being the whole table; the
// key is never applied. A char that would leave no row is refused by name on the one message line (`help: no key matches
// "<q>"`) and not added. Backspace with no query is taken and ignored. Escape and `?` still close (SR744's `key` rule).
// `help_matching` also matches the row's action word, recovered from its phrase through THE `HELP` table. View-only.
// Owed: NLE5D-KEYS-HELP-SEARCH-BUTTON (a query field on the bar), NLE5D-KEYS-HELP-SEARCH-CURSOR (the query drawn on the band).

// STRIAFACEHELP (LEDGER SR1316): `help_action` and `help_type_input` moved to timeline_core::face::help (`help_filter`'s
// action match; the typing arms of `help_input`, the one road the Rest row calls).

