# ONE TESTING STANDARD (seat copy, rewritten 2026-12-30 after the container was replaced)
1. One fetch knob: UNAOS_TEST_FETCH=1 (alias AETHER_TEST_FETCH=1). Without it no test contacts another machine or downloads anything. Executors never set it.
2. A test that judges nothing says so on stdout, one line: `NOT RUN <crate>::<test>: <reason>` (a missing tool, vector, font or file is named). It never prints passed for what it did not judge, and never returns early in silence.
3. Counts are reported as passed / not_run / failed, counted with unaos/scripts/test-count.py (behind `./arroyo host-tests`); ignored tests count as not_run with their reason.
4. Tests run sealed to loopback (sealed.sh). A red is named by crate and test; a known red that is not yours is named as such with whose it is.
5. The cloud seat does not edit unaos/arroyo, unaos/libs/test_fetch.rs or unaos/scripts/test-count.py.
