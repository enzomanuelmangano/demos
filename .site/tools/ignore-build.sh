#!/usr/bin/env bash
# The hosted build's ignore step (vercel.json): exit 0 skips the commit, 1 builds it.
# A branch is not built: site-compose.yml composes the same tree on every PR and tests it, and bun tools/serve.ts shows
# it locally. A branch that does need a hosted preview says [preview] in its last commit's message.
# main is built, unless all that changed since its last build is .legacy/, .parity/, .github/ or Markdown.
ref=${VERCEL_GIT_COMMIT_REF:-main} # not told: built, never skipped by mistake
if [ "${VERCEL_ENV:-}" != production ] && [ "$ref" != main ]; then
  case "$(git log -1 --format=%B)" in *'[preview]'*) ;; *) echo 'A branch: composed by GitHub Actions, not here ([preview] in the commit message builds it).'; exit 0 ;; esac
fi
from=${VERCEL_GIT_PREVIOUS_SHA:-HEAD^}
git cat-file -e "$from^{commit}" 2>/dev/null || exit 1
git diff --quiet "$from" HEAD -- ':(top)' ':(top,exclude).legacy' ':(top,exclude).parity' ':(top,exclude).github' ':(top,exclude,glob)**/*.md' && exit 0
exit 1
