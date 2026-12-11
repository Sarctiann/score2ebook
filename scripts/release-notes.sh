#!/usr/bin/env bash
# Prints the Markdown body for a GitHub release: the conventional commits since
# the previous version tag, grouped by kind.
#
# Usage: release-notes.sh [ref]
#
# `ref` is where the list ends and defaults to HEAD, so running it before a
# release previews everything the next tag will publish. It must be a ref that
# does not itself carry the last tag, or that tag is skipped: the release
# workflow passes the tag it is publishing.
#
# Every matrix job writes the same notes, so the release body does not depend on
# which platform finishes last.
set -euo pipefail

end="${1:-HEAD}"

# The previous version tag reachable from the parent of `end`; the whole history
# when this is the first tag. Only `v<digits>` tags count as releases.
prev="$(git describe --tags --abbrev=0 --match 'v[0-9]*' "${end}^" 2>/dev/null || true)"
range="${prev:+${prev}..}${end}"

slug() {
  local url
  url="$(git remote get-url origin 2>/dev/null || true)"
  url="${url%.git}"
  case "$url" in
    git@github.com:*) echo "${url#git@github.com:}" ;;
    https://github.com/*) echo "${url#https://github.com/}" ;;
    *) echo "" ;;
  esac
}

features=()
fixes=()
docs=()
tests=()
internal=()

# `--pretty=format:` does not end the last commit with a newline; `tformat:`
# does, and the `|| [ -n ... ]` also keeps a final line without one.
while IFS= read -r subject || [ -n "$subject" ]; do
  case "$subject" in
    "chore(release):"*) continue ;;
    "feat"*) features+=("$subject") ;;
    "fix"*) fixes+=("$subject") ;;
    "docs"*) docs+=("$subject") ;;
    "test"*) tests+=("$subject") ;;
    *) internal+=("$subject") ;;
  esac
done < <(git log --no-merges --pretty=tformat:'%s' "$range")

format() {
  local subject="$1"
  # bash 3.2 (macOS) cannot parse an escaped parenthesis in an inline regex;
  # the pattern has to live in a variable.
  local scoped='^[a-z]+\(([^)]+)\):[[:space:]](.*)$'
  local typed='^[a-z]+:[[:space:]](.*)$'
  if [[ "$subject" =~ $scoped ]]; then
    echo "- **${BASH_REMATCH[1]}:** ${BASH_REMATCH[2]}"
  elif [[ "$subject" =~ $typed ]]; then
    echo "- ${BASH_REMATCH[1]}"
  else
    echo "- ${subject}"
  fi
}

print_section() {
  local title="$1"
  shift
  [ "$#" -eq 0 ] && return
  echo "### ${title}"
  echo
  for subject in "$@"; do
    format "$subject"
  done
  echo
}

echo "## What's changed"
echo
# bash 3.2 treats the expansion of an empty array as an unbound variable under
# `set -u`; the guarded form passes nothing instead.
print_section "Features" ${features[@]+"${features[@]}"}
print_section "Fixes" ${fixes[@]+"${fixes[@]}"}
print_section "Documentation" ${docs[@]+"${docs[@]}"}
print_section "Tests" ${tests[@]+"${tests[@]}"}
print_section "Internal" ${internal[@]+"${internal[@]}"}

# Every release ships an unnotarised macOS app, so the note has to be in the
# release body: the archive is where the user lands first.
echo "### macOS app"
echo
echo "The app is signed ad-hoc, not notarised, so macOS blocks a downloaded copy"
echo "before it starts and it looks hung. Remove the quarantine attribute *before*"
echo "the first launch:"
echo
echo '```bash'
echo "xattr -dr com.apple.quarantine /Applications/s2eUI.app"
echo '```'
echo
echo "Then open it normally. If it was already opened once and hung, delete it,"
echo "unzip again and run the command before opening. \`START-HERE.txt\` inside the"
echo "zip repeats this."
echo

# Windows builds are unsigned too. The note has to be in the release body: the
# installer is the first thing most users run, and the portable zip has to be
# unblocked before extraction or every file inside keeps the mark of the web.
echo "### Windows app"
echo
echo "The builds are unsigned, so SmartScreen warns the first time. For the"
echo "installer, click **More info**, then **Run anyway**. For the portable zip,"
echo "right-click the downloaded \`.zip\` *before extracting* → **Properties** →"
echo "tick **Unblock** → **Apply**; otherwise Windows marks every extracted file"
echo "as coming from the internet. \`START-HERE.txt\` inside the portable zip"
echo "repeats this. The CLI zip needs the same unblock before extracting; its"
echo "\`.exe\` may also trigger SmartScreen."
echo

repository="$(slug)"
# The compare link needs two refs GitHub knows; the no-argument preview ends at
# HEAD, which is not one, so it prints the list alone.
if [ -n "$repository" ] && [ -n "$prev" ] && [ "$#" -gt 0 ]; then
  echo "**Full changelog:** https://github.com/${repository}/compare/${prev}...${end}"
fi
