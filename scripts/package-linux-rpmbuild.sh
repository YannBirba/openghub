#!/usr/bin/env bash
# Local RPM with rpmbuild only (no zig, no cargo-generate-rpm): binaries of
# this host (cargo build --release), same files as the cargo-generate-rpm
# package (crates/ogh-ui/Cargo.toml), device pictures included.
#   scripts/package-linux-rpmbuild.sh [release]   → dist/open-g-hub-<ver>-<release>.local.x86_64.rpm
# The pictures are Logitech files (assets/ghub): keep the package for your
# own machine.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
release=${1:-1}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
nice -n 19 cargo build --release -p ogh-agent
nice -n 19 cargo build --release -p ogh-ui
top=$root/target/rpmbuild
rm -rf "$top" && mkdir -p "$top/SPECS"
cat > "$top/SPECS/open-g-hub.spec" <<SPEC
Name: open-g-hub
Version: $version
Release: $release.local
Summary: Open G HUB: configure Logitech G mice, keyboards and webcams
License: Proprietary
Requires: libxkbcommon libxkbcommon-x11 vulkan-loader
AutoReqProv: no
%define debug_package %{nil}
%define __strip /bin/true
%description
Open G HUB (local build, device pictures included).
%install
install -Dm755 $root/target/release/ogh-ui %{buildroot}/usr/bin/ogh-ui
install -Dm755 $root/target/release/ogh-agent %{buildroot}/usr/bin/ogh-agent
mkdir -p %{buildroot}/usr/share/open-g-hub/locales %{buildroot}/usr/share/open-g-hub/assets
install -m644 $root/assets/locales/*.json %{buildroot}/usr/share/open-g-hub/locales/
cp -r $root/assets/ghub %{buildroot}/usr/share/open-g-hub/assets/
sed "s|@BIN@|/usr/bin|" $root/packaging/linux/open-g-hub.desktop | install -Dm644 /dev/stdin %{buildroot}/usr/share/applications/open-g-hub.desktop
install -Dm644 $root/packaging/linux/open-g-hub.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/open-g-hub.png
install -Dm644 $root/packaging/linux/70-open-g-hub.rules %{buildroot}/usr/lib/udev/rules.d/70-open-g-hub.rules
%post
udevadm control --reload-rules >/dev/null 2>&1 || :
udevadm trigger --subsystem-match=hidraw --subsystem-match=misc >/dev/null 2>&1 || :
%postun
udevadm control --reload-rules >/dev/null 2>&1 || :
%files
/usr/bin/ogh-ui
/usr/bin/ogh-agent
/usr/share/open-g-hub
/usr/share/applications/open-g-hub.desktop
/usr/share/icons/hicolor/256x256/apps/open-g-hub.png
/usr/lib/udev/rules.d/70-open-g-hub.rules
SPEC
nice -n 19 rpmbuild --quiet --define "_topdir $top" -bb "$top/SPECS/open-g-hub.spec"
mkdir -p dist
cp "$top"/RPMS/x86_64/*.rpm dist/
ls -1 dist/open-g-hub-"$version"-"$release".local.x86_64.rpm
