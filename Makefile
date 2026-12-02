# Castrel: every task in one place. `make` or `make help` lists them.
#
# Two ways to build, both kept working: cargo for day-to-day work (`build`, `run`, `play`, `test-unit`), and Meson, as
# GNOME's Rust apps do, for a system install (`setup`, `compile`, `install`) and for the Flatpak. Packages, the
# website, the end-to-end broadcast tests (a MediaMTX in containers, compose.yml) and the quality checks are here too.

SHELL := /bin/sh
.DEFAULT_GOAL := help

APP_ID := io.github.iongion.Castrel
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
CARGO ?= cargo
PNPM ?= pnpm
# Containers: Docker when it is installed, else Podman (its compose runs through the Podman socket:
# `systemctl --user enable --now podman.socket` once).
CONTAINER ?= $(shell command -v docker >/dev/null 2>&1 && echo docker || echo podman)
COMPOSE ?= $(CONTAINER) compose
export CONTAINER COMPOSE

# Meson
BUILDDIR ?= _build
PREFIX ?= /usr/local
BUILDTYPE ?= release

# Flatpak
FLATPAK_MANIFEST := packaging/flatpak/$(APP_ID).yml
FLATPAK_BUILDDIR ?= build-flatpak
FLATPAK_REPO ?= temp/flatpak-repo
DIST ?= dist

# End-to-end tests: seconds per run, and the link speed for e2e-throttle / e2e-dynamic.
E2E_SECONDS ?= 20
RATE ?= 2mbit
# Who owns the recordings and packages the containers write: the user; rootless Podman maps the user to root inside.
export E2E_UID := $(if $(filter podman,$(CONTAINER)),0,$(shell id -u))
export E2E_GID := $(if $(filter podman,$(CONTAINER)),0,$(shell id -g))

# Hygiene tools, pinned, fetched by pnpm: markdown lint, spelling, copied code.
MARKDOWNLINT = $(PNPM) --reporter=silent dlx markdownlint-cli2@0.23.3
CSPELL = $(PNPM) --reporter=silent dlx cspell@9.6.2
JSCPD = $(PNPM) --reporter=silent dlx jscpd@5.4.3
DUPLICATES_TOKENS ?= 30
# Tracked and new (not ignored) files worth spelling: not the translations, lock files, vendored lists or pictures.
SPELL_FILES = git ls-files --cached --others --exclude-standard | grep -v -E '(^|/)po/|\.(svg|png)$$|Cargo\.lock|pnpm-lock|cargo-sources\.json|cspell\.json|metainfo\.xml|gresource\.xml|^LICENSE$$|^CREDITS\.md$$'

# The packaging tools, at the versions release.yml installs.
CARGO_DEB_VERSION := 3.8.0
CARGO_RPM_VERSION := 0.21.1

##@ Help

.PHONY: help
help: ## List the targets
	@awk 'BEGIN {FS = ":.*## "} \
		/^##@/ {printf "\n\033[1m%s\033[0m\n", substr($$0, 5)} \
		/^[a-zA-Z0-9_-]+:.*## / {printf "  \033[36m%-20s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)
	@echo

.PHONY: version
version: ## Print Castrel's version
	@echo $(VERSION)

##@ Setup

.PHONY: prepare
prepare: deps website/node_modules ## Check the system libraries, add rustfmt and clippy, install the website's tools
	@if command -v rustup >/dev/null; then rustup component add rustfmt clippy; fi

.PHONY: deps
deps: ## Check the build dependencies (GNOME 50 libraries, GStreamer, PipeWire, clang)
	@missing=; \
	for lib in gtk4 libadwaita-1 gstreamer-1.0 gstreamer-base-1.0 gstreamer-video-1.0 libpipewire-0.3; do \
		pkg-config --exists $$lib || missing="$$missing $$lib"; \
	done; \
	command -v clang >/dev/null || missing="$$missing clang"; \
	command -v $(CARGO) >/dev/null || missing="$$missing cargo"; \
	if [ -n "$$missing" ]; then \
		echo "Missing:$$missing"; \
		echo "Fedora: dnf install libadwaita-devel gtk4-devel gstreamer1-devel gstreamer1-plugins-base-devel pipewire-devel clang-devel"; \
		echo "Ubuntu: apt install libadwaita-1-dev libgtk-4-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libpipewire-0.3-dev libclang-dev"; \
		exit 1; \
	fi; \
	echo "Build dependencies: all found (libadwaita $$(pkg-config --modversion libadwaita-1), GStreamer $$(pkg-config --modversion gstreamer-1.0))"

