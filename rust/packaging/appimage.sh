#!/usr/bin/env bash
# Builds pingnoo-renew-x86_64.AppImage in the repo root. Re-runnable.
set -euo pipefail

# appimagetool 1.9.1, x86_64 asset. Pinned to a numbered release: the
# `continuous` tag is rebuilt upstream, which invalidates any checksum.
tool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
tool_url=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/../.." && pwd)
build_dir=$repo_root/build/appimage
appdir=$build_dir/AppDir
tool=$build_dir/appimagetool-x86_64.AppImage
output=$repo_root/pingnoo-renew-x86_64.AppImage

die() {
	echo "appimage.sh: $*" >&2
	exit 1
}

mkdir -p "$build_dir"

echo "==> cargo build --release"
(cd "$repo_root/rust" && cargo build --release) || die "cargo build --release failed"

# Rebuild the AppDir from scratch so a stale binary can never be packaged.
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" \
	"$appdir/usr/share/applications" \
	"$appdir/usr/share/icons/hicolor/256x256/apps"
install -m 0755 "$repo_root/rust/target/release/pingnoo-renew" "$appdir/usr/bin/pingnoo-renew"
install -m 0644 "$script_dir/pingnoo-renew.desktop" "$appdir/usr/share/applications/pingnoo-renew.desktop"
install -m 0644 "$script_dir/pingnoo-renew.desktop" "$appdir/pingnoo-renew.desktop"
install -m 0644 "$script_dir/pingnoo-renew.png" "$appdir/usr/share/icons/hicolor/256x256/apps/pingnoo-renew.png"
install -m 0644 "$script_dir/pingnoo-renew.png" "$appdir/pingnoo-renew.png"
install -m 0644 "$script_dir/pingnoo-renew.png" "$appdir/.DirIcon"

cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
exec "$(dirname "$0")/usr/bin/pingnoo-renew" "$@"
EOF
chmod 0755 "$appdir/AppRun"

if [ ! -f "$tool" ]; then
	echo "==> downloading appimagetool"
	curl -fL --retry 3 -o "$tool.part" "$tool_url" || die "download of appimagetool failed"
	mv "$tool.part" "$tool"
fi
# A bad download must not survive: the next run would skip the download and fail here again.
if ! echo "$tool_sha256  $tool" | sha256sum -c --status -; then
	rm -f "$tool"
	die "appimagetool sha256 mismatch"
fi
chmod +x "$tool"

echo "==> appimagetool"
# Build beside the final name, so a failed build leaves the last good AppImage in place.
tmp_output=$build_dir/pingnoo-renew-x86_64.tmp.AppImage
rm -f "$tmp_output"
(cd "$build_dir" && ARCH=x86_64 ./appimagetool-x86_64.AppImage AppDir pingnoo-renew-x86_64.tmp.AppImage) ||
	die "appimagetool failed"
mv -f "$tmp_output" "$output"

echo "==> wrote $output"
