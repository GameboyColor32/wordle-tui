#!/bin/sh
# Install the pinned upstream binary on Linux builders and CI workers.
set -eu
dest=${1:?provide an installation directory}
case "$(uname -m)" in
    x86_64) digest=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f ;;
    aarch64) digest=99ffc93ce80081b91632e2b539b782821a8f3439ab0fddc645287462b2f55d3d ;;
    *) echo "Unsupported image platform" >&2; exit 1 ;;
esac
version=0.2.130
package="wasm-bindgen-$version-$(uname -m)-unknown-linux-musl"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/$package.tar.gz" -o "$work/bindgen.tgz"
echo "$digest  $work/bindgen.tgz" | sha256sum -c -
mkdir -p "$dest"
tar -xzf "$work/bindgen.tgz" -C "$dest" --strip-components=1 "$package/wasm-bindgen"
"$dest/wasm-bindgen" --version
