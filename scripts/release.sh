#!/usr/bin/env bash
# Release helper. See docs/RELEASING.md.
#
#   scripts/release.sh 1.2.0           bump the version, date the changelog, commit and tag v1.2.0
#   scripts/release.sh --verify 1.2.0  check that every version file says 1.2.0 (used by CI)
#   scripts/release.sh --notes 1.2.0   print the CHANGELOG.md section for 1.2.0 (used by CI)
set -euo pipefail

cd "$(dirname "$0")/.."

die() { echo "error: $*" >&2; exit 1; }

semver='^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$'

json_version() { node -p "require('./$1').version"; }
cargo_version() { sed -n 's/^version = "\(.*\)"$/\1/p' src-tauri/Cargo.toml | head -n1; }

# The CHANGELOG.md section body for a version ("Unreleased" for the pending one).
notes() {
  awk -v v="$1" '
    /^## \[/ { if (on) exit; on = index($0, "## [" v "]") == 1; next }
    on' CHANGELOG.md | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}'
}

verify() {
  local v=$1 bad=0 f got
  for f in package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml; do
    if [ "$f" = src-tauri/Cargo.toml ]; then got=$(cargo_version); else got=$(json_version "$f"); fi
    if [ "$got" != "$v" ]; then echo "$f has version $got, expected $v" >&2; bad=1; fi
  done
  grep -q "^## \[$v\]" CHANGELOG.md || { echo "CHANGELOG.md has no section for $v" >&2; bad=1; }
  [ $bad = 0 ] || die "version mismatch, run scripts/release.sh $v first"
  echo "all version files say $v"
}

prepare() {
  local v=$1 tag=v$1
  [ -z "$(git status --porcelain)" ] || die "the working tree has uncommitted changes"
  [ "$(git branch --show-current)" = main ] || die "releases are made from main"
  git fetch --quiet origin main --tags
  [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "main is not in sync with origin/main"
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "tag $tag already exists"
  grep -q "^## \[$v\]" CHANGELOG.md && die "CHANGELOG.md already has a section for $v"
  [ -n "$(notes Unreleased)" ] || die "the Unreleased section of CHANGELOG.md is empty"

  echo "Releasing $tag (was $(json_version package.json))"

  # versions
  npm version "$v" --no-git-tag-version --allow-same-version >/dev/null
  node -e '
    const fs = require("fs"), f = "src-tauri/tauri.conf.json";
    const c = JSON.parse(fs.readFileSync(f, "utf8"));
    c.version = process.argv[1];
    fs.writeFileSync(f, JSON.stringify(c, null, 2) + "\n");
  ' "$v"
  sed -i "0,/^version = \".*\"$/s//version = \"$v\"/" src-tauri/Cargo.toml
  cargo update --workspace --offline --quiet

  # changelog: the pending changes become the new version's section
  sed -i "s/^## \[Unreleased\]$/## [Unreleased]\n\n## [$v] - $(date +%F)/" CHANGELOG.md

  verify "$v" >/dev/null
  git add package.json package-lock.json src-tauri/tauri.conf.json src-tauri/Cargo.toml Cargo.lock CHANGELOG.md
  git commit --quiet -m "Release $tag"
  git tag -a "$tag" -m "labelfoundry $v"

  echo
  echo "Created commit and tag $tag. Release notes:"
  echo
  notes "$v" | sed 's/^/    /'
  echo
  echo "Push to start the release build:"
  echo "    git push --atomic origin main $tag"
  echo "Undo instead:"
  echo "    git tag -d $tag && git reset --hard HEAD~1"
}

case "${1:-}" in
  --verify) [[ ${2:-} =~ $semver ]] || die "usage: $0 --verify X.Y.Z"; verify "$2" ;;
  --notes)
    [[ ${2:-} =~ $semver ]] || die "usage: $0 --notes X.Y.Z"
    out=$(notes "$2"); [ -n "$out" ] || die "CHANGELOG.md has no notes for $2"
    printf '%s\n' "$out" ;;
  *) [[ ${1:-} =~ $semver ]] || die "usage: $0 X.Y.Z  (or --verify / --notes X.Y.Z)"; prepare "$1" ;;
esac
