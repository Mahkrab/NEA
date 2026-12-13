#!/bin/sh
# Install the user services on the relay host. Supply trusted, native binaries.
set -eu
umask 077

if [ "$#" -lt 2 ] || [ "$#" -gt 3 ]; then
    echo "Usage: $0 VAYU_BINARY TOR_BINARY [LIBEVENT_SO_7]" >&2
    exit 2
fi

here=$(dirname "$0")
app="$HOME/.local/opt/vayu-relay"
state="$HOME/.local/share/vayu-relay"
units="$HOME/.config/systemd/user"

# Never replace a live binary or discard messages during an update.
if systemctl --user is-active --quiet vayu-relay.service vayu-onion.service; then
    echo "Vayu is running. Stop both services only when the in-memory queue can be lost." >&2
    exit 1
fi

mkdir -p "$app/lib" "$state" "$units"
install -m 700 "$1" "$app/vayu"
install -m 700 "$2" "$app/tor"
if [ "$#" -eq 3 ]; then
    install -m 600 "$3" "$app/lib/libevent-2.1.so.7"
fi

# Tor creates the service identity here on first start. Keep it across upgrades.
cat > "$app/torrc" <<CONFIG
DataDirectory "$state/tor"
SocksPort 0
SafeLogging 1
HiddenServiceDir "$state/onion"
HiddenServicePort 7000 127.0.0.1:7000
CONFIG

"$app/vayu" --help > /dev/null
LD_LIBRARY_PATH="$app/lib" "$app/tor" --verify-config -f "$app/torrc"
install -m 600 "$here/vayu-relay.service" "$here/vayu-onion.service" "$units/"
systemctl --user daemon-reload
loginctl enable-linger "$(id -un)"
systemctl --user enable --now vayu-relay.service vayu-onion.service
