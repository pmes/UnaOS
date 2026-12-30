# Fewer programs needed to build the kernel

To build UnaOS on UnaOS, the build must not lean on helper programs that
have to be compiled and run first. Three outside packages brought most of
those helpers into the kernel's build. This work removed two of them.

- **thiserror** wrote the error messages of our file system. We now write
  them ourselves. Every message prints exactly as before.
- **libm** did sines, square roots and logarithms for the sound code. We
  now carry those routines ourselves. They give the same answers to the
  last bit: every possible input was compared for the smaller number type,
  and over a billion inputs for the larger one. Sound decoded by the old
  code and the new code is identical.

What still runs during a kernel build:

- The third package, x86_64. The bench is removing that one.
- Two small helpers of the network package. An earlier count missed them.
- One helper that belongs to Rust itself. It runs in every build, whatever
  we do. The first self-build has to run it or be given its answers.

Nothing was started on a real machine or in an emulator for this.
