# Basic controls

This page lists the main controls on the song select, play, and result screens.
Keys are shown with their default bindings. You can change them in Settings → **Key Config**.

In the tables, KEY1 to KEY7 are the 7-key keys counted from the left, and E1 to E4 are the extra buttons.
By default, KEY1 to KEY7 are **Z S X D C F V**, and E1 to E4 are **Q W E R**.

## Playing with a MIDI keyboard

1. In Settings → **Input → Input devices**, turn on **MIDI**. Choose the input port and channel with **MIDI PORT** and **MIDI CHANNEL** on the same page.
2. In **Key Config**, select the key mode you want to play.
3. 24K and 48K have bindings ready to use. For other modes such as 7K, choose **Restore defaults** to get the standard MIDI layout (keyboard and controller bindings also return to their defaults). 4K / 5K / 6K / 10K use the 7K / 14K bindings. To assign notes yourself, choose a slot and press a key or move the pitch bend wheel.

24K uses MIDI notes 48–71. 48K adds notes 72–95.
For wheel up / down, use positive / negative pitch bend on 1P and notes 99 / 97 on 2P.
During play, notes 44 / 46 are E1 / E2. Hold E1 and press a white key to lower hi-speed or a black key to raise it.
Hold E1 and move the wheel to adjust the lane cover. In FLOATING mode, hold E2 and use a key or the wheel to adjust the green number.

## On any screen

| Key | Action |
| --- | --- |
| F1 | Open or close the BMZ Menu (settings and tools) |
| F12 | Save a screenshot |

Click the triangle on the left of the BMZ Menu title bar to collapse or expand the menu.

Assign a shortcut in Key Config → Action bindings → RANDOM TRAINER to open the tool directly. No key is assigned by default.
In Settings → **Song Select**, set **ESC hold time to return to mode select (ms)** to 0 to return to mode select with a single press.
Register another profile under Rivals on the same page to compare against past scores. Press 7 to cycle rivals and F5 to reload.

Screenshot filenames use beatoraja-style defaults. Select and Decide include the capture time and screen name. Play includes the level and song title. Results also include the clear type and rank. The overall course Result uses the course title.

Edit the template for each screen under Integrations & capture → Screenshots → Filename templates. Clear a field to restore its default. When a chart has no table level, the filename uses its chart level, such as `LEVEL12`. When FREQ changes the playback rate, the song title includes a multiplier such as `[1.50x]`.

Example: `20261207_234255_LEVEL12 Song [ANOTHER] HARD CLEAR AA.png`.

Choose PNG (default) or JPEG with **File format** in Settings → **Integrations**. JPEG files use the `.jpg` extension.

Turn on **Screenshot sound** in Settings → **Integrations** to play a sound when you take a screenshot (off by default). Change the volume with **Screenshot sound volume**. The sound is `screenshot.wav` in the system sound set; nothing plays if it is missing.

To give numpad keys their own functions, turn on **Separate the numpad from number keys** in Settings → **Input**, then assign them in Key Config. Unassigned numpad keys work like the number keys.

Without a controller, you can turn the scratch with the mouse during play: set **Mouse scratch** in Settings → **Input** → **Analog scratch** (off by default) to up/down or left/right. Tune it with **Distance to start** and **Stop time to release**. It does nothing while the BMZ Menu is open or the window is not focused.

## Title and mode select

When you start BMZ Player, the title screen comes first, then mode select.
On the title screen, press any key or button (or click) to go on to mode select.
A skin can change how the title and mode select look. Choose one in the BMZ Menu under Skin, in the Title and mode select group. When the field is empty or the skin cannot be loaded, BMZ Player uses its standard screens. The controls do not depend on the skin.

Mode select lists Normal play, Course / Dan, Arena, Plugin, Nonstop Mix, Settings, IR and Quit.
Arena connects to BMS-IR Arena and goes to song select. If you are not logged in to BMS-IR, it shows why and stays on mode select. Going back to mode select disconnects it. In a build without Arena, it shows "Not in this build" and cannot be chosen.

