#!/bin/sh
# The pictures of Castrel's pages on the website and in the README, from the real app (target/debug/castrel) on a
# virtual X server with its own D-Bus session and a throwaway home, in the light and the dark style:
# website/src/static/img/<page>-<light|dark>.png. `make screenshots` builds the app first.
# Needs Xvfb, xdotool, ImageMagick's import, dbus-run-session and pipewire. The throwaway home keeps personal paths
# out of the Log page and the user's settings and keyring out of every page; a private PipeWire keeps the devices out.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${OUT:-$ROOT/website/src/static/img}
BIN=${BIN:-$ROOT/target/debug/castrel}
SCREEN=${SCREEN:-:97}
APP_PATH=/io/github/iongion/Castrel/window/1

# Inside the D-Bus session: start Castrel, then walk the pages.
if [ "${1:-}" = "--shoot" ]; then
    style=$2
    # A fresh keyring of its own, unlocked and empty, so the Broadcast page loads no secret and asks for nothing.
    printf castrel | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1 || true
    "$BIN" > "$HOME/castrel.log" 2>&1 &
    app=$!
    # Start waits for the encoder test; the pages are shown once it is over.
    for _ in $(seq 60); do
        grep -q 'Video encoders (test encode)' "$HOME/castrel.log" 2>/dev/null && break
        sleep 1
    done
    sleep 4
    shoot() { import -window root "$OUT/$1-$style.png"; }
    page() { xdotool mousemove 90 "$1" click 1; sleep 1; }
    action() {
        gdbus call --session --dest io.github.iongion.Castrel --object-path "$APP_PATH" \
            --method org.gtk.Actions.Activate "$1" '[]' '{}' >/dev/null
        sleep 1
    }
    page 77
    shoot screencast
    xdotool mousemove 700 400 click --repeat 15 5
    sleep 1
    shoot screencast-more
    page 121
    shoot broadcast
    page 165
    shoot screenshot
    page 209
    shoot camera
    xdotool mousemove 1150 400 click --repeat 30 5
    sleep 1
    shoot camera-look
    page 253
    shoot log
    page 297
    shoot general
    page 77
    action about
    shoot about
    xdotool key Escape
    action shortcuts
    shoot shortcuts
    kill "$app"
    wait "$app" 2>/dev/null || true
    # The region screenshot with marks, over the Screencast page just taken (examples/region_look.rs).
    "$ROOT/target/debug/examples/region_look" "$OUT/region-$style.png" "$style" >/dev/null 2>&1 \
        || echo "region_look: no picture for $style" >&2
    exit 0
fi

for style in light dark; do
    home=$(mktemp -d -t castrel-look.XXXXXX)
    # Its own runtime folder, so nothing reaches the user's keyring or PipeWire.
    mkdir -m 700 "$home/run"
    # A PipeWire of its own with neutral devices, so the pages never list this machine's microphones and cameras.
    cat > "$home/pipewire.conf" <<'EOF'
context.properties = { core.daemon = true core.name = pipewire-0 support.dbus = false }
context.spa-libs = {
    audio.convert.* = audioconvert/libspa-audioconvert
    support.*       = support/libspa-support
}
context.modules = [
    { name = libpipewire-module-protocol-native }
    { name = libpipewire-module-metadata }
    { name = libpipewire-module-spa-node-factory }
    { name = libpipewire-module-client-node }
    { name = libpipewire-module-adapter }
    { name = libpipewire-module-access }
]
context.objects = [
    { factory = adapter args = { factory.name = support.null-audio-sink node.name = microphone
        node.description = Microphone media.class = Audio/Source audio.position = [ FL FR ] } }
    { factory = adapter args = { factory.name = support.null-audio-sink node.name = speakers
        node.description = Speakers media.class = Audio/Sink audio.position = [ FL FR ] } }
]
EOF
    PIPEWIRE_RUNTIME_DIR="$home/run" pipewire -c "$home/pipewire.conf" >"$home/pipewire.log" 2>&1 &
    pipewire=$!
    sleep 1
    # A camera with one fixed mode (YUY2 1280×720, 30 fps), as a webcam lists them.
    PIPEWIRE_RUNTIME_DIR="$home/run" gst-launch-1.0 -q videotestsrc is-live=true \
        ! video/x-raw,format=YUY2,width=1280,height=720,framerate=30/1 \
        ! pipewiresink mode=provide stream-properties="props,media.class=Video/Source,node.description=Camera" \
        >"$home/camera.log" 2>&1 &
    camera=$!
    # GStreamer without its V4L2 and libcamera plugins, so cameras come only from that PipeWire.
    mkdir "$home/gst"
    for plugin in "$(pkg-config --variable=pluginsdir gstreamer-1.0)"/*.so; do
        case $(basename "$plugin") in libgstvideo4linux2.so | libgstlibcamera.so | libgstuvch264.so) continue ;; esac
        ln -s "$plugin" "$home/gst/"
    done
    # The desktop entry the portal registry needs, and no status icon (the private session has no tray).
    mkdir -p "$home/.local/share/applications" "$home/.config/castrel"
    sed "s|^Exec=.*|Exec=$BIN|" "$ROOT/data/io.github.iongion.Castrel.desktop" \
        > "$home/.local/share/applications/io.github.iongion.Castrel.desktop"
    printf '[castrel]\ncheckBoxShowInSystray=false\n' > "$home/.config/castrel/castrel.ini"
    # The app icon, as an install puts it (About shows it).
    mkdir -p "$home/.local/share/icons"
    cp -r "$ROOT/data/icons/hicolor" "$home/.local/share/icons/"
    # GNOME's own look (blue accent), whatever the distribution's defaults are.
    mkdir -p "$home/.config/glib-2.0/settings"
    printf "[org/gnome/desktop/interface]\naccent-color='blue'\n" > "$home/.config/glib-2.0/settings/keyfile"
    # A session bus with every service except the keyring: no prompt, no secret read.
    mkdir "$home/services"
    for service in /usr/share/dbus-1/services/*.service; do
        case $(basename "$service") in *secrets* | *keyring*) continue ;; esac
        ln -s "$service" "$home/services/"
    done
    cat > "$home/session.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir=$home/run</listen>
  <auth>EXTERNAL</auth>
  <servicedir>$home/services</servicedir>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
EOF
    Xvfb "$SCREEN" -screen 0 1200x720x24 -nolisten tcp >/dev/null 2>&1 &
    xvfb=$!
    sleep 1
    # No settings portal: the keyfile's accent and the style asked for.
    env -i PATH="$PATH" HOME="$home" XDG_RUNTIME_DIR="$home/run" PIPEWIRE_RUNTIME_DIR="$home/run" \
        GST_PLUGIN_SYSTEM_PATH_1_0="$home/gst" GST_REGISTRY_1_0="$home/gst-registry.bin" \
        LANG=en_US.UTF-8 DISPLAY="$SCREEN" GDK_BACKEND=x11 ADW_DISABLE_PORTAL=1 ADW_DEBUG_COLOR_SCHEME="prefer-$style" \
        GSETTINGS_BACKEND=keyfile GTK_A11Y=none OUT="$OUT" BIN="$BIN" \
        dbus-run-session --config-file="$home/session.conf" -- sh "$0" --shoot "$style"
    kill "$xvfb" "$camera" "$pipewire"
    wait "$xvfb" "$camera" "$pipewire" 2>/dev/null || true
    rm -rf "$home"
done
echo "Pages saved in $OUT"
