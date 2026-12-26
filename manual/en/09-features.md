# Feature guide

Play against a replay or an IR score, or change how fast a song plays. It also covers the hand camera.

## Preview a chart in Viewer

Close any menus or dialogs, then drop a chart onto the song selection screen to autoplay it. Drop another chart onto Viewer to switch charts. Press **Esc** to return to the same song selection screen.

Dropping a chart onto `bmz-player.exe` on Windows or running `bmz-player "chart.bms"` also opens Viewer. Press **Esc** to close a Viewer launched this way. Viewer leaves your library, scores, and replays as they were and makes no IR requests for the chart.

To launch normal play directly, run `bmz-player --play "chart.bms"`. Add `--play` to existing scripts that used the chart path alone for normal play.

## Open a replay file

Add the matching chart to your library, close any menus or dialogs, then drop one `.bmzreplay` file onto the song selection screen.

On Windows, double-click the file or drop it onto `bmz-player.exe` to launch the player. Choose BMZ Player if prompted. To use an existing window, drop the file directly onto the song selection screen.

## G-BATTLE

1. Select a chart on the song select screen and press **Tab** to open the opponent list. On a controller, hold **KEY4**. With 9K song select controls, hold **KEY8**.
2. Pick a saved replay or a player from the IR rankings and confirm to start the battle.

To keep the opponent list open, press **Tab** from the song list. Pressing **Tab** while the list is already open, including when you opened it by holding a key, closes it.

Keep holding the key while you select and confirm an opponent. If the opponent uses an IR replay, hold the key until the replay finishes loading. Releasing the key early closes the list and discards the pending result.

## FREQ

FREQ changes the playback speed of the whole song in semitone steps. 0 is normal speed (100%). Negative values slow the song down and positive values speed it up. For example, -12 plays at half speed and +12 at double speed.

You can change FREQ in any of these places:

- **Settings → Play → Assist / Modifiers → Note Generation → FREQ** in the song list. On a keyboard, press **Enter** to edit the value, press **↑ / ↓** to adjust it, then press **Enter** to confirm.
- **Assist** in Settings → **Gameplay**.
- The detail panel of the experimental detail options. Turn on **Experimental detail options** in Settings → **Song Select** to use it with supported skins. On the song select screen, press **E1** to open the option panel, then press **E2** to switch to the detail panel. FREQ is the last item.
- The pitch slider of an LR2 skin. If the skin has one, move the slider on the song select screen.

To choose how BGM and key sounds play at the changed speed, use **FREQ AUDIO** right below FREQ in the song list settings or in Settings → **Gameplay**.

| FREQ AUDIO | How sounds play |
| --- | --- |
| FREQUENCY | The pitch changes with the speed |
| SPEED | The pitch stays the same and the length changes. Loading may take longer |
| UNPROCESSED | Sounds play at their original speed and pitch without processing. Slower speeds leave gaps between sounds, and faster speeds can make sounds overlap |

Below 0, the game does not save the score, clear lamp, or replay, or submit the score to IR. DAN courses lock FREQ to 0 and always run at normal speed.

## Hand camera

You can show a webcam pointed at your hands on the play screen. Use it to show your hands on stream or in a recording without OBS.

1. Go to Settings → **Video**, press "Refresh camera list" in "Hand camera", and choose your camera.
2. Turn on "Use the hand camera".
3. In "Display", choose whether to overlay it on the play screen or show it in the BGA frame.

While the setting is off, or no camera is chosen, the camera is not opened. While it is on, the camera stays open from song select through the result screen so the video is already there when play starts (the camera light stays on during that time). It is not opened on the title or mode select screens. The video itself is shown only on the play screen. The video is never sent. During play it is recorded to a temporary file (the `tmp` folder in the data folder) so it can be overlaid on a video, and is deleted when you leave the result screen. To stop this, turn off "Record the hand camera during play" in the hand camera settings. It does appear in a full-screen recording or stream.

