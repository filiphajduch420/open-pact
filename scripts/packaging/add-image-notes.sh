#!/usr/bin/env bash
# Add the image digests to the notes of the release that client-release.yml
# created for this tag. This script never creates a release and never changes
# its draft or prerelease state: client-release.yml alone creates, checks and
# publishes it.
#
# Needs GH_TOKEN, GH_REPO, TAG, GATEWAY_IMAGE, WITNESS_IMAGE, GATEWAY_DIGEST and
# WITNESS_DIGEST. The wait makes WAIT_ATTEMPTS lookups (default 180). On Linux each
# lookup takes up to WAIT_SECONDS (default 20), and a WAIT_SECONDS pause follows
# each one, so the wait can run about two hours. client-release.yml creates the
# release only after every build, and the timeout-minutes of the image.yml job
# (75) stops the wait first at the defaults.
set -euo pipefail

: "${TAG:?TAG is required}"
: "${GATEWAY_IMAGE:?GATEWAY_IMAGE is required}"
: "${WITNESS_IMAGE:?WITNESS_IMAGE is required}"
: "${GATEWAY_DIGEST:?GATEWAY_DIGEST is required}"
: "${WITNESS_DIGEST:?WITNESS_DIGEST is required}"
attempts=${WAIT_ATTEMPTS:-180}
pause=${WAIT_SECONDS:-20}

# Bound one wait-loop call by the pause when GNU timeout exists (ubuntu-latest).
# macOS has no timeout command, so the call runs unbounded there.
gh_bounded() {
  if command -v timeout >/dev/null 2>&1; then
    timeout "$pause" gh "$@"
  else
    gh "$@"
  fi
}

# A draft reads as untagged-<hash> until client-release.yml publishes it, so the
# release counts as found only when it is published under $TAG.
export TAG
found=
for ((attempt = 1; attempt <= attempts; attempt++)); do
  published=$(gh_bounded release view "$TAG" --json isDraft,tagName \
    --jq 'select(.isDraft == false and .tagName == env.TAG)' 2>/dev/null || true)
  if [[ -n "$published" ]]; then
    found=1
    break
  fi
  if ((attempt < attempts)); then
    echo "No published release for $TAG yet (attempt $attempt of $attempts). Waiting $pause s."
    sleep "$pause"
  fi
done
if [[ -z "$found" ]]; then
  echo "::error::No published release for $TAG appeared after $attempts attempts. client-release.yml publishes it; check that run." >&2
  exit 1
fi

# Edit by release id. The tag lookup must not reach a draft, and only the body is sent.
release_id=$(gh api "repos/$GH_REPO/releases/tags/$TAG" --jq .id) || {
  echo "::error::Could not read the id of the published release $TAG." >&2
  exit 1
}

# Read the release by id once. The tag and the draft state can move after the
# lookup, so they are checked before the body is used or sent.
read_out=$(gh api "repos/$GH_REPO/releases/$release_id" \
  --jq '"\(.tag_name) \(.draft)\n\(.body // "")"') || {
  echo "::error::Could not read release $release_id." >&2
  exit 1
}
# Split in Bash, not with a pipe: a pipe closed early can kill printf with SIGPIPE
# on a long body, and pipefail then stops the script.
state=${read_out%%$'\n'*}
if [[ "$read_out" == *$'\n'* ]]; then
  body=${read_out#*$'\n'}
else
  body=""
fi
if [[ "$state" != "$TAG false" ]]; then
  echo "::error::Release $release_id reads '$state' before the notes edit, not '$TAG false'. Check its tag in GitHub." >&2
  exit 1
fi

gateway_ref="${GATEWAY_IMAGE}@${GATEWAY_DIGEST}"
witness_ref="${WITNESS_IMAGE}@${WITNESS_DIGEST}"
if [[ "$body" == *"$gateway_ref"* && "$body" == *"$witness_ref"* ]]; then
  echo "The notes of $TAG already name both image digests."
  exit 0
fi

note="Image digests (each rebuilt independently, identical):
- gateway: \`$gateway_ref\`
- witness: \`$witness_ref\`
Verify with \`scripts/verify-release.sh $TAG $gateway_ref\` and \`scripts/verify-release.sh --target witness $TAG $witness_ref\`."
if [[ -n "$body" ]]; then
  note="$body"$'\n\n'"$note"
fi
gh api -X PATCH "repos/$GH_REPO/releases/$release_id" -f body="$note" >/dev/null

# The edit must leave the release on its tag and published.
after=$(gh api "repos/$GH_REPO/releases/$release_id" --jq '"\(.tag_name) \(.draft)"')
if [[ "$after" != "$TAG false" ]]; then
  echo "::error::Release $release_id reads '$after' after the notes edit, not '$TAG false'. Check its tag in GitHub." >&2
  exit 1
fi
