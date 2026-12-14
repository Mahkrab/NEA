#!/bin/sh
# Run on the Pi from the extracted source tree. Leave Tor and its identity alone.
set -eu
umask 077
cache="$HOME/.cache/vayu-build"
app="$HOME/.local/opt/vayu-relay"
unit="$HOME/.config/systemd/user/vayu-relay.service"
service=vayu-relay.service
mkdir -p "$cache"
exec 9>"$cache/update.lock"
flock -n 9 || { echo "Another update is running." >&2; exit 1; }

# Use the Pi's private build tools when present, or its normal Rust installation.
if [ -x "$cache/cargo/bin/cargo" ]; then
    export CARGO_HOME="$cache/cargo" RUSTUP_HOME="$cache/rustup"
    export PATH="$CARGO_HOME/bin:$PATH"
fi
sqlite="$cache/sqlite/usr/lib/aarch64-linux-gnu"
if [ -e "$sqlite/libsqlite3.so" ]; then
    export SQLITE3_LIB_DIR="$sqlite"
fi
export CARGO_TARGET_DIR="$cache/target"
cargo build --locked --release --no-default-features --bin vayud --manifest-path Vayu/Cargo.toml
binary="$CARGO_TARGET_DIR/release/vayud"
"$binary" --help | grep -Fq 'vayud [--port PORT]'

pid=$(systemctl --user show "$service" -p MainPID --value)
current=$(readlink "/proc/$pid/exe")
case "$current" in
    "$app/vayu"|"$app/vayud") ;;
    *) echo "Unexpected relay executable. Check the existing service." >&2; exit 1 ;;
esac
if [ "$current" = "$app/vayud" ] && cmp -s "$binary" "$current" && cmp -s tools/relay/vayu-relay.service "$unit"; then
    echo "Already running this build. No restart needed."
    exit 0
fi

connections=$(ss -ntH state established "sport = :7000")
if [ -n "$connections" ]; then
    echo "The relay has connected clients. Try again when they disconnect." >&2
    exit 1
fi

backups="$HOME/.local/state/vayu-backups"
mkdir -p "$backups"
backup=$(mktemp -d "$backups/relay.XXXXXXXX")
cp -p "$current" "$unit" "$backup/"
echo "Previous executable and unit saved in $backup"

# Rename staged files on the same filesystem. The running process can keep
# using its original executable right up to the systemd restart.
install -m 700 "$binary" "$app/vayud.new"
install -m 600 tools/relay/vayu-relay.service "$unit.new"

# The shell calls this through the exit and signal traps below.
# shellcheck disable=SC2329
rollback() {
    trap - EXIT HUP INT TERM
    echo "Update failed. Restoring the previous relay." >&2
    install -m 700 "$backup/${current##*/}" "$app/restore.new"
    mv "$app/restore.new" "$current"
    install -m 600 "$backup/vayu-relay.service" "$unit"
    systemctl --user daemon-reload
    systemctl --user restart "$service"
    exit 1
}
trap 'rollback' EXIT HUP INT TERM
mv "$app/vayud.new" "$app/vayud"
mv "$unit.new" "$unit"
systemctl --user daemon-reload
systemctl --user restart "$service"

# An active unit alone doesn't prove that this process bound the loopback port.
for _ in 1 2 3 4 5; do
    pid=$(systemctl --user show "$service" -p MainPID --value)
    if [ "$(readlink "/proc/$pid/exe")" = "$app/vayud" ] &&
        ss -lntpH "sport = :7000" | grep -F '127.0.0.1:7000 ' | grep -Fq "pid=$pid,"; then
        trap - EXIT HUP INT TERM
        echo "vayud is listening on 127.0.0.1:7000."
        exit 0
    fi
    sleep 1
done
exit 1
