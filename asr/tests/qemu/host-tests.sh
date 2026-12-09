#!/usr/bin/env bash
# The host side of the smoke test: waits for the guest's server to come up
# through qemu's user-net port forward (host 127.0.0.1:18080 -> guest 8080),
# then exercises the OpenAI-compatible endpoints the firmware's transcription
# client uses. Run it while qemu runs; the guest idles until you stop it.
set -euo pipefail

BASE=${BASE:-http://127.0.0.1:18080}
WAV=${1:-test.wav}
SILENCE=${2:-silence.wav}

# The guest transcribes its test file before it serves; under emulation that is
# minutes, so wait generously.
wait_for() {
    local what=$1 deadline=$(( $(date +%s) + ${2:-3600} )) path=$3
    while (( $(date +%s) < deadline )); do
        local body
        body=$(curl -s -f -m 10 "$BASE$path" 2> /dev/null) && { echo "$what: $body"; return 0; }
        sleep 15
    done
    echo "$what never came up" >&2
    return 1
}

wait_for HEALTH 3600 /health
wait_for READY 1800 /ready
echo "MODELS: $(curl -s -m 10 "$BASE/v1/models")"
echo "TRANSCRIBE: $(curl -s -m 3600 -w '\nHTTP %{http_code}' -F "file=@$WAV" "$BASE/v1/audio/transcriptions")"
echo "SILENCE:    $(curl -s -m 3600 -w '\nHTTP %{http_code}' -F "file=@$SILENCE" "$BASE/v1/audio/transcriptions")"
echo "HOST-TESTS-DONE"