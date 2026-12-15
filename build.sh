#!/usr/bin/env sh
set -eu
cd -- "$(dirname -- "$0")"
if ! mkdir .build-lock 2>/dev/null; then echo 'Already building' >&2; exit 1; fi
trap 'rm -rf dist.next; rmdir .build-lock' EXIT
trap 'exit 1' HUP INT TERM
# Web build loads style packages on demand from https://railab.cc/store/packages/.
vm=packages/x2railx-aarcs-vm
(cd "$vm" && npm ci --no-audit --no-fund && npm run check && npm run build)
wasm-pack build --release --target web --out-dir target/web-pkg -- --locked
python3 scripts/dependency_licenses.py
build_id="$(cat VERSION)-$(sha256sum "$vm/dist/worker.mjs" target/web-pkg/x2railx_bg.wasm web/app.js web/worker.js web/style.css web/theme.css web/index.html | sha256sum | cut -c1-12)"
mkdir -p "dist.next/pkg/$build_id"
cp target/web-pkg/x2railx.js target/web-pkg/x2railx_bg.wasm "dist.next/pkg/$build_id/"
cp "$vm/dist/worker.mjs" "dist.next/pkg/$build_id/aarcs-vm.js"
cp "$vm/dist/NOTICE.txt" "dist.next/pkg/$build_id/"
for file in web/*.html web/*.css web/*.js; do sed "s/__BUILD_VERSION__/$build_id/g" "$file" > "dist.next/$(basename "$file")"; done
cp LICENSE LICENSE-AGPL-3.0 LICENSE-APACHE-2.0 THIRD_PARTY.md THIRD_PARTY_LICENSES.txt dist.next/
tar -czf dist.next/x2railx-source.tar.gz \
    Cargo.toml Cargo.lock VERSION build.sh "$vm"/package*.json "$vm"/tsconfig.json "$vm"/build.mjs "$vm"/src "$vm"/tests src web scripts README.md docs \
    LICENSE LICENSE-AGPL-3.0 LICENSE-APACHE-2.0 THIRD_PARTY.md THIRD_PARTY_LICENSES.txt
rm -rf dist
mv dist.next dist
printf 'dist/ (%s)\n' "$build_id"
