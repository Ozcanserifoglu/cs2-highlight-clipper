New in 0.3.0: the app records the clips. Tick moments and press Record: CS2 plays each one while OBS records it, and ffmpeg makes the full clip, a side by side view and a 9:16 vertical cut with a caption. The Your best card on My matches ranks your moments across all your matches and records them as one montage. You need OBS 28 or newer with its WebSocket server on, CS2 started with `-netconport 2121`, and ffmpeg. The README explains each step.

Download `cs2clip-…-windows-x64.exe` below and run it. There is no installer and nothing else to download. Double click it for the app, or run it from a terminal with a command (`cs2clip --help`).

From version 0.2.0 on, the app checks this page when it starts and offers each new version with an Update button. The `.sha256` file next to the program is what it checks the download against.

The program is not signed yet, so Windows SmartScreen may say it comes from an unknown publisher. Choose "More info" and then "Run anyway" if you downloaded it from this page.

To fetch your Steam matches, Steam has to be open and signed in on the same PC. See the README for the four values the My matches screen asks for.
