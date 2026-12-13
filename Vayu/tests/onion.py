# /// script
# requires-python = ">=3.10"
# dependencies = ["PySocks==1.7.1"]
# ///
"""Check a Vayu onion service without logging in or creating a profile."""

import re
import sys
import argparse

import socks


def challenge(host: str, proxy_port: int) -> bytes:
    """Read the relay's first frame through the local Tor service."""
    with socks.socksocket() as connection:
        connection.set_proxy(socks.SOCKS5, "127.0.0.1", proxy_port, rdns=True)
        connection.settimeout(90)
        connection.connect((host, 7000))
        with connection.makefile("rb") as stream:
            # Length includes the protocol version (6), challenge type (8) and nonce.
            header = stream.read(6)
            if header != bytes.fromhex("00 00 00 22 06 08"):
                raise SystemExit("Expected a Vayu version 6 login challenge.")
            nonce = stream.read(32)
            if len(nonce) != 32:
                raise SystemExit("Incomplete login challenge.")
            return nonce


def main() -> None:
    """Read a trusted public hostname from stdin and check two separate connections."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--socks-port", type=int, default=9050)
    args = parser.parse_args()
    if not 1 <= args.socks_port <= 65535:
        parser.error("Invalid local Tor port.")
    host = sys.stdin.readline().strip()
    if not re.fullmatch(r"[a-z2-7]{56}\.onion", host):
        raise SystemExit("Expected a v3 onion hostname on stdin.")

    try:
        if challenge(host, args.socks_port) == challenge(host, args.socks_port):
            raise SystemExit("The relay repeated its challenge.")
    except OSError as error:
        reason = getattr(error, "socket_err", None) or error
        raise SystemExit(f"Tor connection failed ({type(reason).__name__}).") from None
    print("Received two different 32-byte Vayu v6 login challenges through Tor.")


if __name__ == "__main__":
    main()
