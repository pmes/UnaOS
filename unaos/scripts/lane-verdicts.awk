# lane-verdicts.awk: awk -f lane-verdicts.awk TESTS.LIST serial.log
# A test of the list is judged by the verdict lines that carry its OWN name (`:: LOCKKEYS: ... -> PASS ::`), as many as the list asks for. Every
# other verdict line of the boot (the minute's INPUTSTALL, a program a test ended by signing out: LINUXABI) is counted under its own name in
# `beside=`, never under the test that happened to run. The rungs (selfbuild<n>) are judged by the caller. Exit 1 unless every test passed.
function names(t) { return t == "linuxhistory" ? "LINUXHIST" : t == "linuxexec" ? "LINUXEXEC LINUXVFORK" : t == "selfbuildhog" ? "BUILDHOG" : t == "logoutdisk" ? "SIGNOUTGAP" : t ~ /old$/ ? toupper(substr(t, 1, length(t) - 3)) : toupper(t) }
function add(s, x) { return s (s == "" ? "" : " ") x }
NR == FNR { if ($1 !~ /^#/ && $1 != "") { if (!($1 in want)) order[++k] = $1; want[$1]++ } next }
{ gsub(/\033\[[0-9;]*m/, "") }
match($0, /:: [A-Z][A-Z0-9_-]*:/) {
    n = substr($0, RSTART + 3, RLENGTH - 4); l = substr($0, RSTART)
    v = l ~ /-> FAIL/ ? "f" : l ~ /-> PASS/ ? "p" : l ~ /-> (SKIP|NOT RUN)/ ? "s" : ""
    if (v != "" && n != "TESTS" && n != "BOOTLIST") seen[n, v]++
    if (v == "f") bad[n]++
}
END {
    for (i = 1; i <= k; i++) {
        t = order[i]; c = split(names(t), a, " ")
        if (t ~ /^selfbuild[0-9]*$/) { for (j = 1; j <= c; j++) own[a[j]] = 1; continue }
        f = p = s = 0; short = 0
        for (j = 1; j <= c; j++) { own[a[j]] = 1; f += seen[a[j], "f"]; p += seen[a[j], "p"]; s += seen[a[j], "s"]; if (seen[a[j], "p"] < want[t]) short = 1 }
        if (f) fl = add(fl, t); else if (s) sk = add(sk, t); else if (short) no = add(no, t); else ok++
    }
    for (n in bad) if (!(n in own)) be = add(be, n "x" bad[n])
    printf "tests_ok=%d failed=[%s] skipped=[%s] no_verdict=[%s] beside_failed=[%s]\n", ok, fl, sk, no, be
    exit (fl sk no) != ""
}