.PHONY: prepare-packaging
prepare-packaging: ## Install cargo-deb and cargo-generate-rpm (the versions release.yml uses)
	$(CARGO) install --locked cargo-deb --version $(CARGO_DEB_VERSION)
	$(CARGO) install --locked cargo-generate-rpm --version $(CARGO_RPM_VERSION)

##@ Develop (cargo)

.PHONY: build
build: ## Build the app (debug)
	$(CARGO) build -p castrel

.PHONY: build-release
build-release: ## Build the app (release)
	$(CARGO) build --release --locked -p castrel

.PHONY: run
run: ## Build and run the app from the tree
	$(CARGO) run -p castrel

.PHONY: play
play: ## Rebuild and restart the play copy (temp/play/castrel, log in temp/castrel-run.log)
	@pids=$$(pgrep -x castrel || true); if [ -n "$$pids" ]; then kill $$pids; fi
	$(CARGO) build -p castrel
	@mkdir -p temp/play && cp target/debug/castrel temp/play/castrel.new && mv -f temp/play/castrel.new temp/play/castrel
	@RUST_BACKTRACE=1 nohup temp/play/castrel > temp/castrel-run.log 2>&1 &
	@echo "Play copy started; log: temp/castrel-run.log"

.PHONY: desktop-entry
desktop-entry: ## Install the desktop entry and icons for the play copy (the portals need the entry for Castrel's app id)
	@mkdir -p $(HOME)/.local/share/applications
	sed "s|^Exec=.*|Exec=$(CURDIR)/temp/play/castrel|" data/$(APP_ID).desktop \
		> $(HOME)/.local/share/applications/$(APP_ID).desktop
	install -Dm644 data/icons/hicolor/scalable/apps/$(APP_ID).svg \
		$(HOME)/.local/share/icons/hicolor/scalable/apps/$(APP_ID).svg
	install -Dm644 data/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg \
		$(HOME)/.local/share/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg
	touch $(HOME)/.local/share/icons/hicolor

##@ Quality

.PHONY: format
format: ## Format the Rust code
	$(CARGO) fmt

.PHONY: format-check
format-check: ## Check the formatting, without rewriting
	$(CARGO) fmt --check

.PHONY: lint
lint: clippy markdownlint spell ## Clippy (warnings are errors), markdownlint and spelling, no rewrites

.PHONY: clippy
clippy: ## Clippy over every target, warnings are errors
	$(CARGO) clippy --all-targets --locked -- -D warnings

.PHONY: markdownlint
markdownlint: ## The Markdown files' style (markdownlint)
	$(MARKDOWNLINT) '*.md' 'docs/**/*.md' 'crates/**/*.md' 'packaging/**/*.md'

.PHONY: spell
spell: ## Spelling of every tracked text file (cspell; new words go in cspell.json)
	$(SPELL_FILES) | $(CSPELL) --no-progress --no-summary --file-list stdin

.PHONY: duplicates
duplicates: ## Copied code in Rust and the website's scripts (jscpd, on demand, never a gate); report in temp/duplicates/
	$(JSCPD) --min-tokens $(DUPLICATES_TOKENS) --min-lines 3 --reporters json,console --output temp/duplicates \
		--format rust,javascript --ignore '**/target/**,**/node_modules/**,**/dist/**' \
		--ignore-pattern 'use [^;]*;,import [^;]*;' \
		crates support website/check-links.mjs website/eleventy.config.mjs

.PHONY: code-shape
code-shape: ## No Rust file over 700 lines (comments and imports not counted)
	python3 support/code-shape.py

.PHONY: qa
qa: ## Validate the desktop entry and AppStream metadata, versions in step, the Flatpak manifest (when the linter is installed)
	desktop-file-validate data/$(APP_ID).desktop
	appstreamcli validate --no-net --explain data/$(APP_ID).metainfo.xml
	@meson_version=$$(sed -n "s/^  version: '\(.*\)',/\1/p" meson.build); \
	if [ "$$meson_version" != "$(VERSION)" ]; then \
		echo "meson.build has version $$meson_version, Cargo.toml $(VERSION)"; exit 1; \
	fi; echo "Versions: Cargo.toml and meson.build both $(VERSION)"
	@if flatpak info org.flatpak.Builder >/dev/null 2>&1; then \
		flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest $(FLATPAK_MANIFEST); \
	else \
		echo "Flatpak manifest lint skipped: flatpak install flathub org.flatpak.Builder"; \
	fi

