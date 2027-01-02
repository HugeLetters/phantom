#!/usr/bin/env bash
# Usage: scripts/notices.sh TRIPLE OUTPUT
#
# Writes OUTPUT, the license texts of everything in the package built for TRIPLE: the Rust crates
# linked into its binaries (cargo-about, with about.toml), and the fonts, icons and other code and
# drawings cargo-about can't see. The package scripts run it. It fails on a license about.toml
# doesn't accept and on a font with no license file beside it.
#
# Needs jq and cargo-about (the version below).
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
[ $# = 2 ] || { echo "usage: $0 TRIPLE OUTPUT" >&2; exit 2; }
triple=$1 output=$2

about=0.9.3
if [ "$(cargo about --version 2>/dev/null)" != "cargo-about $about" ]; then
  echo "packaging needs cargo-about $about: cargo install cargo-about --version $about --locked --features cli" >&2
  exit 1
fi

# The workspace members whose binaries the package holds.
case $triple in
  *-apple-darwin) roots=(gui service docktile) ;;
  *-linux-* | *-windows-*) roots=(gui service cli) ;;
  *) echo "$0: which binaries does a $triple package hold?" >&2; exit 2 ;;
esac

# Windows' jq ends its lines as Windows does, unless told.
if [[ ${OSTYPE:-} == msys ]]; then jq() { command jq -b "$@"; }; fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo fetch --locked
# --frozen keeps cargo-about to the crates' own files: no web service decides what's in the notices.
# One run for each member: over the whole workspace, cargo-about would also list what only test
# support (cases) depends on.
for root in "${roots[@]}"; do
  cargo about generate --config about.toml --manifest-path "$root/Cargo.toml" --no-default-features \
    --target "$triple" --frozen --fail --format json --output-file "$work/raw.json"
  # Only Phantom's own crates come from no registry or repository: they aren't third parties.
  jq '.crates |= map(select(.package.source != null))
    | .licenses |= (map(.used_by |= map(select(.crate.source != null))) | map(select(.used_by != [])))' \
    "$work/raw.json" > "$work/$root.json"
  rm "$work/raw.json"
done

# A file in the notices, under a line that says what it is.
part() {
  [ -s "$2" ] || { echo "$0: $2 is missing or empty" >&2; exit 1; }
  printf '\n---- %s ----\n\n' "$1"
  cat "$2"
}
section() {
  printf '\n\n================================================================================\n%s\n================================================================================\n' "$1"
}
# The folder of a crate in the package.
crate_dir() {
  jq -rs --arg name "$1" 'first(.[].crates[].package | select(.name == $name)) | .manifest_path | gsub("\\\\"; "/") | rtrimstr("/Cargo.toml")' "$work"/*.json
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rune=$(crate_dir rune)
rune=${rune%/crates/rune}

{
  cat <<EOF
Phantom's Persona themes are fan work: Phantom isn't made, approved or supported by Atlus or Sega, and Persona is their trademark. All drawings are Phantom's own.

Phantom $version ($triple): third-party notices

Phantom is free software under the GNU General Public License, version 3: the file LICENSE beside this
one. The exact source of this version is its repository at the tag v$version:
https://github.com/HugeLetters/phantom/tree/v$version
The crates it's built with are those in section 5, at the versions and commits its Cargo.lock names.

Phantom contains work by others, under their own licenses:
  1. Fonts
  2. Icons
  3. What Rune, the interface library, brings with it
  4. Code inside the libraries, and the Rust standard library
  5. Rust crates
EOF

  section "1. Fonts"
  fonts=$(git ls-files '*.ttf' '*.otf')
  [ -n "$fonts" ] || { echo "$0: found no fonts" >&2; exit 1; }
  licenses=()
  # InterTight-Lean.ttf's license is InterTight-OFL.txt, beside it.
  for font in $fonts; do
    name=$(basename "$font")
    license="$(dirname "$font")/${name%%-*}-OFL.txt"
    [ -s "$license" ] || { echo "$0: $font has no license file, $license" >&2; exit 1; }
    licenses+=("$license")
  done
  for license in $(printf '%s\n' "${licenses[@]}" | sort -u); do
    name=$(basename "$license" -OFL.txt)
    part "$name ($(dirname "$license"))" "$license"
  done

  section "2. Icons"
  part "Lucide" gui/src/style/phantom/LICENSE-lucide.txt

  section "3. What Rune, the interface library, brings with it"
  part "Rune's license" "$rune/LICENSE"
  part "Rune's own notices (some are for parts Phantom doesn't build)" "$rune/THIRD_PARTY_NOTICES.md"
  part "Inter, the font Rune carries" "$rune/crates/rune-text-fonts/assets/Inter-LICENSE.txt"
  part "IBM Plex Mono, the font Rune carries" "$rune/crates/rune-text-fonts/assets/IBMPlexMono-LICENSE.txt"
  part "Highlights (@pierre/highlights), the code highlighter in rune-highlights" "$rune/crates/rune-highlights/vendor/LICENSE.md"

  section "4. Code inside the libraries, and the Rust standard library"
  part "AWS-LC, the cryptography in aws-lc-sys" "$(crate_dir aws-lc-sys)/LICENSE"
  cat <<'EOF'

---- SQLite, in libsql-ffi ----

SQLite is in the public domain (https://sqlite.org/copyright.html). libSQL's changes to it are under
the MIT license, in section 5.

---- The Rust standard library ----

Copyright (c) The Rust Project Contributors. MIT or Apache-2.0, both of whose texts are in section 5.
Its source and notices: https://github.com/rust-lang/rust
EOF

  section "5. Rust crates"
  echo
  # Each crate once, whichever binaries it's in, then each license text with the crates it covers.
  jq -rs '
    def url: .source // "" |
      if startswith("git+") then ltrimstr("git+") | split("?")[0] + "/tree/" + (split("#")[0] | split("=")[1])
      else null end;
    def link: (.package | url) // "https://crates.io/crates/\(.package.name)/\(.package.version)";
    ([.[].crates[]] | unique_by(.package.id) | sort_by(.package.name, .package.version)) as $crates
    | ($crates[] | "\(.package.name) \(.package.version)  \(.license)  \(link)"),
      "",
      "Source of the crates under the Mozilla Public License, which Phantom uses unchanged:",
      ($crates[] | select(.license | test("MPL")) | "  \(.package.name) \(.package.version): " +
        ((.package | url) // "https://static.crates.io/crates/\(.package.name)/\(.package.name)-\(.package.version).crate")),
      ([.[].licenses[]] | group_by([.id, .text])[]
        | "",
          "---- \(.[0].name) ----",
          "Used by: \([.[].used_by[].crate | "\(.name) \(.version)"] | unique | join(", "))",
          "",
          (.[0].text | gsub("\r"; "")))
  ' "$work"/*.json
  # Apache-2.0 asks for a crate's NOTICE file; a COPYRIGHT file says whose the crate is.
  jq -rs '[.[].crates[].package] | unique_by(.id) | sort_by(.name, .version)[]
    | "\(.name) \(.version) \(.manifest_path | gsub("\\\\"; "/") | rtrimstr("/Cargo.toml"))"' "$work"/*.json |
    while read -r name crate_version dir; do
      for file in "$dir"/NOTICE* "$dir"/COPYRIGHT*; do
        [ ! -f "$file" ] || part "$name $crate_version: $(basename "$file")" "$file"
      done
    done
} > "$work/notices.txt"

mkdir -p "$(dirname "$output")"
mv "$work/notices.txt" "$output"
chmod 644 "$output"
echo "Wrote $output"
