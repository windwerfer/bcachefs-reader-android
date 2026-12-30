# Plan: the page of tested sticks

Wanted by the owner (2026-12-28), after partitions are built and seen on the tablet. Moved here from ROADMAP on 2026-12-30.

One table of all cases with sticks that we know of: what is on the stick, what Android does, what our app does and at what stage, what the user sees, and whether
that was seen on a device, only simulated, or is planned. Notes and a short explanation for each special case below it, each with a link of its own; linked from the
README, for people who want to know what the app does with their stick. Then the owner and the manager go through it together, with which part of the app does what.

Today this is spread over the decisions, the choices, G30 and [plan-partitions](plan-partitions.md). This page becomes the one place that says how the app behaves
(owner, 2026-12-28); each row names its test, and the others keep only the reasons and link to it.

Below the table, first of all, a short explanation why there are so many cases. The owner likes this text (2026-12-28):

> Only one can use a USB stick at a time: Android or bcachefs reader. This always applies to the whole stick, not to a single partition. If a stick has an exFAT and a
> bcachefs partition, Android opens the exFAT one and has the whole stick. So before our app touches a stick, it has to find out whether Android is using it, checking
> it or can't read it. We never take a stick away while Android is using it, because that could damage your files.
>
> Android doesn't make this easy. Once you allow an app to use a stick, Android lets it take over, even while Android itself is still using the stick, and it doesn't tell
> the app so. There is no official way to ask, so our app finds out in a roundabout way: it looks at Android's own list of disks, waits until that list has settled, and
> leaves the stick alone if it isn't sure.

Then a second, short table of what is not tested yet, so that everybody sees what is missing: a hub with several sticks, a card reader (one slot is read, G28), a USB
hard disk or SSD, two sticks at once, other devices than the owner's tablet.