| Key | Action |
| --- | --- |
| ↑ / ↓, turntable | Choose an item |
| Enter, KEY1 / KEY3 / KEY5 / KEY7, click | Confirm |
| Esc, KEY2 / KEY4 / KEY6, E2, E4 | Go back (from mode select to the title) |

- On mode select, hold KEY2, KEY4 or KEY6 to quit BMZ Player without a confirmation. The hold time is the same setting as the Esc hold on the select screen, and a progress bar appears at the bottom while you hold. A short press still goes back as before. Setting the hold time to 0 turns off quitting by holding.

- **Normal play**: go to song select.
- **Course / Dan**: go to a song select that lists only courses and dan. It shows the courses and dan from your difficulty tables, courses you made, and RANDOM MIX, and never leads to song folders. Go back, or choose "Back to mode select" in the quick menu, to return to mode select. To make a new course, use song select from Normal play.
- **Plugin**: play with a judge plugin from the `data/judges` folder. Only this mode lets a judge plugin replace the main rule (you can also score a normal play with up to two plugins at the same time from "Scoring judge plugins" in the BMZ menu. Those results appear in the result screen's comparison view, are saved in the plugin's records and are not sent to IR). It cannot be chosen when there are no plugins. With two or more, you choose the plugin before song select. Song select lists only single songs and shows the plugin name at the top right. Records are saved separately for each plugin and are not sent to IR. Going back to mode select turns the plugin off. In normal mode, you can also make a judge plugin the main judge shown on screen with "Main judge plugin" in BMZ menu → Play. The built-in rules checked in "Scoring rules" are then scored behind it at the same time (their results appear in the result screen's comparison view). When a plugin is the main judge, choosing beatoraja or LR2oraja in "Judge sent to IR" records that hidden judge's score just like a normal play and sends it to IR (the plugin's own score is never sent). It is sent only if that judge scored the chart to the end; nothing is sent if you failed or stopped midway. You can check this on the result screen's IR tab.
- **Nonstop Mix**: play a saved set (songs lined up with the way each pair is joined) straight through, with no loading between songs and no separate results. It cannot be chosen while you are connected to Arena. The first row of the list, "BMS-IR Sets", lets you find and play sets published on BMS-IR. Below it, "Create a new set" opens the editor full screen and "Create automatically" builds, saves and opens a set using auto-generate with your last conditions. Pick a saved set from the list to open its details, then choose "Play", "Autoplay the whole set", "Edit", "Duplicate" or "Delete" (Delete must be chosen twice). You can do all of this except editing itself with the keyboard or with the controller alone. A set that cannot be played, for example one with songs you do not have, shows the reason and does not start. A set with many songs takes time and memory, because every song is loaded at the start. FREQ, key mode conversion, practice and battle cannot be used. When the run ends, the result shows the whole set and a per-song breakdown. Records are saved separately for each set and are not added to your normal scores or sent to the normal IR (only a full play of a BMS-IR set sends a score for that set to BMS-IR). An autoplay run is not recorded.
- **Settings**: open the full-screen settings screen. It has the same contents as the BMZ Menu. Use the Back button at the top left, Escape, or E4 to return to mode select.
- **IR**: opens the IR folder of the settings on song select. You can log in or register with a controller alone. The item name shows whether you are logged in.
- **Quit**: asks for confirmation. Choose "Quit" to close BMZ Player.

To go back to mode select from song select, tap E4 and choose "Back to mode select" in the quick menu, or hold Esc at the top level. Holding KEY2, KEY4 or KEY6 also goes back (same hold time as Esc, with a progress indicator). A short press and release still goes back one level, and at the top level it goes back to mode select. With the hold time set to 0, it goes back as soon as you press. Holds are not counted while searching, while a menu is open, or while waiting for a key assignment.
To start at song select without the title and mode select, turn on **Skip the title and mode select** in Settings → **System**.

## Song select

### Choose a song

| Key | Action |
| --- | --- |
| Up / Down, turntable | Move the cursor |
| PageUp / PageDown | Move one page |
| Enter, Right, KEY1 / KEY3 / KEY5 / KEY7 | Confirm (open a folder or start a song) |
| Left, KEY2 / KEY4 / KEY6 | Close the folder |
| / | Search for songs |
| Esc | Close the BMZ Menu if it is open, otherwise close the folder |
| Esc (hold at the top level) | Return to mode select |

You can also use the mouse. Scroll the wheel to move the cursor, click the selected row to confirm, and right-click to close the folder.

Press Esc to cancel opening a folder. Esc has no effect while returning to the parent folder.

### Change the list

| Key | Action |
| --- | --- |
| 0 | Filter by difficulty |
| 1 | Filter by key mode (7K, 14K, 9K, and so on) |
| 2 | Change the sort order |
| 3 | Change the LN mode |
| F8 / F9 | Add or remove the song or chart from favorites |
| F5 | Reload the selected folder (in a difficulty table, fetch the table again) |

### Change options

While you hold **E1**, the option panel is shown. Keep holding it and press keys to change settings.

| Key | While holding E1 |
| --- | --- |
| KEY1 / KEY2 | Change the arrangement (RANDOM and so on) |
| KEY3 / KEY4 | Change the gauge |
| KEY5 | Change HS-FIX |
| KEY6 | Change the DP option |
| KEY7 | Change the play type (normal, practice, autoplay, and so on) |
| Turntable, Up / Down | Change the target (the score you compare against) |

In 4K / 5K / 6K / 7K / 8K / 9K / 24K SP, you can change your arrangement from either controller.
7K→6K / 7K→9K conversions also use the SP controls.
In 10K / 14K / 48K, SP-TO-DP (5K→10K / 7K→14K), and D-BATTLE / BATTLE AS, each controller changes its own side's arrangement.
In SP G-BATTLE / AUTOPLAY BATTLE, either controller changes your arrangement.
If you use the 9K select input layout, KEY8 / KEY9 control the target.

Hold **E2** for assist options, or hold **E1 and E2** together for other detailed options.
The display and controls may differ depending on the skin. See [Play options](05-play-options.md) for what each option means.

### Other actions

| Key | Action |
| --- | --- |
| F3 | Open the location of the selected chart file |
| F10 | Autoplay the songs in the selected folder |
| F11 | Open the selected chart's IR page in your browser |
| 4 / 5 | Choose / play a saved replay |
| 6 | Open Key Config |
| 9 | Open the text file included with the song |

## Play screen

| Key | Action |
| --- | --- |
| Left / Right | Lower / raise hi-speed |
| Up / Down | Move the lane cover (SUDDEN+ and so on) |
| Hold E2 + Up / Down | Move the lane cover in small steps |
| Mouse wheel | Move the lane cover (in small steps while holding E2) |
| Hold E1 + keys | Change hi-speed |
| Hold E1 + turntable | Move the lane cover |
| Hold E2 + keys or turntable | Change the green number (when FLOATING is available) |
| Press E1 twice | Show or hide SUDDEN+ |
| Press E1 and E2 together | Switch the hi-speed mode (such as FLOATING) |
| 3 / 9 | Shift the visual timing by 1 ms |
| 0 | Turn automatic timing adjustment on or off |
| E1 / E2 right after quitting before play starts (while loading or during READY) | Skip the return to song select: E1 reloads with a new arrangement, E2 with the same arrangement |
| Esc | Quit the song |
| Hold E1 and E2 | Quit the song |

In 9K, hold **E1 + KEY8 / KEY9** to adjust the lane cover as with ↑ / ↓.
Hold **E2 + KEY8 / KEY9** for adjustments of 1. Keep holding to move continuously.
Use KEY1–KEY7 for hi-speed and green number adjustments.

If you quit with Esc or similar after the play screen opens and before play starts (while loading or during READY), the screen fades out and returns to song select. Press **E1** during the fade to reload with a new arrangement, or **E2** to reload with the same arrangement, without going back to song select. This lets you redo a layout you dislike without starting the song. If you press nothing, you return to song select. It works only in normal single-song play, and no score is recorded.

Turn on **Rearrange with E3 before READY** in Settings → **Gameplay** to reload with a new arrangement just by pressing **E3** before READY starts, without quitting first. If you press it while the chart is loading, it reloads once loading finishes. While the setting is off, E3 is used only for quitting the song at once together with **E2**.

If you fail partway through (the gauge reaches 0), press **E1** during the failure animation to retry right away with a new arrangement, or **E2** to retry with the same arrangement.

See [Play options](05-play-options.md) for hi-speed and the green number, and [Timing and latency](06-timing.md) for visual timing.

### During autoplay or replay

While you hold **1 / 2 / 3 / 4** on the number row, playback speed becomes 25% / 50% / 200% / 300%. Release the key to return to normal speed.
Turn on **Enable seeking in autoplay and replays** at the end of the **During play** section in Settings → **Gameplay** to move the playback position with the arrow keys, Home, or the mouse wheel.

## Result screen

| Key | Action |
| --- | --- |
| Enter, Esc, KEY1, KEY3 | Return to song select |
| KEY4 / F7 | Show the next result if you scored the song under multiple rules |
| R | Play again with the same arrangement |
| Keep holding KEY7 | Play again with the same arrangement |
| Keep holding KEY5 | Play again with a new arrangement |
| KEY6 | Change the gauge graph display |
| 1 / 2 / 3 / 4 | Save the replay to slot 1 to 4 |
| F11 | Open the played chart's IR page in your browser |
| F8 / F9 | Add or remove the played song / chart from favorites |

Even with **Auto save** off, you can press **1–4** to save a replay. Between course stages, this saves the song you just played. On the final results screen, it saves all the stages you played as a course replay.

Use F8 for the song and F9 for the chart. These shortcuts share your song select key bindings and work even without skin buttons. You can also use them between course songs, but not on the final course result.

For a single-song replay, BMZ also scores the same inputs under the extra rules you selected in **Scoring rules**. Press **KEY4** or **F7** to compare them with the recorded rule. Replay results are never saved. Comparisons are unavailable for courses and Viewer mode.

**KEY2** and **KEY4** never close the result screen, even when there are no scores to compare. This also applies between songs and at the end of a course.

Press KEY5 / KEY7 to advance the result exit, just like KEY1 / KEY3. Keep holding either key until the screen closes to retry; holding both keeps the same arrangement. Release both before the screen closes to return to song select.

After watching a replay, press **R** or hold **KEY5** or **KEY7** until the result screen closes to watch the same replay from the start. On the final course result screen, playback restarts at the first song and stops after the last recorded song.

With supported skins, **E2** switches between the IR ranking and the graph.

### Results in 24K and 48K

In any octave on either side, press **D** to switch the gauge graph.
Hold **C♯** until the screen closes to retry with a new arrangement, or **D♯** to keep the same one.
Other keys confirm. The wheel has no action here.

## Courses

If you quit before the second or a later song starts, the course result shows FAILED using only completed songs. Unstarted songs do not gain a play count. Quitting before the first song starts returns to song select.
On results between songs, R, KEY5, and KEY7 advance to the next song. Retrying from the final course result starts again from the first song. If the charts cannot be verified, the original result stays available with an error message.
Quick retry during the failure animation is unavailable in courses.

## Practice

Set the play type to practice on the song select screen and confirm a song to open the practice settings.
You can choose a section, gauge, playback speed (50 to 200%), and more, then practice the same section repeatedly.
Practice scores are not saved.

| Key | Action |
| --- | --- |
| Up / Down | Select an item |
| Left / Right | Change the value |
| Enter | Start the section |
| Esc | Return to song select |
