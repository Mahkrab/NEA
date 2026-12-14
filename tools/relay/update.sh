#!/usr/bin/env bash
# Send only the committed relay sources. No Git credentials are needed on the Pi.
set -euo pipefail
cd "$(dirname "$0")/../.."
revision=$(git rev-parse --verify HEAD)
echo "Updating pi from $revision. Restarting the relay clears its queue and receipts."

# Extract into a fresh directory so deleted files cannot survive an update.
# Refresh timestamps so Cargo also rebuilds the package on a downgrade.
git archive --mtime=now "$revision" rust-toolchain.toml Vayu/{Cargo.toml,Cargo.lock,src} tools/relay |
    ssh pi 'set -eu
        umask 077
        work=$(mktemp -d)
        trap "rm -r -- $work" EXIT
        cd "$work"
        tar -xf -
        sh tools/relay/deploy.sh'
