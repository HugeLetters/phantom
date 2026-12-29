# macOS and Linux

Phantom runs on macOS and Linux (#506). On the Mac it's an `.app` bundle, installed by `scripts/install-mac.sh` and shared as built by `scripts/package-mac.sh`. On Linux it's installed by `scripts/install-linux.sh`, and shared as a tarball (`scripts/package-linux.sh`) that runs once and is then in the app menu. Windows has no build, only a type-check. What Linux lacks or does differently on purpose is in [platform-parity.md](../platform-parity.md).
