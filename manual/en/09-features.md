# Feature guide

Play against a replay or an IR score, or change how fast a song plays. It also covers the hand camera.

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
- The detail panel of the experimental detail options. Turn on **Experimental detail options** in Settings → **Songs & Data** to use it with supported skins. On the song select screen, press **E1** to open the option panel, then press **E2** to switch to the detail panel. FREQ is the last item.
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

1. Go to Settings → **Display & Audio**, press "Refresh camera list" in "Hand camera", and choose your camera.
2. Turn on "Use the hand camera".
3. In "Display", choose whether to overlay it on the play screen or show it in the BGA frame.

While the setting is off, or no camera is chosen, the camera is not opened. While it is on, the camera stays open from song select through the result screen so the video is already there when play starts (the camera light stays on during that time). It is not opened on the title or mode select screens. The video itself is shown only on the play screen. The video is only shown on screen and is never saved or sent. It does appear in a full-screen recording or stream.

If the camera cannot be used (permission not granted, unplugged, or an unsupported size or frame rate), only the video disappears and the game continues. When the camera comes back, it appears again on its own.

Choose a video size and frame rate that your camera supports. Zoom, crop position, display position, and flipping can be changed from Settings and apply immediately. "Show in the BGA frame" is not shown in practice mode.

If the play skin has a hand camera part, the skin decides where the camera appears. In that case "Display" (overlay or BGA frame) is not used, so the camera never appears twice. Zoom, crop position, display position, and flipping are added on top of the area the skin chose.

### Camera permission

- **macOS**: the OS asks the first time. If you declined, turn on BMZ Player in System Settings → Privacy & Security → Camera, then reopen BMZ Player.
- **Windows**: in Settings → Privacy & security → Camera, turn on camera access and camera access for desktop apps.

## Creating a Nonstop Mix

Open **Tools → Nonstop Mix** in the BMZ menu to build a set: songs in order, plus how they join. Saved sets can be played from Nonstop Mix on the mode select screen. Sets cannot be edited during play.

1. Press "New set", search for songs at the lower left, and add them with "＋". The key mode of the first song becomes the set's key mode.
2. Select a song and choose the range to use. Left-click the bar to set the start and right-click to set the end. "Snap to bar lines" moves your click to the nearest bar. The top of the bar shows how many sounds play, the bottom shows note density, and the lines along the bottom edge are long notes.
3. Select a join between two songs and choose its type, volume curve and overlap length. With "Blend", click the graph of the overlap to choose where the notes you play switch to the next song. You cannot pick a spot in the middle of a long note (the red area).
4. Check "Things to check". You cannot play the set through while problems remain. Click an item to jump to its song or join.
5. Press "Save". Undo and redo are Ctrl+Z and Ctrl+Y, and save is Ctrl+S.

Even without saving, your edits are kept automatically as a draft, and you can continue from it the next time you open the set.

"Copy recipe" puts the songs, ranges, joins and settings on the clipboard as text. File locations and author names are not included. The receiver pastes it into "Import a recipe". Songs they do not own are listed, and they cannot play the set through until they get them and add them to a song folder.

Audition and try-play: "Audition (auto)" on a join's page plays only the part around that join automatically. "Try-play (you play)" lets you play the same part. "Try-play from this song to the end" on a song's page lets you play from that song to the end. All of them use the same joins as the real play, and nothing is saved. They are available once the check is finished and no problems remain, and you return to the editor afterwards.
