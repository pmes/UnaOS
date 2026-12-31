At 0e28f524b: false alarms. 17,626 healthy volumes made by the crate's own writers, mounted and checked: none called damaged
or unclean, none refused a change, none changed by a repair, none gave blocks back. One state is a false alarm: 85 volumes
whose reclaim queue still waits, all 85 called unclean. Repair is not safe there: it frees the queue's blocks, says clean, and the next start
frees them again (round4/queue_run.txt). This first commit holds the counts only (round4/healthy_run.txt); the rest follows.
