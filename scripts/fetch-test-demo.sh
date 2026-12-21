#!/usr/bin/env sh
# Downloads a public CS2 matchmaking demo (de_mirage, ~60 MB) from the
# demoparser project (MIT licence) for local testing. Not committed to git.
set -eu
mkdir -p demos
URL="https://raw.githubusercontent.com/LaihoE/demoparser/main/src/parser/test_demo.dem"
if [ ! -f demos/test_demo.dem ]; then
  curl -fL --retry 3 -o demos/test_demo.dem "$URL"
fi
ls -l demos/test_demo.dem