Choose "Save video" on the result screen (the EXPORT VIDEO key in Key Config, or the controller E4 menu) to make a video from that play's replay. If you were using the hand camera, the footage recorded during play is overlaid on the video at the same position and size as in your hand camera settings. If you do not choose it, the recorded footage is discarded. Only normal single-song plays qualify (not autoplay, replays, courses, nonstop mixes, Arena or practice). If the replay is not in a slot yet, it is saved to a free slot first (when all four slots are taken, save the play to a slot yourself first).

A video made with "Save video" ends with 5 seconds of your Result skin after play. The comparisons with your best and target are the ones shown on the result screen. Change the length, or leave the result screen out, with "Result seconds" and "Result screen" under "Tools → Video export".

The resolution, file size and other choices under "Tools → Video export" are saved in your profile and used again the next time you start BMZ. "Save video" and EXPORT VIDEO use the same settings. At first, "File size" is "Discord Free (20 MB)" and "IR ranking" is on. To set a bitrate or use H.265 / AV1, set "File size" to "No limit".

If the camera cannot be used (permission not granted, unplugged, or an unsupported size or frame rate), only the video disappears and the game continues. When the camera comes back, it appears again on its own.

Choose a video size and frame rate that your camera supports. Zoom, crop position, display position, and flipping can be changed from Settings and apply immediately. "Show in the BGA frame" is not shown in practice mode.

If the play skin has a hand camera part, the skin decides where the camera appears. In that case "Display" (overlay or BGA frame) is not used, so the camera never appears twice. Zoom, crop position, display position, and flipping are added on top of the area the skin chose.

### Camera permission

- **macOS**: the OS asks the first time. If you declined, turn on BMZ Player in System Settings → Privacy & Security → Camera, then reopen BMZ Player.
- **Windows**: in Settings → Privacy & security → Camera, turn on camera access and camera access for desktop apps.

## Creating a Nonstop Mix

Open **Tools → Nonstop Mix** in the BMZ menu to build a set: songs in order, plus how they join. Saved sets can be played from Nonstop Mix on the mode select screen. Sets cannot be edited during play.

You can also start from mode select. Choose Nonstop Mix, then "Create a new set" to open the editor full screen (closing it returns to the list, where the new or edited set appears), or "Create automatically" to build a set with auto-generate using your last conditions (the defaults the first time), save it, and open its details. Open a saved set's details to find "Edit", "Duplicate" and "Delete" (Delete asks you to choose it twice). The editor is mainly for the mouse, but the controller alone can do the list operations and "Create automatically", and then play the result.

1. Press "New set", search for songs at the lower left, and add them with "＋". The key mode of the first song becomes the set's key mode.
2. Select a song and choose the range to use. Left-click the bar to set the start and right-click to set the end. "Snap to bar lines" moves your click to the nearest bar. The top of the bar shows how many sounds play, the bottom shows note density, and the lines along the bottom edge are long notes.
3. Select a join between two songs and choose its type, volume curve and overlap length. With "Blend", click the graph of the overlap to choose where the notes you play switch to the next song. You cannot pick a spot in the middle of a long note (the red area).
4. Check "Things to check". You cannot play the set through while problems remain. Click an item to jump to its song or join.
5. Press "Save". Undo and redo are Ctrl+Z and Ctrl+Y, and save is Ctrl+S.

Even without saving, your edits are kept automatically as a draft, and you can continue from it the next time you open the set.

"Copy recipe" puts the songs, ranges, joins and settings on the clipboard as text. File locations and author names are not included. The receiver pastes it into "Import a recipe". Songs they do not own are listed, and they cannot play the set through until they get them and add them to a song folder.

Audition and try-play: "Audition (auto)" on a join's page plays only the part around that join automatically. "Try-play (you play)" lets you play the same part. "Try-play from this song to the end" on a song's page lets you play from that song to the end. All of them use the same joins as the real play, and nothing is saved. They are available once the check is finished and no problems remain, and you return to the editor afterwards.

