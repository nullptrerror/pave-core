#!/usr/bin/env bash
# Copyright 2026 Matias Miranda Noriega (NullPtrError)
# SPDX-License-Identifier: MPL-2.0

# Publishes the crates whose version is not on crates.io yet, in the order in which they need each
# other. It can be run again after a failure.
#
#   scripts/publish-crates.sh --publish   publishes them, needs CARGO_REGISTRY_TOKEN
#   scripts/publish-crates.sh --dry-run   only packs and builds them

set -euo pipefail
if [[ $# -ne 1 || ! $1 =~ ^--(publish|dry-run)$ ]]; then
  echo "usage: $0 --publish | --dry-run" >&2
  exit 2
fi
cd "$(dirname "$0")/.."

is_published() { # <crate> <version>
  curl --fail --silent --show-error "https://index.crates.io/${1:0:2}/${1:2:2}/$1" |
    jq --exit-status --arg version "$2" 'select(.vers == $version)' > /dev/null
}

# For the dry run: crates.io does not have the new versions yet.
local_crates=()
for folder in vendor/zune-jpeg vendor/lopdf crates/pave-core crates/pave-cli; do
  crate=$(sed --quiet 's/^name = "\(.*\)"$/\1/p' "$folder/Cargo.toml" | head --lines 1)
  version=$(
    cargo metadata --no-deps --format-version 1 --manifest-path "$folder/Cargo.toml" |
      jq --raw-output --arg crate "$crate" '.packages[] | select(.name == $crate) | .version'
  )
  if is_published "$crate" "$version"; then
    echo "$crate $version is on crates.io already."
  elif [ "$1" = --dry-run ]; then
    echo "$crate $version would be published."
    cargo package --manifest-path "$folder/Cargo.toml" "${local_crates[@]}"
    local_crates+=(--config "patch.crates-io.$crate.path='$PWD/$folder'")
  else
    cargo publish --manifest-path "$folder/Cargo.toml"
  fi
done
