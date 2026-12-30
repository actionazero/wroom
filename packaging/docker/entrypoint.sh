#!/bin/sh
set -eu
mkdir -p "${XDG_DATA_HOME:-/data}/wroom/workspace"
# Headless X server for WebKitGTK; Wroom runs its scheduler, API and PWA in --background mode.
exec xvfb-run -a /usr/bin/wroom --background "$@"
