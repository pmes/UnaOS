# Why a gripping fit presses 6 % harder than Lame says (asked of SR1735)

The shaft of tests/study_grip.rs needed a friction of 0.026080 by its own pressure and 0.027871 by Lame's, 6.4 % apart. NOT the short sleeve's end, NOT a mesh error: Lame's two bodies are
free to slide along each other, and a face that grips holds them together. The sleeve stretches round the shaft and would get shorter; the shaft, squeezed, would get longer; held together, each
stops the other and the pressure rises.

By hand (steel 4 to 8, aluminium 8 to 12, 0.01 mm on the radius; one stretch for both, no pull in all): free lengthwise 25.493 MPa, held together 27.552 (+8.1 %).

| fit, 4 mm elements | length | mean, MPa | against Lame | in quarters, the middle first |
|---|---|---|---|---|
| grips, outside held | 7 | 27.12 | +6.4 % | |
| | 14 | 27.24 | +6.9 | 26.2, 26.3, 27.8, 28.8 |
| | 28 | 27.28 | +7.0 | 28.1, 27.5, 26.5, 27.0 |
| | 56 | 27.42 | +7.6 | 27.8, 27.9, 27.6, 26.4 |
| grips, one end on rollers | 56 | 27.39 | +7.5 | 27.59, 27.57, 27.73, 26.66 (the foot first) |
| slides, one end on rollers | 14 | 25.53 | +0.13 | even, 25.50 to 25.55 |
| | 56 | 25.52 | +0.11 | even |
Finer, the 14 mm sleeve that grips: 27.24, 27.00, 26.85 MPa with elements of 4, 3 and 2 mm: the mesh is 1.5 % of it, the short length another 1.5 to 2.5 %, both against the 8.1.

So the screen's own pressure is the one to use, and its "friction needed" is right as it stands. Nothing was changed. Measured by one scratch program, release.
