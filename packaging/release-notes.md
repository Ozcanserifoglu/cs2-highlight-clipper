CS Clipper, <https://csclipper.com>.

New in 0.14.0: your Steam details and settings are only kept if you sign in with your e-mail. Without an account they are cleared when you close the app; your demos, clips and folders stay. If you used an earlier version, the app asks once when you open it: **Keep them with your e-mail** sends you a code to type in, there is no password, and **Continue without** keeps them until you close the app. Until you choose, nothing changes. With an account your settings also come along to another PC, and **Delete account** at the bottom of My matches removes everything stored with it. On the command line it is `cs2clip account login`; without it, `cs2clip fetch` asks for your Steam details on every run. Steam's own sign in page now says csclipper.com instead of 127.0.0.1.

New in 0.13.1: side by side videos no longer sit in a black frame. Each view now fills the width of its half, about twice as large as before for a 4:3 or 5:4 game, and the two touch. Nothing of the game is cut off, so the kill feed stays whole; a blurred copy of the picture fills what is left above and below, and the captions stand there. **Redo the videos** on My clips changes the clips you already have.

Also in 0.13.1: everything on the Overlay page and in Watch and cut stays in view. Picking a text watermark pushed the settings over the video and cut off their names, and in a small window **Save the cut** was below the edge. The sliders and small buttons in the editor also had the colour of what is behind them; you can see them now.

New in 0.13.0: clips leave out the quiet time between kills. A 46 second clutch with two kills comes out at 15 seconds. The videos keep 4 seconds before each kill and 2 seconds after it, the sound stays in step, and side by side and vertical videos show each victim next to their own kill, where before the first victim stood frozen for the rest of the clip. To get the whole recording instead, turn off **Cut the quiet time between kills** in the Recording box on My matches. **Redo the videos** on My clips changes a clip you already have, either way.

Also in 0.13.0: an outro. Two panels close over the end of the clip, the sound fades out and the CS Clipper logo comes in. It takes about two seconds and a montage gets it once. You can switch it off on the Overlay page.

Also in 0.13.0: the "Access Steam features from the overlay while playing" box should no longer show in clips. The app caused it. It closed the Steam overlay before each view, and Steam started it again with that greeting a few seconds into the recording. The app now watches for that and closes it again before it can draw anything.

New in 0.12.2: a clip ends when its moment does, and the recording goes on to your opponents' views. In some Valve demos the end of a round is missing. A clutch in such a round got the kills of later rounds too, and its clip ran on to the end of the match from your view only. The app now reads the end of the round from the game's own state in the demo, and no clip is longer than 2 minutes. Matches you already have are read again by themselves the first time you open this version, so scores and titles can change.

Also in 0.12.2: if CS2 closes while it records, the part up to there still becomes a video, with the sound recorded so far. When the sound is missing or stops early, the app now says so and why.

New in 0.12.1: recording a moment in the last round no longer gets stuck. When the demo ran out, the app did not notice. It waited 45 seconds or more for every view that was left, recorded whatever CS2 showed by then, and kept CS2 open all that time. Clips now stop just before the demo runs out, and if it ends anyway, the app opens it again and goes on with the next view. A CS2 that does not close by itself is ended after 30 seconds. If something goes wrong halfway, you still get videos of what was recorded before that, and the app tells you why it stopped.

New in 0.12.0: My matches shows your matches first and downloads only what you pick. **Check for new matches** lists your last 8 Competitive and Premier matches as soon as Steam answers, each with the map, the date, the score, win or loss, and your kills, deaths and assists. Press the download button on the ones you want. The row shows how far the download is, you can press several, and **Open** shows your moments when it is done. No demo downloads by itself any more, not even the newest one. The exception is **Make clips by itself while I'm away**: with that on, matches you played since the last check still download on their own.

New in 0.11.0: My matches lists the matches you already played. **Check for new matches** shows the last 8 Competitive and Premier matches Steam keeps for you, with map and date, if they are from the last 30 days. Press **Get demo** on the ones you want; nothing old downloads by itself. Matches you play from then on download on their own as before. To see more than 8, paste the share code of an older match into **Last share code**, or use **Open my match history on Steam** and download a replay there: the watched folder picks it up.

Also in 0.11.0: the app reaches Valve's match service in a new way. Before, "Valve's Game Coordinator did not answer" could show with Steam open and signed in, and no demo came down. The app now asks the way CS Demo Manager does, and if that gets no answer it introduces itself with your CS2's version, which it left out before. If Valve still does not answer, the message names a small log file that says where it stopped; there are no account details in it. An emptied share code comes back by itself when Steam does not answer.

