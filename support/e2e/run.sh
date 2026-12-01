#!/bin/sh
# One end-to-end broadcast into the MediaMTX of compose.yml, checked from the receiving side.
#
#   support/e2e/run.sh <rtmp|srt> <seconds> [broadcast_smoke options...]
#
# Streams a test picture (or `--monitor <connector>`) with the app's line builder and Broadcaster, then checks that
# MediaMTX had the path ready with H.264 and AAC tracks while it ran, and that its recording reads back as H.264 + AAC
# lasting most of the run. Exits non-zero on any failure. Logs: temp/e2e/<protocol>-*.log.
set -eu

protocol=${1:?usage: run.sh <rtmp|srt> <seconds> [options]}
seconds=${2:?usage: run.sh <rtmp|srt> <seconds> [options]}
shift 2

api=http://127.0.0.1:19997
smoke=${SMOKE:-target/debug/examples/broadcast_smoke}
logs=temp/e2e
mkdir -p "$logs"

case $protocol in
rtmp)
    url=rtmp://127.0.0.1:19355/live
    path=live/castrel-rtmp
    set -- --key castrel-rtmp "$@"
    ;;
srt)
    url=srt://127.0.0.1:19890
    path=live/castrel-srt
    set -- --streamid publish:live/castrel-srt --passphrase castrel-e2e-passphrase --latency 500 "$@"
    ;;
*)
    echo "unknown protocol $protocol (rtmp or srt)" >&2
    exit 2
    ;;
esac

fail() {
    echo "FAIL ($protocol): $*" >&2
    exit 1
}

curl -sf "$api/v3/paths/list" >/dev/null || fail "MediaMTX does not answer on $api; run make e2e-up"
[ -x "$smoke" ] || fail "$smoke is missing; run cargo build --example broadcast_smoke"

recordings=temp/e2e/recordings/$path
before=$(find "$recordings" -type f 2>/dev/null | sort | tail -n 1)

echo "== $protocol: $seconds s to $url ($path)"
"$smoke" "$seconds" "$url" "$@" >"$logs/$protocol-sender.log" 2>&1 &
sender=$!

# Halfway through, the receiver must have the path ready with both tracks.
sleep $((seconds / 2 + 1))
curl -sf "$api/v3/paths/get/$path" >"$logs/$protocol-path.json" || fail "MediaMTX has no path $path mid-run"
python3 - "$logs/$protocol-path.json" <<'PY' || fail "the path is not ready with H.264 and AAC (see $logs/$protocol-path.json)"
import json, sys
path = json.load(open(sys.argv[1]))
tracks = path.get("tracks") or [t.get("codec", "") for t in path.get("tracks2", [])]
print(f"   receiver: ready={path.get('ready')} tracks={tracks} bytesReceived={path.get('bytesReceived')}")
sys.exit(0 if path.get("ready") and "H264" in tracks and any("MPEG-4 Audio" in t or "AAC" in t for t in tracks) else 1)
PY

status=0
wait "$sender" || status=$?
tail -n 3 "$logs/$protocol-sender.log" | sed 's/^/   sender: /'
[ "$status" -eq 0 ] || fail "the sender did not hold the link (exit $status, see $logs/$protocol-sender.log)"

# The recording closes when the publisher leaves.
sleep 2
file=$(find "$recordings" -type f 2>/dev/null | sort | tail -n 1)
[ -n "$file" ] && [ "$file" != "$before" ] || fail "MediaMTX recorded nothing under $recordings"
gst-discoverer-1.0 "$file" >"$logs/$protocol-recording.txt" 2>&1 || fail "gst-discoverer can not read $file"
grep -q 'H.264' "$logs/$protocol-recording.txt" || fail "the recording has no H.264 video"
grep -q 'AAC' "$logs/$protocol-recording.txt" || fail "the recording has no AAC audio"
duration=$(sed -n 's/^ *Duration: \([0-9]*\):\([0-9]*\):\([0-9]*\).*/\1 \2 \3/p' "$logs/$protocol-recording.txt" |
    awk '{ print $1 * 3600 + $2 * 60 + $3 }')
[ "${duration:-0}" -ge $((seconds * 6 / 10)) ] || fail "the recording lasts ${duration:-0} s of a $seconds s run"
echo "   recording: $file, $duration s, H.264 + AAC"

# With --halo the yellow ring sits at the middle of the test picture: read four points on it back from the recording
# (MediaMTX's image's own ffmpeg). The moving ball may cover one of them.
case " $* " in *" --halo "*)
    yellow=0
    for point in 662:360 618:360 640:382 640:338; do
        rgb=$(${CONTAINER:-docker} run --rm --entrypoint ffmpeg -v "$PWD/temp/e2e:/e2e:ro" \
            docker.io/bluenviron/mediamtx:1.20.0-ffmpeg -v error -ss 3 -i "/e2e/${file#temp/e2e/}" -frames:v 1 \
            -vf "format=rgb24,crop=1:1:$point" -f rawvideo -pix_fmt rgb24 - | od -An -tu1)
        echo "   halo at $point: $rgb"
        set -- $rgb
        [ "${1:-0}" -gt 90 ] && [ "${2:-0}" -gt 70 ] && [ "$1" -gt $((${3:-0} + 40)) ] && yellow=$((yellow + 1))
    done
    [ "$yellow" -ge 3 ] || fail "the halo ring is not in the recording ($yellow of 4 points yellow)"
    echo "   halo: the ring is in the recording"
    ;;
esac
echo "PASS ($protocol)"
