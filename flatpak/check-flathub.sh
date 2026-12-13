#!/bin/sh
set -eu

manifest_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
bundle=${1:-omniget.flatpak}
case "$bundle" in
    /*) ;;
    *) bundle="$PWD/$bundle" ;;
esac
test -f "$bundle" || { echo "Missing bundle: $bundle" >&2; exit 1; }

# A standalone bundle has no screenshots ref. Stage the Flathub media layout
# in a disposable repository while keeping the downloaded bundle read-only.
image=ghcr.io/flathub/flatpak-builder-lint@sha256:94da5a20c5a1dfd7aec49547d9465e4b1befb4286e92fb2f7b8112399f4319c5
docker run --rm -i --cap-drop=ALL --security-opt=no-new-privileges \
    --mount "type=bind,src=$bundle,dst=/bundle.flatpak,readonly" \
    --mount "type=bind,src=$manifest_dir,dst=/input,readonly" \
    --entrypoint=/bin/sh "$image" -eu <<'CONTAINER'
cd /tmp
app=wtf.tonho.omniget
flatpak-builder-lint manifest "/input/$app.yml"
flatpak-builder-lint appstream "/input/$app.metainfo.xml"

ostree --repo=base init --mode=archive-z2
flatpak build-import-bundle base /bundle.flatpak
ref=$(ostree --repo=base refs)
case "$ref" in
    app/wtf.tonho.omniget/x86_64/master) arch=x86_64 ;;
    app/wtf.tonho.omniget/aarch64/master) arch=aarch64 ;;
    *) echo "Unexpected application ref: $ref" >&2; exit 1 ;;
esac
ostree --repo=base checkout --user-mode "$ref" build
mv build/files/share/app-info standalone-info
appstreamcli compose --prefix=/files --origin="$app" --components="$app" \
    --data-dir=build/files/share/app-info/xmls \
    --icons-dir=build/files/share/app-info/icons/flatpak \
    --media-dir=media --media-baseurl=https://dl.flathub.org/media \
    --no-partial-urls --image-format=png build
flatpak build-export --arch="$arch" repo build master
ostree --repo=repo commit --branch="screenshots/$arch" --subject="Local media preview" --tree=dir=media
flatpak-builder-lint repo repo
CONTAINER
