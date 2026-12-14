"""Sample the Pi's Vayu sockets and journal without printing addresses or log contents."""

import time
import argparse
import subprocess


def output(*command: str) -> str:
    """Fail on command errors so a missing tool cannot look like an empty result."""
    return subprocess.check_output(command, text=True)


def observe(seconds: int) -> None:
    """Count distinct TCP peers on the relay port during a controlled exchange."""
    service = "vayu-relay.service"
    output("systemctl", "--user", "is-active", service)
    started = int(time.time())
    deadline = time.monotonic() + seconds
    peers = set()
    peak = 0
    print("Watching the relay. Start the exchange now.", flush=True)
    while time.monotonic() < deadline:
        rows = output("ss", "-Htn", "state", "established", "( sport = :7000 )").splitlines()
        # The final column includes the peer port, so two loopback clients are distinct.
        peers.update(row.split()[-1] for row in rows)
        peak = max(peak, len(rows))
        time.sleep(0.2)

    journal = output("journalctl", "--user", "-u", service, "--since", f"@{started}", "--quiet", "--no-pager", "-o", "cat")
    print(f"Distinct peer endpoints {len(peers)}, peak connections {peak}, journal lines {len(journal.splitlines())}")
    if not peers:
        raise SystemExit("No relay connections observed. Repeat during the exchange.")
    if any(not peer.startswith("127.0.0.1:") for peer in peers):
        raise SystemExit("Unexpected peer outside IPv4 loopback. Check the relay on the Pi.")
    print("All sampled peers used 127.0.0.1.")
    if journal:
        raise SystemExit("Review the new relay journal entries privately on the Pi.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seconds", type=int, nargs="?", default=120)
    args = parser.parse_args()
    if args.seconds < 1:
        parser.error("Choose a positive observation period in seconds.")
    observe(args.seconds)
