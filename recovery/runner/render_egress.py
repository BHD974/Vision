"""Render an operator-reviewed nftables policy; never apply or inspect host rules."""
import argparse
import ipaddress

INTERFACES = {"sftp": "vr-sftp-host", "s3": "vr-s3-host"}


def ipv4(value):
    address = ipaddress.IPv4Address(value)
    if (
        address.is_unspecified or address.is_loopback or address.is_multicast
        or address.is_link_local or address.is_reserved
    ):
        raise ValueError("Unusable IPv4 address")
    return str(address)


def render_policy(destination, source, endpoint, port):
    if destination not in INTERFACES or type(port) is not int or not 1 <= port <= 65535:
        raise ValueError("Invalid destination or port")
    source, endpoint = ipv4(source), ipv4(endpoint)
    if source == endpoint:
        raise ValueError("Source and destination must differ")
    interface = INTERFACES[destination]
    table = "vision_recovery_" + destination
    outgoing = (
        f'iifname "{interface}" ip saddr {source} ip daddr {endpoint} '
        f'tcp dport {port}'
    )
    incoming = (
        f'oifname "{interface}" ip saddr {endpoint} ip daddr {source} '
        f'tcp sport {port} ct state established'
    )
    return f"""table inet {table} {{
    chain before_dnat {{
        type filter hook prerouting priority -150; policy accept;
        {outgoing} accept
        iifname "{interface}" drop
    }}
    chain to_host {{
        type filter hook input priority -10; policy accept;
        iifname "{interface}" drop
    }}
    chain routed {{
        type filter hook forward priority -10; policy accept;
        {outgoing} accept
        iifname "{interface}" drop
        {incoming} accept
        oifname "{interface}" drop
    }}
}}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", choices=INTERFACES)
    parser.add_argument("source", help="Dedicated routed runner IPv4")
    parser.add_argument("endpoint", help="Fixed remote repository IPv4")
    parser.add_argument("port", type=int)
    args = parser.parse_args()
    try:
        print(render_policy(args.destination, args.source, args.endpoint, args.port), end="")
    except ValueError as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