.PHONY: check
check: format-check lint code-shape test-unit qa website-check ## Every local gate: formatting, lints, file size, unit tests, metadata, website

##@ Tests

.PHONY: test
test: test-unit test-integration ## Every test level

.PHONY: test-unit
test-unit: ## Unit tests (no network, no containers)
	$(CARGO) test --locked

.PHONY: test-integration
test-integration: e2e-up ## End-to-end broadcasts into MediaMTX: RTMP, SRT, camera, Record While Broadcasting with a redial
	$(CARGO) build --example broadcast_smoke --example camera_overlay_smoke
	sh support/e2e/run.sh rtmp $(E2E_SECONDS) --halo
	sh support/e2e/run.sh srt $(E2E_SECONDS)
	sh support/e2e/run.sh camera $(E2E_SECONDS)
	sh support/e2e/record.sh

.PHONY: test-smoke
test-smoke: ## Record a few seconds through every installed encoder and muxer (files in temp/smoke)
	@mkdir -p temp/smoke
	$(CARGO) run --example record_smoke -- temp/smoke

##@ End-to-end broadcast tests (MediaMTX in containers, compose.yml)

.PHONY: e2e-up
e2e-up: ## Start MediaMTX (RTMP 127.0.0.1:19355, SRT 19890/udp, API 19997); recordings in temp/e2e/recordings
	@mkdir -p temp/e2e/recordings
	$(COMPOSE) up -d --wait mediamtx
	@until curl -sf http://127.0.0.1:19997/v3/paths/list >/dev/null; do sleep 0.2; done; echo "MediaMTX is up"

.PHONY: e2e-down
e2e-down: ## Stop MediaMTX
	$(COMPOSE) down

.PHONY: e2e-logs
e2e-logs: ## Follow MediaMTX's log
	$(COMPOSE) logs -f mediamtx

.PHONY: e2e-throttle
e2e-throttle: e2e-up ## Limit what reaches MediaMTX to RATE (default 2mbit), as a slow uplink
	-@$(COMPOSE) run --rm shaper qdisc del dev eth0 ingress 2>/dev/null
	$(COMPOSE) run --rm shaper qdisc add dev eth0 handle ffff: ingress
	$(COMPOSE) run --rm shaper filter add dev eth0 parent ffff: protocol all u32 match u32 0 0 \
		police rate $(RATE) burst 64k drop flowid :1
	@echo "Into MediaMTX: at most $(RATE)"

.PHONY: e2e-unthrottle
e2e-unthrottle: ## Remove the limit
	-$(COMPOSE) run --rm shaper qdisc del dev eth0 ingress
	@echo "Into MediaMTX: no limit"

.PHONY: e2e-record
e2e-record: e2e-up ## Record While Broadcasting: MediaMTX restarted mid-run; the file has no gap, the stream comes back
	$(CARGO) build --example broadcast_smoke
	sh support/e2e/record.sh

.PHONY: e2e-dynamic
e2e-dynamic: e2e-up ## Dynamic bitrate: 6000 kbit/s over RTMP, the link limited to RATE for a while, then freed
	$(CARGO) build --example broadcast_smoke
	sh support/e2e/dynamic.sh $(RATE)

##@ Meson (a system install, as GNOME apps build)

.PHONY: setup
setup: ## Configure the Meson build in BUILDDIR (PREFIX=/usr/local, BUILDTYPE=release)
	@if [ -d $(BUILDDIR) ]; then \
		meson setup --reconfigure $(BUILDDIR) --prefix=$(PREFIX) --buildtype=$(BUILDTYPE); \
	else \
		meson setup $(BUILDDIR) --prefix=$(PREFIX) --buildtype=$(BUILDTYPE); \
	fi

.PHONY: compile
compile: ## Build through Meson
	@[ -d $(BUILDDIR) ] || $(MAKE) setup
	meson compile -C $(BUILDDIR)

