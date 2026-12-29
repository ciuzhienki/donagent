//! What GitHub and its client do. A new fork needs a moment, and has all commits of the project, but no branch with the newest ones.

pub(super) fn replies(project: &str, fork: &str) -> String {
    r#"'api user --jq'*) echo you 3 ;;
'api repos/you/runs/actions/runs/'*'/jobs?filter=all&per_page=100 --jq '*) HOME=$OWN_HOME jq -r "$4" jobs.json ;;
'api repos/you/runs/actions/runs/'*' --jq '*) HOME=$OWN_HOME jq --raw-output "$4" result.json ;;
'api repos/@project@ --jq .id') HOME=$OWN_HOME jq -r "$4" project.json ;;
*'contents/src/withdrawn.txt') [ ! -e withdrawn ] || cat withdrawn ;;
'attestation verify '*'/change.txt --repo you/runs --signer-workflow ciuzhienki/donagent/.github/workflows/contribute.yml --signer-digest '"$GITHUB_SHA"' --predicate-type https://github.com/ciuzhienki/donagent/contribution/v1 --deny-self-hosted-runners --format json --jq '*)
  cmp "$3" subject.txt || exit 1
  HOME=$OWN_HOME jq -r "${!#}" signature.json ;;
'run download 5 --repo you/runs --name donagent-send --dir '*) for last; do :; done; cp run/send/* "$last" ;;
*'repos/@project@/forks'*)
  echo "$*" >>calls.txt
  [ -d github/@fork@.git ] || {
    git init --quiet --bare --object-format="$(git --git-dir=github/@project@.git rev-parse --show-object-format)" github/@fork@.git
    echo "$PWD/github/@project@.git/objects" >github/@fork@.git/objects/info/alternates
  }
  echo @fork@ ;;
*'repos/@fork@/git/refs'*)
  [ -e created ] || { touch created; echo 'gh: Git Repository is empty. (HTTP 409)' >&2; exit 1; }
  for word; do case $word in ref=*) ref=${word#ref=} ;; sha=*) sha=${word#sha=} ;; esac; done
  ! git --git-dir=github/@fork@.git show-ref --quiet --verify "$ref" || { echo 'gh: Reference already exists (HTTP 422)' >&2; exit 1; }
  git --git-dir=github/@fork@.git update-ref "$ref" "$sha" ;;
'api repos/@project@/pulls/9 --jq '*|'api repos/@project@/issues/7 --jq '*)
  HOME=$OWN_HOME jq --raw-output "$4" work.json
  if [ -f later.json ]; then mv later.json work.json; fi ;;
*'repos/@project@/commits?per_page=30 --jq '*) [ ! -e commits.json ] || HOME=$OWN_HOME jq --raw-output "$4" commits.json ;;
'repo view @project@ --json pullRequestTemplates --jq '*) HOME=$OWN_HOME jq --raw-output "$7" templates.json ;;
'pr create'*)
  printf '%s|' "$@" >>calls.txt
  for word; do case $word in */body.md) cp "$word" body.md ;; esac; done
  if [ -f fail ]; then mv fail tried; exit 1; fi
  echo https://github.com/@project@/pull/8 ;;
'auth git-credential'*) ;;
"#
    .replace("@project@", project)
    .replace("@fork@", fork)
}
