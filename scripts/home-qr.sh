#!/usr/bin/env bash
# Shows the QR code of a home server that the R1 scans under FEATURES, ROBOT, HOME SERVERS (docs/app/openai.md#home-servers):
# its role, https address, key and the SHA-256 of its certificate. The key is read from standard input, never from the
# command line, so it stays out of the shell's history.
#
#   scripts/home-qr.sh agent https://192.168.1.10:8643 homeserver.crt < hermes.key
#   scripts/home-qr.sh gateway https://192.168.1.10:8443 homeserver.crt < litellm.key
set -euo pipefail

if (( $# != 3 )) || [[ $1 != agent && $1 != gateway ]]; then
    echo "usage: $0 agent|gateway https://HOST[:PORT] CERTIFICATE.pem < KEY" >&2
    exit 1
fi
role=$1 url=$2 certificate=$3
for tool in openssl qrencode; do
    command -v "$tool" > /dev/null || { echo "missing: $tool" >&2; exit 1; }
done
[[ $url == https://* ]] || { echo "the address must be https://" >&2; exit 1; }
IFS= read -r key || [[ -n $key ]]
[[ -n $key ]] || { echo "no key on standard input" >&2; exit 1; }
pin=$(openssl x509 -in "$certificate" -noout -fingerprint -sha256 | cut -d= -f2 | tr -d ':' | tr 'A-F' 'a-f')
printf 'r1metal-endpoint 1\nrole %s\nurl %s\nkey %s\npin sha256:%s\n' "$role" "$url" "$key" "$pin" | qrencode -t ansiutf8
