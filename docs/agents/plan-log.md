# Plan: the log in the app

Decision 2026-12-29, now that the partitions are on `main`. A stick is not remembered (decision 2027-01-02): this screen uses only the lines the process still holds. Saving log files is later and is not a step below.

## What the screen shows

A **Log** button on the settings screen, in the report card, under the report's own buttons. It opens a page of its own. Back returns to settings.

On the page, from the top, and not scrolling away:

- The same warning the full report shows, because these lines include the engine's.
- A drop-down for the mount: **Last**, **The one before**, **All**. Last is the one shown first.
- A drop-down for the kind of message: **All**, **Information**, **Warning**, **Error**. All is the one shown first. The kind is the priority a line already has (I, W, E). App lines and engine lines of that priority both show; an engine line keeps its `engine:` mark.
- The search box, in its own step, under the drop-downs.

Below that, the lines that pass both drop-downs, oldest first, in the same shape as in the report: time in UTC, the priority letter, `engine:` when it is the engine's, then the text. The list scrolls. The lines are drawn the way the report page draws a long text (`tools/ui/src/report.rs`), so a full log is not laid out every frame.

No line of that choice: "This list is empty." Lines the ring has already dropped: the same kind of sentence the report uses for those.

A **Share** button at the bottom, as on the report page. It shares the text on the screen.

The page is live. A line that arrives while it is open is on the next frame. The two choices stay as the user set them.

## Where the lines come from

`tools/android-glue/src/kept.rs`. One line is a time in milliseconds, a source (`App` or `Engine`), a priority (`Info`, `Warn` or `Error`) and the text. Shown, it is one line of at most 1000 characters; a control character is replaced, and a longer text says it was cut. Each source has its own room of 112 KiB. The oldest lines of a room are dropped. Both rooms last until the process ends. Nothing on a line names its mount. The number of each line is kept beside it and is not shown.

A mount is one opening of a stick: one call of `open_source`, which also opens the debug image. It begins at the start of that call, before the partition table is read, so the engine's lines of that attempt belong to it. Every partition of that stick is the same mount. A stick left to Android never reaches this call and does not start one. The next opening starts the next mount. Only the start of the last mount and of the one before are kept; older openings are in **All** only. Lines from before the first opening are in **All** only. **Last** and **The one before** are empty until those openings exist. A later plug-in is a new mount only while this process is still alive. Nothing is stored for the next launch.

## What already exists

- The rooms, the line, and the copy the report reads (`kept()`).
- The report page and its share button. Sharing is `Action::ShareText`: three texts, kind `share`, then Android's chooser with `ACTION_SEND` and `text/plain` (`MainActivity.act`). The same path takes the log. The report's share limit is 96 KiB, newest lines kept, with a sentence for how many were left out. The log uses that limit and that sentence when it shares. On the screen the log shows every matching line still in the rooms, which can be larger than 96 KiB.
- The warning text, the empty-list sentence, the back bar and the bottom button.
- Drop-downs are new to the screens. The settings use radio buttons. egui already draws a drop-down; no new crate.

There is no text input. No Java file has an `EditText`, an input connection or a keyboard request. The only text views show the status when the screens cannot be drawn (and, in the debug and smoke apps, their own status). The word keyboard in the UI tests is a button reached from a key, not typing. The manifest names the keyboard only so that it does not restart the activity.

The Java files are `UsbVolumes.java`, `MainActivity.java`, `UiView.java`, `DiskService.java`, `Provider.java`, `ProxyRead.java`, and in debug builds `ProviderCheck.java` and `DebugImageActivity.java`. The smoke app's `SmokeActivity.java` is a separate app. The search box touches two of these, and only those two.

## What is new

- The two mount boundaries, and a way to take the lines of Last, The one before, or All, and of one priority or of all of them. The shown text of a line does not change, so the report stays as it is.
- The button, the page, the two drop-downs, the live list.
- Sharing that list on the path above.
- The search box, after the owner has seen the Java count. Not before.

## The search box, not approved

The box is drawn by egui. A tap asks Java to show the keyboard. Java holds an invisible `EditText` whose only job is that keyboard, and sends the whole text to Rust on each change. Rust shows that text in the box. The egui box does not take keys itself. Hiding the keyboard is the same action with the other text. The activity already keeps running when the keyboard opens. One manifest attribute, `windowSoftInputMode="adjustResize"`, lets the insets the view already forwards shrink the page; that attribute is not a line of Java.

**79 lines of Java**, blanks included, the way the Java count is taken. No new file, no library, no permission. Not part of the lines allowed for the partitions.

| File | Today | Added |
|---|---|---|
| `MainActivity.java` | 204 | 71 |
| `UiView.java` | 197 | 8 |

`MainActivity.java`: the invisible box, showing and hiding the keyboard, and the `keyboard` case beside `share`. `UiView.java`: one native method that receives the text, and the call that queues it onto the render thread. In that same step `jni-boundary.md` gains that call and the `keyboard` action. The step does not choose which lines match the words. That is a question below. Until it is answered, the box shows what was typed and hides nothing.

## Steps

One worker each. L1 to L3 have no Java. L4 does not start until the owner has seen the 79 lines above.

| Step | What | Gate |
|---|---|---|
| L1 | Mount boundaries and the choice of lines by mount and by kind | unit tests of `kept` |
| L2 | The button and the page: both drop-downs, the lines, the empty sentence, the warning | UI tests; a new line appears on the next frame |
| L3 | Share what is on the screen, on the report's path, cut at 96 KiB | the text Java would be given; no new Java |
| L4 | The search box, the 79 lines, the manifest attribute, the contract row | UI test with a typed string. Does not start until the owner has seen the 79. Does not pick a match |

## Later, not a step here

In the settings: save log files, off by default, for a number of days. The files would be the app's own, not the stick's. Not begun with L1 to L4.

## Questions for the owner

Proposed, not decided. None of them is part of L1 to L3.

1. **Which lines a search keeps.** (a) Every word typed has to be in the line. (b) A fuzzy match. **Recommended: a**, which is what was proposed. L4 does not pick.
2. **How long saved files are kept.** (a) The user chooses 1, 7 or 30 days. (b) Some other set. **Recommended: a.**
3. **A limit on the size of those files.** (a) Yes; the owner names the limit. (b) No limit beyond the number of days. **Recommended: a.** This plan names no size.
4. **A button to delete the saved files.** (a) Yes, next to the setting. (b) No button. **Recommended: a.**
5. **A button "show log" on the notification of a refused file.** (a) Yes. (b) No; the log stays a button in the app. **Recommended: b** until the screen exists and the owner asks again. The notification was decided on its own.
