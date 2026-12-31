/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* What UnaOS tells of its clocks, beyond <time.h>. */
#ifndef _UNAOS_TIME_H
#define _UNAOS_TIME_H

#ifdef __cplusplus
extern "C" {
#endif

/* 1 if the machine knows the time of day, 0 if not. A machine without a battery
 * for its clock knows it only when the network or the user has told it. Until
 * then time() and its kind count from 1970, starting when the machine started,
 * and never fail. What must not guess, such as a check of a certificate's
 * dates, asks this first. */
int unaos_wall_clock_is_set(void);

#ifdef __cplusplus
}
#endif

#endif /* _UNAOS_TIME_H */
