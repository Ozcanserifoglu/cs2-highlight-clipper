CS Clipper, <https://csclipper.com>.

New in 0.5.0: the app looks like csclipper.com, with the same colours, logo and heading font. The first start offers to install it with a desktop shortcut and a Start menu entry.

New in 0.4.1: a new logo. The program icon and the app's sidebar show it, as does csclipper.com. The app also takes on the site's colours, and on first start it offers to install itself with desktop and Start menu shortcuts.

New in 0.4.0: setting up is shorter. Sign in through Steam to fill in your SteamID, paste your match history code, and the app finds your latest match by itself. The Steam Web API key field goes away once the CS Clipper Steam server is live. Switch on "Make clips by itself while I'm away" and new matches turn into clips while you are away from the PC.

New in 0.3.1: recording needs no other program. When you press Record, the app opens its own CS2 in insecure mode (VAC off for that session only), records the screen while each moment plays, and closes CS2 when the clips are done. It gets ffmpeg by itself on the first recording. You add nothing to your Steam launch options; start CS2 the normal way to play. Errors from recording now show only where you record, not on My matches.

New in 0.3.0: tick moments and press Record to get the full clip, a side by side view and a 9:16 vertical cut with a caption. The Your best card on My matches ranks your moments across all your matches and records them as one montage.

Download `cs2clip-…-windows-x64.exe` below and run it. There is no installer and nothing else to download. Double click it for the app, or run it from a terminal with a command (`cs2clip --help`).

From version 0.2.0 on, the app checks this page when it starts and offers each new version with an Update button. The `.sha256` file next to the program is what it checks the download against.

The program is not signed yet, so Windows SmartScreen may say it comes from an unknown publisher. Choose "More info" and then "Run anyway" if you downloaded it from this page.

To fetch your Steam matches, Steam has to be open and signed in on the same PC. See the README for the four values the My matches screen asks for.