.PHONY: meson-test
meson-test: compile ## The Meson tests: cargo test, desktop entry and AppStream validation
	meson test -C $(BUILDDIR) --print-errorlogs

.PHONY: install
install: compile ## Install to PREFIX (DESTDIR honoured)
	meson install -C $(BUILDDIR)

.PHONY: uninstall
uninstall: ## Remove what install put in place
	ninja -C $(BUILDDIR) uninstall

##@ Packages

.PHONY: flatpak
flatpak: ## Build and install the Flatpak for this user (GNOME 50, crates vendored, offline)
	flatpak-builder --user --install --force-clean $(FLATPAK_BUILDDIR) $(FLATPAK_MANIFEST)

.PHONY: flatpak-run
flatpak-run: ## Run the installed Flatpak (the play copy is stopped first: same app id)
	@pids=$$(pgrep -x castrel || true); if [ -n "$$pids" ]; then kill $$pids; fi
	flatpak run --no-documents-portal $(APP_ID)

.PHONY: flatpak-bundle
flatpak-bundle: ## A single-file bundle in DIST, as the release attaches
	flatpak-builder --repo=$(FLATPAK_REPO) --force-clean $(FLATPAK_BUILDDIR) $(FLATPAK_MANIFEST)
	@mkdir -p $(DIST)
	flatpak build-bundle $(FLATPAK_REPO) $(DIST)/castrel-$(VERSION)-$(shell uname -m).flatpak $(APP_ID)

.PHONY: checksums
checksums: ## SHA256SUMS of the packages in DIST, as the release publishes it
	@cd $(DIST) && files=$$(ls *.flatpak *.deb *.rpm *.pkg.tar.zst 2>/dev/null); \
		test -n "$$files" || { echo "No packages in $(DIST)"; exit 1; }; \
		sha256sum -- $$files > SHA256SUMS && cat SHA256SUMS

.PHONY: flatpak-sources
flatpak-sources: ## Regenerate the Flatpak's vendored crate list after a Cargo.lock change
	python3 packaging/flatpak/cargo-sources.py Cargo.lock packaging/flatpak/cargo-sources.json

.PHONY: deb
deb: build-release ## A .deb in target/debian (cargo-deb; make prepare-packaging first)
	$(CARGO) deb -p castrel --no-build

.PHONY: rpm
rpm: build-release ## An .rpm in target/generate-rpm (cargo-generate-rpm; make prepare-packaging first)
	$(CARGO) generate-rpm -p crates/castrel

.PHONY: arch
arch: ## An Arch package in DIST, built in an archlinux container from packaging/arch/PKGBUILD
	@mkdir -p $(DIST)
	$(CONTAINER) run --rm -v "$(CURDIR)":/src:ro -v "$(CURDIR)/$(DIST)":/dist -e VERSION=$(VERSION) -e OWNER=$(E2E_UID) \
		docker.io/library/archlinux:latest sh /src/support/package-arch.sh

.PHONY: packages
packages: flatpak-bundle deb rpm arch ## Every package the release attaches

##@ Website and documentation

website/node_modules: website/package.json website/pnpm-lock.yaml
	$(PNPM) --dir website install --frozen-lockfile
	@touch $@

.PHONY: website
website: website/node_modules ## Build the website into website/dist
	$(PNPM) --dir website build

.PHONY: website-dev
website-dev: website/node_modules ## Preview the website at http://localhost:8088/castrel/, reloading on every change
	$(PNPM) --dir website dev

.PHONY: website-check
website-check: website/node_modules ## Build the website and check its internal links
	$(PNPM) --dir website check

.PHONY: screenshots
screenshots: build ## Retake the page pictures of the website and README (Xvfb, xdotool, ImageMagick, dbus-run-session)
	cargo build --example region_look
	sh support/screenshots.sh

.PHONY: docs
docs: website ## The website and the Rust API docs (target/doc)
	$(CARGO) doc --no-deps --workspace

##@ Clean

.PHONY: clean
clean: ## Remove the Meson, Flatpak, website and e2e outputs
	rm -rf $(BUILDDIR) $(FLATPAK_BUILDDIR) $(FLATPAK_REPO) $(DIST) website/dist temp/e2e temp/smoke

.PHONY: distclean
distclean: clean ## Also cargo's target, the Flatpak cache and the website's node_modules
	$(CARGO) clean
	rm -rf .flatpak-builder website/node_modules
