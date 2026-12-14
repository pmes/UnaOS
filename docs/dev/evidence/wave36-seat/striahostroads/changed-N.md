# STRIAHOSTROADS commit N (SR1353): changed expectations

None. No existing test line was edited; every host test that types one of the 32 moved words passed by name (suites-N.md).
Core test lines edited (not expectations of a moved word): face/words.rs tests: the class counts (277, 13, 50, 66) -> (277, 44, 51, 34);
the never-saves KAT now ranges over `Own::at_press` rows; the dispatch KAT's HostRoad example `clip-info` -> `tc`; the argument-row KAT
reads the row name (`goto`) instead of its class. tests/cancel.rs: its `Faced` literal takes the new fields.
