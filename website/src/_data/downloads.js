// The download cards: one per package format the release workflow attaches (.github/workflows/release.yml), with the
// file names its builds produce, for the version in Cargo.toml. The site deploys with a release, so the links resolve.
import site from "./site.js";

const v = site.version;
const base = `${site.releases}/download/v${v}`;

const packages = [
  {
    id: "flatpak",
    format: ".flatpak",
    title: "Flatpak",
    logos: ["flatpak"],
    meta: "Any distribution · GNOME 50 runtime",
    file: `castrel-${v}-x86_64.flatpak`,
    arm: `castrel-${v}-aarch64.flatpak`,
    guide: "/install/#flatpak",
  },
  {
    id: "deb",
    format: ".deb",
    title: "Ubuntu and Debian",
    logos: ["ubuntu", "debian"],
    meta: "Ubuntu 26.04+ · Debian testing",
    file: `castrel_${v}-1_amd64.deb`,
    arm: `castrel_${v}-1_arm64.deb`,
    guide: "/install/#ubuntu",
  },
  {
    id: "rpm",
    format: ".rpm",
    title: "Fedora",
    logos: ["fedora"],
    meta: "Fedora 44+",
    file: `castrel-${v}-1.x86_64.rpm`,
    arm: `castrel-${v}-1.aarch64.rpm`,
    guide: "/install/#fedora",
  },
  {
    id: "arch",
    format: ".pkg.tar.zst",
    title: "Arch Linux",
    logos: ["archlinux"],
    meta: "pacman -U",
    file: `castrel-${v}-1-x86_64.pkg.tar.zst`,
    arm: `castrel-${v}-1-aarch64.pkg.tar.zst`,
    guide: "/install/#arch",
  },
];

export default {
  // The card shown as the visitor's before (or without) detection.
  fallback: "flatpak",
  arch: "x86_64",
  checksums: `${base}/SHA256SUMS`,
  packages: packages.map((pkg) => ({ ...pkg, url: `${base}/${pkg.file}`, armUrl: `${base}/${pkg.arm}` })),
};
