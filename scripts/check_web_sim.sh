#!/bin/sh
# Plays session::known_game() natively and as WebAssembly in node, and fails
# unless both come to the same checksum.
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target}
native=$(cargo test -q -p session --test lockstep the_known_game -- --nocapture | sed -n 's/^known game: //p')
CARGO_TARGET_DIR="$CARGO_TARGET_DIR/web" cargo build -q -p session --release --target wasm32-unknown-unknown
web=$(node -e '
const fs = require("fs");
WebAssembly.instantiate(fs.readFileSync(process.argv[1]), {}).then(({ instance }) => {
  const t = performance.now();
  const n = BigInt.asUintN(64, instance.exports.known_game_checksum());
  console.error("web took " + Math.round(performance.now() - t) + " ms");
  console.log("0x" + n.toString(16).padStart(16, "0"));
});' "$CARGO_TARGET_DIR/web/wasm32-unknown-unknown/release/session.wasm")
echo "native $native"
echo "web    $web"
[ -n "$native" ] && [ "$native" = "$web" ]
