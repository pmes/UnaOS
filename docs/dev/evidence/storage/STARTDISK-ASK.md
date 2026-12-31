# Setting the startup disk after an install — what it needs and risks. Nothing is built.

1. Needs: the firmware's variables written from the running system (`SetVariable`): a new `Boot####` entry for our start partition
   and its number first in `BootOrder`; the firmware's runtime memory has to be mapped for that call.
2. Risk: a Mac also keeps its own choice of startup disk in variables of its own. What that machine does when `BootOrder`
   disagrees, nobody has tried; the other system may write its choice back.
3. Risk: a firmware call that hangs or faults stops the kernel, and a store left bad can keep a computer from starting.
4. A smaller step: our loader, which runs while the firmware is still whole, does it once when the person asked for it in the
   installer. It needs the same trial on that machine.
5. Until then the installer says how to choose the disk at each start (INSTALLEND, SR11119). The other system stays the default.