## Sharing Nonstop Mixes on BMS-IR

You can publish your sets on BMS-IR and import other people's sets to play. First sign in to BMS-IR in the IR settings (needed to publish and to send scores; browsing and importing work without signing in).

- **Publish**: save the set, then press "Publish to BMS-IR" in the "BMS-IR" section under the set's settings. Only the content is published (songs, ranges, volumes, joins, judge settings), never audio or chart file locations. You can edit a published set and use "Publish a new version", or use "Unpublish" to remove it from the list (scores already sent are kept). A set whose TOTAL scale, volumes and so on do not fit the BMS-IR ranges shows the reason and cannot be published.
- **Browse and import**: use "Browse BMS-IR" on the set list to search by name, author or song, and sort by newest, popular or your own sets. Each set shows "Songs you have: a / b", and you can open the list of songs you do not have. "Import" adds it to your saved sets. Each version can be imported only once.
- **Play right away**: from the first row of Nonstop Mix on the mode select screen, "BMS-IR Sets", you can go from the list to the details with the controller alone and choose "Import and play" or "Import only". Only sets whose songs you all have can be played. The details also show the ranking. The list reuses the previous result for one minute.
- **Sending scores**: when you play a published or imported set all the way through, the score is sent to BMS-IR. The result shows your rank and your IR best, and the "Ranking" tab shows the top scores. Autoplay, replays, previews and trial plays, plays with assist options, plays with a judge that cannot be sent to IR (DX MODE or a judge plugin), plays you stopped midway, and sets edited after publishing or importing are not sent, nor are sets containing songs from a folder with IR turned off. Normal scores, courses and dans are not affected.
- A failed connection never affects your play or your local records. If it says an update is needed, please update BMZ Player.

## Auto-generating a mix

"Auto-generate" at the left of the set editor builds the songs, their order, the used parts and the joins from your conditions. It does not use AI; it decides from the charts' bar lines, tempo, note density and long notes, and from the genre text.

1. Choose what to auto-generate: everything (songs, order, parts, joins), order and joins with the current songs, joins only, or replacing only the songs in a range.
2. Set the conditions.
   - Length (minutes)
   - Genre: family buttons and free text (for example DnB). Different spellings are grouped together. "Include related genres" widens it to the same group of families.
   - Level range: ☆1–☆12 and ★1–★25 share one scale. Difficulty tables you have loaded come first; charts that are on no table are estimated from their average and peak note density.
   - Difficulty flow (even, rising, falling, peak, wave)
   - How songs are used (whole song, about 2½ minutes each, or about 1¼ minutes each)
   - Blend length and which joins may be used
   - Start from a reference song (search for it and pick it)
3. Look at the number of matching songs. When there are not enough, the conditions are widened in steps (related genres, then any genre, then a wider level range), and what was widened is shown above the result.
4. Press "Generate". The work runs in the background and the screen keeps responding. "Stop" cancels it.
5. Look at the result (songs, genres, difficulty and joins) and press "Apply this result". The set does not change until then. You can undo it with Ctrl+Z.

The same conditions give a slightly different result each time. Songs from recent results and saved sets are a little less likely to be picked. A set holds only one chart of each song (charts in the same folder, or with the same title and artist, count as the same song).

- For cuts and fades, the previous song stops at the bar line after its last note and the next song starts at the beginning of the bar with its first note. Songs with close tempos are blended; songs far apart get a fade or a cut.
- Songs, ranges and joins can be locked in their detail pages. Auto-generate never changes locked items.
- Generating "everything" for a set that already has songs opens a new set. The current set stays as it is, and the new one appears in the list once you save it.
- "Move every song one chart easier / harder" makes a new set in which each song is swapped for the next lower (higher) chart in the same folder. Ranges, gain and locks carry over, and songs with no such chart stay as they are.
