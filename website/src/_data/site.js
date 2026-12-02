// Site-wide facts. The version is the workspace's (Cargo.toml), read at build time so the site never drifts.
import { readFileSync } from "node:fs";

const cargo = readFileSync(new URL("../../../Cargo.toml", import.meta.url), "utf8");
const version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? "0.0.0";

export default {
  name: "Castrel",
  appId: "io.github.iongion.Castrel",
  // The About dialog's own words.
  tagline: "Record your screen, a window or an area, with sound and a camera",
  description:
    "Castrel is a screencast recorder for GNOME on Wayland: the screen, a window or an area, with sound from any PipeWire device, a presenter camera and hardware encoders first.",
  url: "https://iongion.github.io/castrel",
  pathPrefix: "/castrel/",
  repo: "https://github.com/iongion/castrel",
  issues: "https://github.com/iongion/castrel/issues",
  releases: "https://github.com/iongion/castrel/releases",
  license: "GPL-3.0-or-later",
  version,
  year: new Date().getFullYear(),
};
