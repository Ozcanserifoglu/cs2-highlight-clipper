cs2clip for Windows
===================

cs2clip-gui.exe is the desktop app. Double click it, or drag a demo onto it.
cs2clip.exe is the command line tool. Run it from a terminal: cs2clip --help

Both are plain programs with no installer. Keep them in any folder you like.

Getting your matches downloaded
-------------------------------

Open the app, go to My matches and fill in the form:

1. A Steam Web API key from https://steamcommunity.com/dev/apikey
2. Your SteamID64 (17 digits, starts with 7656119)
3. A match history authentication code from Steam Support
   (Counter-Strike 2, match history). The same page shows your
   latest share code.
4. The share code of one recent match
5. The path to boiler-writter.exe. Download it from
   https://github.com/akiver/boiler-writter/releases and keep the
   other files from its zip next to it.

Steam has to be open and signed in when you press Check for new matches.

For FACEIT, switch on "Pick up new demos from the watched folder" and press
Watch Demo in the match room. The download is picked up when it finishes.

Your settings are in %APPDATA%\cs2clip\account.toml. That file holds your
API key and authentication code, so do not share it.

Windows may warn that the program comes from an unknown publisher, because
the files are not signed. Choose "More info" and then "Run anyway" if you
trust the copy you downloaded.
