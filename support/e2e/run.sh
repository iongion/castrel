#!/bin/sh
# One end-to-end broadcast into the MediaMTX of compose.yml, checked from the receiving side.
#
#   support/e2e/run.sh <rtmp|srt|camera> <seconds> [broadcast_smoke options...]
#
# Streams a test picture (or `--monitor <connector>`) with the app's line builder and Broadcaster, then checks that
# MediaMTX had the path ready with H.264 and AAC tracks while it ran, and that its recording reads back as H.264 + AAC
# lasting most of the run. Exits non-zero on any failure. Logs: temp/e2e/<protocol>-*.log.
set -eu

protocol=${1:?usage: run.sh <rtmp|srt|camera> <seconds> [options]}
seconds=${2:?usage: run.sh <rtmp|srt|camera> <seconds> [options]}
shift 2

api=http://127.0.0.1:19997
smoke=${SMOKE:-target/debug/examples/broadcast_smoke}
logs=temp/e2e
mkdir -p "$logs"

case $protocol in
rtmp)
    url=rtmp://127.0.0.1:19355/live
    path=live/castrel-rtmp
    set -- "$smoke" "$seconds" "$url" --key castrel-rtmp "$@"
    ;;
srt)
    url=srt://127.0.0.1:19890
    path=live/castrel-srt
    set -- "$smoke" "$seconds" "$url" --streamid publish:live/castrel-srt --passphrase castrel-e2e-passphrase --latency 500 "$@"
    ;;
camera)
    path=live/castrel-camera
    url=rtmp://127.0.0.1:19355/$path
    local_file=$logs/camera-local.mp4
    set -- "${SMOKE:-target/debug/examples/camera_overlay_smoke}" "$seconds" test 1280 720 \
        --record "$local_file" --broadcast "$url" --placement left 50 35 --shape rounded --frame-effects "$@"
    ;;
*)
    echo "unknown test $protocol (rtmp, srt or camera)" >&2
    exit 2
    ;;
esac

fail() {
    echo "FAIL ($protocol): $*" >&2
    exit 1
}

curl -sf "$api/v3/paths/list" >/dev/null || fail "MediaMTX does not answer on $api; run make e2e-up"
[ -x "$1" ] || fail "$1 is missing; build the smoke example"

recordings=temp/e2e/recordings/$path
before=$(find "$recordings" -type f 2>/dev/null | sort | tail -n 1)

echo "== $protocol: $seconds s to $url ($path)"
"$@" >"$logs/$protocol-sender.log" 2>&1 &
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

# Read one decoded pixel with MediaMTX's own ffmpeg.
pixel() {
    ${CONTAINER:-docker} run --rm --entrypoint ffmpeg -v "$PWD/temp/e2e:/e2e:ro" \
        docker.io/bluenviron/mediamtx:1.20.0-ffmpeg -v error -ss 3 -i "/e2e/${1#temp/e2e/}" -frames:v 1 \
        -vf "format=rgb24,crop=1:1:$2" -f rawvideo -pix_fmt rgb24 - | od -An -tu1
}

# With --halo the yellow ring sits at the middle of the test picture. The moving ball may cover one point.
case " $* " in *" --halo "*)
    yellow=0
    for point in 662:360 618:360 640:382 640:338; do
        rgb=$(pixel "$file" "$point")
        echo "   halo at $point: $rgb"
        set -- $rgb
        [ "${1:-0}" -gt 90 ] && [ "${2:-0}" -gt 70 ] && [ "$1" -gt $((${3:-0} + 40)) ] && yellow=$((yellow + 1))
    done
    [ "$yellow" -ge 3 ] || fail "the halo ring is not in the recording ($yellow of 4 points yellow)"
    echo "   halo: the ring is in the recording"
    ;;
esac

if [ "$protocol" = camera ]; then
    for output in "$local_file" "$file"; do
        # A 448 × 252 tile centred on the left edge, with a 24 px margin.
        rgb=$(pixel "$output" 248:360)
        set -- $rgb
        [ "${2:-0}" -gt 150 ] && [ "${1:-255}" -lt 60 ] && [ "${3:-255}" -lt 60 ] || fail "tile pixel in $output: $rgb"
        rgb=$(pixel "$output" 500:360)
        set -- $rgb
        [ "${3:-0}" -gt 150 ] && [ "${1:-255}" -lt 60 ] && [ "${2:-255}" -lt 60 ] || fail "backdrop pixel in $output: $rgb"
        rgb=$(pixel "$output" 248:235)
        set -- $rgb
        [ "${1:-0}" -gt 170 ] && [ "${2:-0}" -gt 150 ] && [ "${3:-0}" -gt 150 ] || fail "border in $output: $rgb"
        rgb=$(pixel "$output" 248:239)
        set -- $rgb
        [ "${1:-0}" -gt 140 ] && [ "${2:-255}" -lt 90 ] && [ "${3:-255}" -lt 120 ] || fail "ring in $output: $rgb"
        rgb=$(pixel "$output" 25:235)
        set -- $rgb
        [ "${3:-0}" -gt 150 ] && [ "${2:-255}" -lt 60 ] || fail "rounded corner in $output: $rgb"
        rgb=$(pixel "$output" 248:493)
        set -- $rgb
        [ "${3:-255}" -lt 200 ] && [ "${3:-0}" -gt 40 ] && [ "${2:-255}" -lt 60 ] || fail "shadow in $output: $rgb"
        echo "   camera: rounded green tile with border, ring and shadow in $output"
    done
fi
echo "PASS ($protocol)"
