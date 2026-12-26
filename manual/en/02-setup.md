# Setup

These steps take you from downloading BMZ Player to playing your first song.
Work through them from the top. Skip any step you have already done.

## 1. Download BMZ Player

Download the file for your OS from [GitHub Releases](https://github.com/hyrorre/bmz-player/releases).

| OS | File | Notes |
| --- | --- | --- |
| Windows | `...-windows-x64-setup.exe` | The installer. Choose this if you are unsure |
| Windows | `...-windows-x64-portable.zip` | Runs after extracting. Settings and scores are saved in the `data` folder next to it |
| macOS (Apple silicon) | `...-macos-arm64.app.zip` | For M1 and later Macs |
| macOS (Intel) | `...-macos-x64.app.zip` | For Macs with an Intel CPU |
| Linux | `...-linux-x64.tar.gz` | Extract it and run `./bmz-player` |
| Linux | `...-linux-x64.flatpak` | The Flatpak package |

Files such as `sources` and `SHA256SUMS` are not needed to play.

### System requirements

- **Windows**: Windows 10 or later
- **macOS**: macOS 10.13 or later
- **Linux**: x86_64 with Ubuntu 22.04 or equivalent and newer. A graphics driver with Vulkan support is required.

### If macOS says the app cannot be opened

BMZ Player is not notarized by Apple, so macOS may show a warning the first time you open it.
Move the extracted `.app` to a folder such as Applications, then open it by following
[Apple's instructions](https://support.apple.com/en-us/102445).

## 2. Start BMZ Player

When BMZ Player starts, the song select screen appears.
A sample song is included for testing. Try selecting and playing it.

- Move the cursor with **Up / Down**, confirm with **Enter**, and close a folder with **Left**.
- For 7 keys, the keys are **Z S X D C F V** and the turntable is **Left Shift / Left Ctrl**.
- To quit, hold **Esc** at the top level of the song select screen. Inside a folder, each press of Esc closes the folder.

Press **F1** to open the **BMZ Menu**. Pick an item from the list on the left to show its settings on the right. The list has ten tabs (Gameplay, Hi-speed & lane, Video, Audio, Input, Songs & Tables, Song Select, IR, Integrations, and System), plus Key Config, Skins, and Tools. Each tab is a single list divided by headings. The "Application-wide" or "Per profile" label next to a heading shows where those settings are saved. Choose Tools, then switch between Chart downloads, Video export and the other tools at the top of the page.
Settings are saved automatically when you change them, so there is no save button to press.

## 3. Register your song folders

Choose a folder for your BMS files and register it in BMZ Player.

1. Create a folder for BMS anywhere on your computer (for example, `D:\BMS`).
2. Put the songs you downloaded into it, one folder per song. You can group them into subfolders.
3. Open Settings → **Songs & Tables** → **Song Folders (BMS)**, press **Choose folder…**, and add the folder you created.

The added folder is loaded automatically, and its songs appear on the song select screen.
When you add more songs later, select the folder on the song select screen and press **F5**,
or press **Rescan library** in Settings → Songs & Tables.
If you start loading a large folder by mistake, press **Cancel scan**, shown while it loads, to stop at once.
Songs already loaded are kept, and the next rescan continues with the rest.

### Where to find songs

- **BMS search sites**: find download pages by song title or artist.
- **BMS events**: event pages such as BMS OF FIGHTERS (BOF) let you download all entries.
- **Difficulty tables**: you can also find songs of the difficulty you want in a difficulty table, described next.

Some songs have extra charts, called "sabun", made separately from the original song.
Put a sabun chart into the original song's folder to make it selectable.

## 4. Use difficulty tables

A difficulty table is a community-made list of BMS charts sorted by difficulty.
Popular difficulty tables are registered in BMZ Player from the start.
Open the **Difficulty Tables** folder on the song select screen to see songs grouped by level.

To use another table, enter its URL in Settings → **Songs & Tables** → **Difficulty Tables** and add it.

Difficulty tables also show charts you do not have yet.
Select one of them and confirm to open its download page in your browser.
After you put the song in a song folder and rescan, you can play it.

To leave out charts you do not have, turn on **Hide charts you do not have** in Settings → **Songs & Tables** → **Difficulty tables**. Courses with missing songs are hidden too, and a level with no owned charts cannot be opened.

## 5. Set up keys and controllers

The default bindings are:

| Action | Keyboard |
| --- | --- |
| 7-key keys | Z S X D C F V |
| 7-key turntable | Left Shift (up) / Left Ctrl (down) |
| 14-key 2P keys | M K , L . ; / |
| 14-key 2P turntable | Right Shift / Right Ctrl |
| 9 buttons (PMS) | Z S X D C F V G B |
| E1 / E2 / E3 / E4 | Q / W / E / R |

E1 to E4 are extra buttons, similar to START and SELECT in beatoraja. They are used to change options.

To change bindings, open Settings → **Key Config**.

1. In the top row, choose the key mode (such as 7K).
2. In the diagram, choose the button to bind (a key, turntable up / down, START or SELECT). E1–E4 and the Select and Play actions are listed below the diagram.
3. Choose one of the eight slots, then press the key or button you want. Keyboard, controller and MIDI inputs are all accepted.

The slot stays selected, so you can press again to change it. Delete (or Backspace, or **Empty this slot**) empties the slot, and Esc stops waiting. Esc, Enter, the arrow keys and F1–F12 cannot be assigned.
Buttons you are holding light up in the diagram, so you can check the current bindings. **Restore defaults** and **Clear all** affect the keys and turntables of the selected key mode.
If your controller does not respond, check that it is connected in Settings → **Input**.

## 6. Check the sound

If there is no sound, or the sound cuts out, check the output in Settings → **Audio**.

1. In **Output device**, choose your speakers or headphones.
2. Press **Apply**. Audio settings take effect only after you press Apply.

If the sound seems delayed, a smaller **Buffer size** may help.
If it is too small, the sound crackles, so choose the smallest value that plays cleanly.

## 7. Adjust the timing

If notes, sound, and your input feel out of sync, adjust the timing.
Press **0** during play to turn on automatic timing adjustment. The offset is corrected as you play a few songs.
See [Timing and latency](06-timing.md) for details.

## 8. Choose skins

These skins are bundled with BMZ Player:

- **m-select**: song select, decide, and result screens, plus play skins (antique, brand-new)
- **Rm-skin**: play screens from 4 keys to 9 buttons
- **Luxe Flat**: song select, decide, and result screens

Open Settings → **Skins**. Choose a screen (such as Song Select or 7K play) in the left dropdown, then pick a skin in the right dropdown.
Each skin's own options can be changed on the same page.

### Add other skins

1. Open Settings → Skins and press **Open additional skins folder**.
2. Put the skin there as a whole folder. Extract ZIP files first.
3. Press **Refresh skin list**, then choose the new skin for each screen.

BMZ Player can load beatoraja skins (JSON and Lua) and LR2 skins (CSV).

## 9. Join the internet ranking (IR)

### Play work-in-progress charts locally

In BMZ Menu, open Library → Song folders and enable **Disable IR communication** for the folder. BMZ Player saves and applies the change automatically. The setting covers subfolders, charts in archives, and courses containing a protected chart. Scores and replays are still saved locally. Plays recorded while protected stay excluded from backfill and resends even after you turn the setting off. Previously uploaded data is retained.

With an IR account, your scores are registered in an online ranking where you can compare them with other players. This is optional.

While you are not logged in to BMS-IR, "Connect to IR" appears at the bottom right of song select and results. Press it to open Settings → **IR**. Close it with "×" to hide it until the next start. To hide it for good, turn off "Show a hint while not connected" in Settings → **IR**.

1. Create an account with **Register** on [BMZ IR](https://bmz-player.hyrorre.workers.dev/en).
2. In BMZ Player, open Settings → **IR**, enter your email and password in the BMZ IR section, and press **Log in**.

After you log in, your scores are submitted automatically.
BMZ Player also supports rianIR and BMS-IR, and you can log in to them on the same page.

You can also register a new BMS-IR account from the game and be logged in right away.

1. Open "Register a new account" in the BMS-IR box under Settings → **IR**. The same items are in the IR folder of the settings on the song select screen, so a controller alone is enough. Type the name and password with the on-screen keyboard.
2. Enter a player name, a password, and the password again to confirm. The name and password are the same as for registering on the web. The password must be at least 6 characters.
3. Press "Load the terms" and read the summary. The full terms open from the link. When you agree, check "I agree to the terms".
4. Press "Register and log in".

When the registration succeeds you are logged in right away and stay logged in, even after restarting, until you log out. The password is not saved in the game, so type it again for each registration.

If the registration fails, the reason is shown. When there are too many registrations, you see "Please wait (N more minutes)". Try again after that time. The game saves the game token itself, so you do not need to issue one on the web.

From the command line, `bmz-player ir register --name NAME` registers an account. The password is typed twice in the terminal, never as an argument.

For Bokutachi, enter an API key with `submit_score` permission and select “Validate and save key”. Use “Check connection” to validate it again or “Delete API key” to remove it.

Bokutachi supports new normal singles and course stages: 7K/14K with LR2oraja and 9K with beatoraja, saved with LN-only scoring. AUTO(LN) is eligible when it produces that saved scoring mode. Key conversions, original RANDOM/SWITCH branches and past-history uploads are excluded. RANDOM lane arrangements are allowed. A display-only 7K G-BATTLE is eligible when your scoring lanes can be verified.

Each course stage submits its own single-chart result. Lamps are NO PLAY except full-combo results, which use FULL COMBO. COMPLETE SONG uses that stage's actual completion; UPDATE SCORE compares its individual metrics, using the same saved input-device division for PMS. A later failure does not cancel earlier submissions. Stages of unregistered, three-chart or five-chart courses can also qualify.

Eligible registered four-chart BMS 7K/14K courses update your class after a complete LN-only, LR2oraja dan-gauge clear. The course must permit IR submission. Class updates are independent of stage submissions and single-chart or course-total personal bests. The current API excludes 14K 2P MIRROR, both-side MIRROR, FLIP and arrangements that differ between stages. CN/HCN and non-LR2 gauge constraints are also excluded.

Class results distinguish updated, unchanged, not updated, ineligible and failed. Retries after restarting retain the original chart order and conditions. 9K supports stage scores only. Arbitrary course totals, personal bests and rankings are not registered.

PMS uses the input device division saved with the play: Controller or Keyboard. Tachi's Controller division assumes an arcade-size controller; BMZ does not measure its physical size. UPDATE SCORE compares past local results from the same device division.

Unregistered charts or scoring note-count mismatches stop submission with a reason. Accepted imports await registration confirmation, which resumes after restarting. “No new score confirmed” is a final outcome and does not prove a duplicate. Select Bokutachi in the send queue and use the Completed filter to see final outcomes. Ranking, rival and battle-data downloads and replay uploads are unsupported.

To check an ineligible Bokutachi chart again, select its score in the send queue and resend it individually. An individual resend can also restart registration after a confirmed server-side import failure. Ordinary network failures resume confirmation of the accepted import. Bulk sync does not recheck ineligible charts or restart failed imports. PMS UPDATE SCORE excludes external scores imported from beatoraja and other players from its comparison.

### Uploading and downloading past scores

Settings → **IR** → "Bulk score operations" offers two actions.

- "Upload all local scores": sends the scores stored on this PC to your Primary IR. Use it to put scores imported from LR2 or beatoraja on IR.
- "Download scores from IR": imports your own scores stored on IR into this PC. Use it to bring scores played on another PC up to date.

Pressing a button opens a confirmation window. For the upload, it shows how many scores will be sent and a rough minimum time. Press "Start" to begin.

- With many scores, it can take from a few minutes to well over half an hour. Progress is shown on the same page, and the work continues even if you close the settings window.
- Press "Cancel" to stop at any time. Running it again continues where it stopped.
- You cannot switch profiles while it is running.
- Bulk operations work only for your Primary IR. Uploading local scores is available for BMZ IR only, and downloading is available for BMZ IR and BMS-IR. The buttons are disabled when you are not logged in.

You are notified when it finishes.

### Checking and resending scores that failed to send

Below the bulk operations is the "IR send queue", a list of scores that are waiting, being sent, or failed. It first shows only failed scores. Change the filter with "Show", and press "Refresh" to update the list.

- Each row shows the type, chart, status, number of attempts, next retry time, and the last error.
- "Resend" on a failed row sends that score again right away.
- "Resend all failed" sends the failed scores again one by one, after a confirmation window.

Failed scores are also retried automatically after a delay. Use these buttons when you want to resend right away after a connection problem is fixed. A score that another process is already sending is sent after that process finishes.

Setup is complete. See [Basic controls](04-controls.md) for how to play.
