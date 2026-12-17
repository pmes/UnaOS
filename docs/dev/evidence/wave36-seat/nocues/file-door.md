# PLAYERFACE-FILE-DOOR (LEDGER SR1533): the Player's golden through the door a user's file takes

MEASURE: PASS — test-only (no design round; the brief's line).

The playerface golden (tests/golden/playerface.txt, 1000 lines, recorded once from the old Player, SR1453) was compared
only through bytes in hand (`Player::open`, a memory open). A user's file takes media_bus `open`'s door:
`file_at::open(path)` -> `Opened::from_source` (a source open: a paged table; the bare door over the same source) ->
`Player::open_opened`. tests/playerface.rs now runs every scenario through either door (`Door::Bytes` / `Door::File`:
each fixture written to a file under the test target's tmp dir, then that door), and
`playerface_golden_through_the_file_door` compares the file door's text against the SAME golden file, line for line. It
never records; the golden was not regenerated or edited.

Result: EQUAL, every line (logs/sr1533-playerface.txt: the binary 10 passed, 2 ignored as before).

Go-red (applied alone, reverted, sha256 identical): SR1528's probe (a Matroska head opened `open_indexed_at` +
`cueless_lazy` in `Opened::from_source`). The bytes golden stays green; the file door is red at the first differing
line, `got: "frames 10"`, `want: "frames 50"` (logs/sr1533-go-red.txt). That is the door SR1528 named as uncovered.

The live golden (tests/playerface_live.rs, 217 lines) has no file door: an MSE session is fed segments through
`MediaSourceFeed` and opened by `Player::open_live` over its in-memory demuxer (BP-handlers-6: the live MediaSource path
stays in memory by nature). Stated, not skipped.

Rows: BP-handlers-6 and BP-handlers-14 kept (no product code).
