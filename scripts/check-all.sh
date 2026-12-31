#!/usr/bin/env bash
# Local CI for Wroom — no GitHub required. Runs typecheck, UI tests, Playwright, Rust
# fmt/clippy/tests, shellcheck and the real Tauri WebDriver smoke + interactive suites.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
step() { printf '\n==> %s\n' "$*"; }
step "Rust fmt / clippy / tests"
cd "$root/desktop/src-tauri"
cargo fmt --check
cargo clippy --lib --tests -- -D clippy::correctness
cargo test --lib
step "Frontend typecheck / Vitest / build / Playwright"
cd "$root/desktop"
npm run typecheck
npm test
npm run build
npx playwright test
rm -rf test-results playwright-report coverage
step "Shellcheck scripts"
cd "$root"
if command -v shellcheck >/dev/null 2>&1; then
  shellcheck packaging/remote/*.sh packaging/docker/entrypoint.sh scripts/check-all.sh packaging/local/build-all.sh packaging/local/make-manifest.sh packaging/flatpak/build-local.sh
else
  echo "shellcheck absent — étape ignorée"
fi
step "Validation du manifeste Flatpak"
packaging/flatpak/build-local.sh --check
if [[ "${WROOM_E2E_SKIP_TAURI:-0}" != "1" ]] && command -v tauri-driver >/dev/null 2>&1 && command -v xvfb-run >/dev/null 2>&1 && [[ -x /usr/bin/WebKitWebDriver ]]; then
  app="${WROOM_E2E_APP:-$root/desktop/src-tauri/target/release/wroom}"
  if [[ -x "$app" ]]; then
    step "Tauri WebDriver réel (smoke + interactif)"
    tmp="$(mktemp -d /tmp/wroom-check.XXXXXX)"
    cleanup() {
      pkill -x tauri-driver 2>/dev/null || true
      pkill -x WebKitWebDriver 2>/dev/null || true
      pkill -f "$app" 2>/dev/null || true
      rm -rf "$tmp"
    }
    trap cleanup EXIT
    for phase in smoke interactive; do
      dir="$tmp/$phase"
      mkdir -p "$dir/data" "$dir/config" "$dir/runtime"
      chmod 700 "$dir/runtime"
      port=$([[ "$phase" == "smoke" ]] && echo 47820 || echo 47821)
      export XDG_DATA_HOME="$dir/data" XDG_CONFIG_HOME="$dir/config" XDG_RUNTIME_DIR="$dir/runtime"
      export WROOM_API_ENABLED=1 WROOM_API_PORT="$port" WROOM_BOOTSTRAP_API_KEY="wsk_e2e_local_0123456789"
      export WROOM_E2E_APP="$app" WROOM_E2E_API="http://127.0.0.1:$port"
      xvfb-run -a tauri-driver --native-driver /usr/bin/WebKitWebDriver > "$dir/driver.log" 2>&1 &
      driver=$!
      if [[ "$phase" == "smoke" ]]; then
        node desktop/e2e-tauri/smoke.mjs
      else
        node desktop/e2e-tauri/interactive.mjs
      fi
      kill "$driver" 2>/dev/null || true
      pkill -x tauri-driver 2>/dev/null || true
      pkill -x WebKitWebDriver 2>/dev/null || true
      pkill -f "$app" 2>/dev/null || true
      sleep 1
    done
    cleanup
    trap - EXIT
  else
    echo "Binaire release absent ($app) — E2E Tauri ignoré (lancer packaging/local/build-all.sh d'abord)"
  fi
else
  echo "tauri-driver/xvfb/WebKitWebDriver absent ou WROOM_E2E_SKIP_TAURI=1 — E2E Tauri ignoré"
fi
printf '\nTous les contrôles locaux sont passés.\n'
