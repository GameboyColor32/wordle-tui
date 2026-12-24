#!/bin/sh
# Produce a self-contained, single-platform Docker release from a Git commit.
set -eu
cd "$(dirname "$0")/.."
case "${1:-}" in
    amd64|arm64) arch="$1" ;;
    *) echo "Usage: scripts/package.sh amd64|arm64" >&2; exit 2 ;;
esac
commit=$(git rev-parse --verify HEAD)
revision=$(git rev-parse --short=12 "$commit")
name="quackword-$revision-linux-$arch"
image="quackword:$revision-$arch"
out=target/releases
mkdir -p "$out"
stage=$(mktemp -d "$out/.stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
source_dir="$stage/source"
dist="$stage/$name"
mkdir -p "$source_dir" "$dist/deploy"

# Only committed files enter the build. Host keys, player data and the
# operator's .env stay out of both the image and the release archive.
echo "Building $image from $commit"
git archive --format=tar --output="$stage/source.tar" "$commit"
(umask 022; tar -xf "$stage/source.tar" -C "$source_dir")
# A classic Docker image store supports loading a single-platform image
# even when the builder cannot export a Docker tar directly to a file.
docker buildx build --platform "linux/$arch" --tag "$image" --load \
    --build-arg "CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}" "$source_dir"
docker image save --output "$dist/image.tar" "$image"
cp "$source_dir/docker-compose.prod.yml" "$dist/"
cp "$source_dir/deploy/runtime.yml" "$source_dir/deploy/wordle.caddy" "$dist/deploy/"
printf 'WORDLE_IMAGE=%s\n' "$image" > "$dist/release.env"
printf '%s\n' "$commit" > "$dist/REVISION"
# The operator's file is shared by all releases. Pin the image separately.
sed '/^WORDLE_IMAGE=/d' "$source_dir/.env.example" > "$dist/.env.example"

COPYFILE_DISABLE=1 tar -czf "$stage/$name.tar.gz" -C "$stage" "$name"
(
    cd "$stage"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$name.tar.gz" > "$name.sha256"
    else
        shasum -a 256 "$name.tar.gz" > "$name.sha256"
    fi
)
mv "$stage/$name.tar.gz" "$stage/$name.sha256" "$out/"
echo "$out/$name.tar.gz"
cat "$out/$name.sha256"
