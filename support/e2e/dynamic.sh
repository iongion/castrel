#!/bin/sh
# Dynamic bitrate end to end (make e2e-dynamic): 70 s at 6000 kbit/s over RTMP into the MediaMTX of
# compose.yml; from 10 s to 40 s the link into MediaMTX is limited to RATE (default 2mbit). The rate must step
# down while the link is limited and back up once it is freed. Log: temp/e2e/dynamic-sender.log.
#
# The stream goes to the container's own address when it is reachable (Docker; rootful Podman), not the published
# loopback port: a port proxy buffers about twenty seconds of a 6000 kbit/s stream before the limit pushes back on the
# sender. Rootless Podman's container addresses are not reachable from the host, so the run refuses there.
set -eu

rate=${1:-2mbit}
smoke=${SMOKE:-target/debug/examples/broadcast_smoke}
log=temp/e2e/dynamic-sender.log
mkdir -p temp/e2e

CONTAINER=${CONTAINER:-docker}
COMPOSE=${COMPOSE:-$CONTAINER compose}
shaper() { $COMPOSE run --rm shaper "$@"; }
unthrottle() { shaper qdisc del dev eth0 ingress >/dev/null 2>&1 || true; }
fail() {
    echo "FAIL (dynamic bitrate): $*" >&2
    exit 1
}
trap unthrottle EXIT
unthrottle

container=$($COMPOSE ps -q mediamtx)
[ -n "$container" ] || fail "MediaMTX is not running; run make e2e-up"
address=$($CONTAINER inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$container")
server="rtmp://$address:1935/live"
if [ -z "$address" ] || ! curl -sf -m 2 "http://$address:9997/v3/paths/list" >/dev/null; then
    # Rootless Podman: the container's address is not reachable, and the published port's proxy absorbs the limited
    # link (the rate never has to step down), so this run can not measure anything.
    fail "MediaMTX's container address is not reachable from here (rootless Podman?): run it with Docker or rootful Podman"
fi

echo "== dynamic bitrate: 70 s at 6000 kbit/s to $server, the link limited to $rate from 10 s to 40 s"
"$smoke" 70 "$server" --key castrel-dynamic --kbps 6000 --dynamic >"$log" 2>&1 &
sender=$!
sleep 10
shaper qdisc add dev eth0 handle ffff: ingress
shaper filter add dev eth0 parent ffff: protocol all u32 match u32 0 0 police rate "$rate" burst 64k drop flowid :1
echo "   limited to $rate"
sleep 30
unthrottle
echo "   limit removed"
status=0
wait "$sender" || status=$?

grep 'Broadcast: bitrate' "$log" | sed 's/^ */   /'
grep -q 'Broadcast: bitrate .*waiting for the network' "$log" || fail "the rate never stepped down (see $log)"
grep -q 'Broadcast: bitrate .*the network kept up' "$log" || fail "the rate never stepped back up (see $log)"
[ "$status" -eq 0 ] || fail "the sender lost the link (exit $status, see $log)"
echo "PASS (dynamic bitrate)"
