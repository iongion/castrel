#!/bin/sh
# Record While Broadcasting end to end (make e2e-record): 40 s of a test picture recorded to temp/e2e/record.mp4 and
# broadcast over RTMP to the MediaMTX of compose.yml, which is restarted at 12 s. The broadcast must redial
# and come back while the recording goes on without a gap. Logs: temp/e2e/record-*.
set -eu

COMPOSE=${COMPOSE:-${CONTAINER:-docker} compose}

seconds=40
smoke=${SMOKE:-target/debug/examples/broadcast_smoke}
logs=temp/e2e
file=$logs/record.mp4
recordings=$logs/recordings/live/castrel-record
mkdir -p "$logs"
rm -f "$file"

fail() {
    echo "FAIL (record while broadcasting): $*" >&2
    exit 1
}

echo "== record while broadcasting: $seconds s, MediaMTX restarted at 12 s"
"$smoke" "$seconds" rtmp://127.0.0.1:19355/live --key castrel-record --record "$file" >"$logs/record-sender.log" 2>&1 &
sender=$!
sleep 12
# Rootless Podman fails to restart it (its network process can not be killed) and leaves it stopped: start it again.
if ! $COMPOSE restart mediamtx >/dev/null 2>&1; then
    $COMPOSE up -d --wait mediamtx >/dev/null 2>&1 || fail "MediaMTX did not come back after its restart"
fi
restarted=$(date +%s)
echo "   MediaMTX restarted"
status=0
wait "$sender" || status=$?

grep -E 'reconnecting in|live to|recording stopped|verdict' "$logs/record-sender.log" | sed 's/^ */   sender: /'
grep -q 'reconnecting in' "$logs/record-sender.log" || fail "the broadcast never noticed the lost link"
[ "$status" -eq 0 ] || fail "the broadcast was not back up at the end, or the recording failed (exit $status)"

gst-discoverer-1.0 "$file" >"$logs/record-recording.txt" 2>&1 || fail "gst-discoverer can not read $file"
duration=$(sed -n 's/^ *Duration: \([0-9]*\):\([0-9]*\):\([0-9]*\).*/\1 \2 \3/p' "$logs/record-recording.txt" |
    awk '{ print $1 * 3600 + $2 * 60 + $3 }')
[ "${duration:-0}" -ge $((seconds - 3)) ] || fail "the recording lasts ${duration:-0} s of $seconds s: it has a gap"
echo "   recording: $file, $duration s of $seconds, no gap"

after=0
for recorded in "$recordings"/*; do
    [ -f "$recorded" ] && [ "$(stat -c %Y "$recorded")" -ge "$restarted" ] && after=$((after + 1))
done
[ "$after" -ge 1 ] || fail "MediaMTX received nothing after its restart"
echo "   receiver: the stream came back after the restart"
echo "PASS (record while broadcasting)"
