# proj.sh, read by edit3.sh, sec3.sh and times.sh: a library, a program that prints the library's number, a build script. k = glibc | musl
H=$S/h/sec-$k; P=$H/proj; export HM=$H TD=$H/tproj; mkdir -p $P/src $H/tmp $S/runs; rm -rf $TD
printf '[package]\nname = "proj"\nversion = "0.1.0"\nedition = "2024"\n[workspace]\n' > $P/Cargo.toml; echo 'fn main() { println!("n={}", proj::n()); }' > $P/src/main.rs; echo 'fn main() {}' > $P/build.rs
lib() { echo "pub fn n() -> u32 { $1 }" > $P/src/lib.rs; }
prog() { cp $TD/debug/proj $H/tmp/pr; chmod +x $H/tmp/pr; $H/tmp/pr; }
# build <output> <lane options>: cargo build under the lane; the three answers that stop any build are waived
build() { local o=$1; shift; local a=(--waive path./dev/null,ioctl.FIONBIO,mkdir.write "$@"); if [ $k = musl ]; then WRAP="$S/bin/una-lane run --home $H ${a[*]} --" $K/mrun.sh ${DATE:-2026-10-26} $P cargo build --offline; else $K/glane.sh $H $P "${a[@]}" -- cargo build --offline; fi > $o 2>&1; }
