#!/bin/zsh
# Publishes a new PodBoost version end to end:
#   bump version → test → build → zip → commit + tag → GitHub release → Homebrew tap.
#
# Usage:
#   scripts/release.sh 1.1.0              # publish 1.1.0
#   scripts/release.sh 1.1.0 --dry-run    # do everything locally, publish nothing
#   scripts/release.sh 1.1.0 --notes FILE # use FILE as the release notes intro
#
# Needs: a clean main branch that isn't behind origin, and `gh` logged in with
# push access to the app repository and the tap.
set -euo pipefail
cd "${0:A:h}/.."

REPO="1985epma/podboost"
TAP_REPO="1985epma/homebrew-podboost"
CASK="Casks/podboost.rb"

die() { print -u2 "error: $*"; exit 1; }
step() { print "\n==> $*"; }

VERSION="${1:-}"
[[ "$VERSION" =~ '^[0-9]+\.[0-9]+\.[0-9]+$' ]] || die "usage: scripts/release.sh X.Y.Z [--dry-run] [--notes FILE]"
shift
DRY_RUN=false
NOTES_FILE=""
while (( $# )); do
  case "$1" in
    --dry-run) DRY_RUN=true ;;
    --notes) NOTES_FILE="${2:?--notes needs a file}"; shift ;;
    *) die "unknown option: $1" ;;
  esac
  shift
done
[[ -z "$NOTES_FILE" || -f "$NOTES_FILE" ]] || die "notes file not found: $NOTES_FILE"
TAG="v$VERSION"
ZIP="release/PodBoost-$VERSION.zip"

step "Checking the repository"
[[ "$(git branch --show-current)" == "main" ]] || die "switch to the main branch first"
[[ -z "$(git status --porcelain)" ]] || die "commit or stash your changes first"
git fetch -q --tags origin
# Local commits not pushed yet are fine (they go out with the release).
git merge-base --is-ancestor origin/main HEAD || die "main is behind origin/main: pull first"
git rev-parse -q --verify "refs/tags/$TAG" >/dev/null && die "tag $TAG already exists"
CURRENT="$(sed -nE 's/^version = "(.*)"/\1/p' Cargo.toml | head -1)"
autoload -Uz is-at-least
is-at-least "$VERSION" "$CURRENT" && die "$VERSION is not newer than the current $CURRENT"
PREV_TAG="$(git describe --tags --abbrev=0 2>/dev/null || true)"
$DRY_RUN || gh auth status >/dev/null 2>&1 || die "gh is not logged in"
print "  $CURRENT → $VERSION${PREV_TAG:+ (previous tag $PREV_TAG)}"

# In a dry run, put the version files back however the script ends.
restore() { git checkout -q -- Cargo.toml Cargo.lock Info.plist README.md 2>/dev/null || true; }
$DRY_RUN && trap restore EXIT

step "Bumping the version"
BUILD="$(sed -nE 's|.*<key>CFBundleVersion</key><string>([0-9]+)</string>.*|\1|p' Info.plist)"
sed -i '' -E "1,/^version = /s/^version = \".*\"/version = \"$VERSION\"/" Cargo.toml
sed -i '' -E "s|(<key>CFBundleShortVersionString</key><string>)[^<]*|\1$VERSION|" Info.plist
sed -i '' -E "s|(<key>CFBundleVersion</key><string>)[0-9]+|\1$((BUILD + 1))|" Info.plist
sed -i '' -E "s|badge/version-[0-9.]+-|badge/version-$VERSION-|" README.md

step "Testing and building"
cargo test --release --quiet
./build-app.sh
BUILT="$(defaults read "$PWD/dist/PodBoost.app/Contents/Info" CFBundleShortVersionString)"
[[ "$BUILT" == "$VERSION" ]] || die "built app reports $BUILT, expected $VERSION"
codesign --verify --deep dist/PodBoost.app

step "Packaging"
mkdir -p release
rm -f "$ZIP"
ditto -c -k --keepParent dist/PodBoost.app "$ZIP"
SHA="$(shasum -a 256 "$ZIP" | cut -d' ' -f1)"
print "  $ZIP"
print "  sha256 $SHA"

NOTES="$(mktemp -t podboost-notes)"
{
  if [[ -n "$NOTES_FILE" ]]; then cat "$NOTES_FILE"; print; fi
  print "## Changes\n"
  git log --no-merges --pretty='- %s' ${PREV_TAG:+$PREV_TAG..}HEAD | grep -v '^- Release ' || print "- Maintenance release"
  print "\n## Install\n"
  print '```bash\nbrew upgrade --cask podboost   # or, first time:\nbrew tap 1985epma/podboost && brew trust 1985epma/podboost && brew install --cask podboost\n```'
  print "\nRequires macOS 14.2 or later on Apple Silicon. First launch: System Settings › Privacy & Security › Open Anyway."
} > "$NOTES"

if $DRY_RUN; then
  step "Dry run: nothing was published"
  print "Release notes would be:\n"
  cat "$NOTES"
  print "\nThe zip stays in $ZIP; version files have been restored."
  exit 0
fi

step "Committing and tagging"
git add Cargo.toml Cargo.lock Info.plist README.md
git commit -q -m "Release $VERSION"
git tag -a "$TAG" -m "PodBoost $VERSION"
git push -q origin main "$TAG"

step "Creating the GitHub release"
gh release create "$TAG" "$ZIP" --repo "$REPO" --title "PodBoost $VERSION" --notes-file "$NOTES"
URL="https://github.com/$REPO/releases/download/$TAG/PodBoost-$VERSION.zip"
for _ in {1..10}; do
  curl -fsIL "$URL" >/dev/null && break
  sleep 3
done
curl -fsIL "$URL" >/dev/null || die "release asset isn't downloadable yet: $URL"

step "Updating the Homebrew tap"
TAP_DIR="$(mktemp -d -t podboost-tap)"
gh repo clone "$TAP_REPO" "$TAP_DIR" -- -q
sed -i '' -E "s/^  version \".*\"/  version \"$VERSION\"/; s/^  sha256 \".*\"/  sha256 \"$SHA\"/" "$TAP_DIR/$CASK"
git -C "$TAP_DIR" config user.name "$(git config user.name)"
git -C "$TAP_DIR" config user.email "$(git config user.email)"
git -C "$TAP_DIR" commit -q -am "Update PodBoost to $VERSION"
git -C "$TAP_DIR" push -q

step "Done"
print "  Release: https://github.com/$REPO/releases/tag/$TAG"
print "  Users update with: brew upgrade --cask podboost"