New in 0.10.0: clips have sound. The app records what CS2 plays and nothing else, so Discord and music stay out of your clips. The demo playback bar at the bottom and CS2's own green numbers at the top right are hidden while it records. The app now records only the game's window, so Windows notifications and programs in front of CS2 stay out of the video, and it closes the Steam overlay of that CS2 so friends' messages stay out too. Frame rate counters from AMD, NVIDIA or MSI Afterburner can still show, because they draw into the game's own picture. Your own CS2 settings go back to what they were when the clips are done.

Also in 0.10.0: a new caption and a watermark. **Overlay** in the sidebar has four looks for the caption, eight animations, colours, sizes and positions, and shows them moving on a frame of your newest clip. Put your name, your own image or the CS Clipper logo on your videos as a watermark; it stays off until you pick one. **Redo the videos** on My clips makes older clips again with the new overlay, without recording them again. Text in Watch and cut has the same animations, four fonts and its own watermark switch. Captions, titles and the app's headings are now set in Finlandica Headline.

New in 0.9.2: CS2 no longer crashes with "CopyNewEntity: invalid class index" when you press **Record**. The app jumped to your moment while CS2 was still loading the demo. It now waits until CS2 says the demo has loaded, and until each jump is done. If CS2 crashes for another reason or can't play a demo, the app stops and tells you why.

New in 0.9.1: the app records only in a CS2 it opened itself, with VAC off. If CS2 is already open when you press **Record**, the app asks you to close it first. Before this version it could use an open CS2 that had a console port, without checking whether VAC was on. After the last clip it now waits for CS2 to close, and tells you if CS2 stays open.

New in 0.9.0: write on your clips. In Watch and cut, **Add text** puts a title or caption on the video. Type it, pick a colour and a size, drag it where you want it and set when it shows. **Save with text** saves a new copy with the text burned in; the original stays as it is.

New in 0.8.0: watch a clip and cut it without leaving the app. On My clips, **Watch and cut** opens the video with play, pause and a position bar. Mark the part to keep with **Start here** and **End here**, press **Save the cut**, and the kept part is saved as a new video next to the clip. The original is left alone.

New in 0.7.0: **My clips** in the sidebar shows every video the app has made, grouped by recording, with a preview frame. Play a video in your usual player, show it in Explorer, or delete a clip. Each recording now gets its own folder, named after the demo and the time.

New in 0.6.0: clips record the moment you picked. The app now waits until CS2 has loaded the demo and reached each moment before it records, where before a slow start or a long jump could leave a clip ending before the kill. Clips hide the HUD by default and keep the crosshair and kill feed; **On screen in clips** on My matches switches that. **Check for updates** sits under the version number, and **Open the videos folder** shows where the clips went. When Steam turns down the match history code, the app says whether Steam on this PC is signed in to another account.

New in 0.5.2: when a Steam check finds nothing because of a problem, the message shows in red. If the CS Clipper server cannot reach Steam, the app now says so instead of blaming your match history code.

New in 0.5.1: the Install button works on every Windows 10 and 11 PC. In 0.5.0 it copied the program but stopped at the shortcuts with a long PowerShell error; press Install again and it finishes. If a shortcut still cannot be made, the app says which one in one line, with the full text behind "Show details". The app now asks Steam through the CS Clipper server by default, so the Steam Web API key field is gone.

New in 0.5.0: CS Clipper has a new logo, on the program icon, in the app and on csclipper.com. The app looks like the site too, with the same colours and heading font. The first start offers to install it with a desktop shortcut and a Start menu entry.

New in 0.4.0: setting up is shorter. Sign in through Steam to fill in your SteamID, paste your match history code, and the app finds your latest match by itself. The Steam Web API key field goes away once the CS Clipper Steam server is live. Switch on "Make clips by itself while I'm away" and new matches turn into clips while you are away from the PC.

New in 0.3.1: recording needs no other program. When you press Record, the app opens its own CS2 in insecure mode (VAC off for that session only), records the screen while each moment plays, and closes CS2 when the clips are done. It gets ffmpeg by itself on the first recording. You add nothing to your Steam launch options; start CS2 the normal way to play. Errors from recording now show only where you record, not on My matches.

New in 0.3.0: tick moments and press Record to get the full clip, a side by side view and a 9:16 vertical cut with a caption. The Your best card on My matches ranks your moments across all your matches and records them as one montage.

Download `cs2clip-…-windows-x64.exe` below and run it. There is no installer and nothing else to download. Double click it for the app, or run it from a terminal with a command (`cs2clip --help`).

From version 0.2.0 on, the app checks this page when it starts and offers each new version with an Update button. The `.sha256` file next to the program is what it checks the download against.

The program is not signed yet, so Windows SmartScreen may say it comes from an unknown publisher. Choose "More info" and then "Run anyway" if you downloaded it from this page.

To fetch your Steam matches, Steam has to be open and signed in on the same PC. Sign in through Steam on My matches and paste your match history code; the README walks through both.
