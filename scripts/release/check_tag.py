#!/usr/bin/env python3
"""Refuses to publish when the release tag no longer matches the commit that was built.

    GH_TOKEN=... python3 scripts/release/check_tag.py --repo OWNER/REPO --tag vX.Y.Z --sha SHA --event EVENT

The version job looks at the tag before the builds, which take up to 90 minutes. This runs right
before publishing and asks GitHub again:

  * tag push: the tag must still exist and point at SHA;
  * dispatch: the tag must not exist yet, or point at SHA (a publish job that is run again);
  * either way, no published release may use the tag: the publish action would replace its files.

Anything it cannot read or does not recognise is a failure.
"""
import argparse
import json
import re
import subprocess
import sys


def decide(event, tag, sha, tagged, published):
    """`tagged`: the commit the tag points at, or None. `published`: a release exists for it."""
    if not re.fullmatch(r"[0-9a-f]{40}", sha or ""):
        return False, f"'{sha}' is not a full commit hash"
    if event not in ("push", "workflow_dispatch"):
        return False, f"unsupported event '{event}'"
    if published:
        return False, f"{tag} is already released; a published release is never replaced"
    if tagged is None:
        if event == "push":
            return False, f"tag {tag} was deleted during the release"
        return True, f"tag {tag} is free; it will be created at {sha}"
    if tagged != sha:
        return False, f"tag {tag} points at {tagged}, but the archives were built from {sha}"
    return True, f"tag {tag} points at {sha}"


def api(path, *args):
    return json.loads(subprocess.run(["gh", "api", *args, path], check=True, capture_output=True, text=True).stdout)


def tag_commit(repo, tag):
    # matching-refs answers with every ref that starts like this one, and with [] for none.
    for ref in api(f"repos/{repo}/git/matching-refs/tags/{tag}"):
        if ref["ref"] == f"refs/tags/{tag}":
            obj = ref["object"]
            while obj["type"] == "tag":  # an annotated tag
                obj = api(f"repos/{repo}/git/tags/{obj['sha']}")["object"]
            if obj["type"] != "commit":
                raise ValueError(f"tag {tag} points at a {obj['type']}")
            return obj["sha"]
    return None


def is_published(repo, tag):
    pages = api(f"repos/{repo}/releases?per_page=100", "--paginate", "--slurp")
    return any(r["tag_name"] == tag and not r["draft"] for page in pages for r in page)


def main():
    p = argparse.ArgumentParser()
    for name in ("repo", "tag", "sha", "event"):
        p.add_argument(f"--{name}", required=True)
    a = p.parse_args()
    try:
        ok, message = decide(a.event, a.tag, a.sha, tag_commit(a.repo, a.tag), is_published(a.repo, a.tag))
    except subprocess.CalledProcessError as e:
        ok, message = False, f"cannot ask GitHub about {a.tag}: {e.stderr.strip()}"
    except (OSError, ValueError, KeyError, TypeError) as e:
        ok, message = False, f"cannot read the state of {a.tag}: {e!r}"
    print(message if ok else f"::error::{message}", file=sys.stdout if ok else sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
