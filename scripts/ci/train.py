"""Reconcile one approved release from immutable Git trees. Never execute candidate code."""
import base64
import hashlib
import io
import json
import os
import re
import subprocess
import tarfile
from datetime import datetime, timezone
from functools import cache
from pathlib import Path
from urllib.parse import quote
from urllib.request import Request, urlopen

import train_files

M = "matty"
G = "gpuicn"
BRANCH = {M: "master", G: "main"}
STATE = "release-train-state"
OWNER = 99560530


def require(ok, why):
    if not ok:
        raise RuntimeError(why)


def digest(data):
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def request(path, data=None, *, local=False):
    env = os.environ.copy()
    if local:
        env["GH_TOKEN"] = env["LOCAL_TOKEN"]
    args = ["gh", "api", path]
    if data is not None:
        args += ["--input", "-"]
    result = subprocess.check_output(args, input=json.dumps(data).encode() if data is not None else None, env=env)
    return json.loads(result)


def api(repo, path, data=None):
    return request(f"repos/karyalabs/{repo}/{path}", data)


def branch(repo, name):
    refs = api(repo, "git/matching-refs/heads/" + name)
    return next((r["object"]["sha"] for r in refs if r["ref"] == "refs/heads/" + name), None)


@cache
def read(repo, sha, path):
    file = api(repo, f"contents/{path}?ref={sha}")
    require(file["encoding"] == "base64", f"Cannot read {path}")
    return base64.b64decode(file["content"]).decode()


def reader(repo, sha):
    return lambda path: read(repo, sha, path)


def write_tree(repo, parent, files):
    data = {"tree": [{"path": name, "mode": "100644", "type": "blob", "content": text}
                     for name, text in files.items()]}
    if parent:
        data["base_tree"] = api(repo, "git/commits/" + parent)["tree"]["sha"]
    return api(repo, "git/trees", data)["sha"]


def create(repo, name, tree, parent, message):
    commit = api(repo, "git/commits", dict(message=message, tree=tree, parents=[parent] if parent else []))
    api(repo, "git/refs", {"ref": "refs/heads/" + name, "sha": commit["sha"]})
    return commit["sha"]


def save(previous, obj):
    # A dedicated ref contains only the plan. Non-force updates implement CAS.
    tree = write_tree(M, None, {"plan.json": json.dumps(obj, sort_keys=True)})
    if not previous:
        return create(M, STATE, tree, None, "Record approved release")
    commit = api(M, "git/commits", dict(message="Advance release plan", tree=tree, parents=[previous]))
    subprocess.run(["gh", "api", "--method", "PATCH", f"repos/karyalabs/matty/git/refs/heads/{STATE}",
                    "-f", "sha=" + commit["sha"], "--silent"], check=True)
    return commit["sha"]


def report(text):
    print(text)
    with open(os.environ.get("GITHUB_STEP_SUMMARY", os.devnull), "a") as out:
        print(text, file=out)


def proposal(inputs, previous):
    version, gpu = inputs["matty"], inputs.get("gpuicn", "")
    notes = inputs["notes"].strip()
    require(re.fullmatch(r'\d+\.\d+\.\d+(?:-(?:alpha|beta|rc)\.\d+)?', version), "Invalid Matty version")
    require(not gpu or re.fullmatch(r'\d+\.\d+\.\d+', gpu), "Expected a stable gpuicn patch")
    require(notes and len(notes) <= 8000 and not re.search(r"(?m)^## ", notes), "Provide release notes without a version heading")
    p = dict(matty=version, gpuicn=gpu, notes=notes, previous=previous,
             date=datetime.now(timezone.utc).date().isoformat(),
             base=branch(M, "master"), upstream=branch(G, "main") if gpu else None)
    p["destinations"] = ["GitHub", "web", "signed updater"]
    if "-" not in version:
        p["destinations"] += ["Homebrew", "Nix", "Flathub candidate"]
    if gpu:
        p["destinations"] += ["gpuicn GitHub", "crates.io", "gpuicn website"]
    require(p["base"] == os.environ["GITHUB_SHA"], "Matty moved. Preview again on master.")
    train_files.matty(reader(M, p["base"]), version, notes, p["date"])
    if gpu:
        files = train_files.gpuicn(reader(G, p["upstream"]), gpu)
        p["gpuicn_notes"] = files["docs/releases/v" + gpu + ".md"]
        train_files.pin(reader(M, p["base"]), gpu, "0" * 64, p["date"])
    return p


def verify_commit(repo, sha, parent, tree):
    commit = api(repo, "git/commits/" + sha)
    require([p["sha"] for p in commit["parents"]] == [parent] and commit["tree"]["sha"] == tree,
            f"{repo}: expected exactly the approved parent and tree")


def enroll(repo, pr, head):
    # Draft first. Recovery can safely repeat either mutation on a fresh snapshot.
    node = pr["node_id"]
    if pr["draft"]:
        request("graphql", {"query": """mutation($id:ID!){
          markPullRequestReadyForReview(input:{pullRequestId:$id}){pullRequest{id}}}""",
                            "variables": {"id": node}})
    q = """query($id:ID!){node(id:$id){... on PullRequest {
        headRefOid isInMergeQueue autoMergeRequest{enabledAt} mergeStateStatus isMergeQueueEnabled }}}"""
    live = request("graphql", {"query": q, "variables": {"id": node}})["data"]["node"]
    require(live["headRefOid"] == head, "Expected the pinned head")
    if live["isInMergeQueue"] or live["autoMergeRequest"]:
        return
    require(live["mergeStateStatus"] not in ("DIRTY", "UNSTABLE"), "Resolve failing or conflicting PR")
    # A repository with a merge queue gets the PR queued once it is green;
    # one without merges it straight away, squashed onto the pinned head.
    # Either way auto-merge waits for the required checks first. A merge on
    # a parent other than the plan's base fails verify_commit and stops.
    if live["mergeStateStatus"] != "CLEAN":
        op = "enablePullRequestAutoMerge(input:{pullRequestId:$id,expectedHeadOid:$sha,mergeMethod:SQUASH}){pullRequest{id}}"
    elif live["isMergeQueueEnabled"]:
        op = "enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$sha}){mergeQueueEntry{id}}"
    else:
        op = "mergePullRequest(input:{pullRequestId:$id,expectedHeadOid:$sha,mergeMethod:SQUASH}){pullRequest{id}}"
    request("graphql", {"query": "mutation($id:ID!,$sha:GitObjectID!){" + op + "}",
                        "variables": {"id": node, "sha": head}})


def stage(plan, stage_name, repo, base, files, title):
    tree = write_tree(repo, base, files)
    ref = f"train/{stage_name}/{base}/{tree}/{digest(plan)}"
    pulls = api(repo, f"pulls?state=all&head=karyalabs:{quote(ref, safe='')}&base={BRANCH[repo]}")
    require(len(pulls) <= 1, "Ambiguous release PR history")
    if pulls and pulls[0]["state"] == "closed":
        pr = api(repo, "pulls/" + str(pulls[0]["number"]))
        require(pr["merged"], "PR closed without merge. Stop and preview a new plan.")
        sha = pr["merge_commit_sha"]
        verify_commit(repo, sha, base, tree)
        return sha
    require(branch(repo, BRANCH[repo]) == base, f"{repo} base moved. Stop and review a new plan.")
    body = ("## What changed\n\nPart of karyalabs/matty#1473. " + title +
            "\n\n## Screenshots\n\nNot applicable. Release metadata only."
            "\n\n## How it was tested\n\nGenerated from the approved plan. Required checks verify the base and tree."
            "\n\nTrain-Plan: " + digest(plan))
    if repo == G:
        body += "\nMatty-Base: " + plan["base"]
    head = branch(repo, ref)
    if not head:
        require(not pulls, "PR branch was deleted")
        head = create(repo, ref, tree, base, title + "\n\n" + body)
    verify_commit(repo, head, base, tree)
    pr = pulls[0] if pulls else api(repo, "pulls", dict(title=title, body=body, head=ref, base=BRANCH[repo], draft=True))
    require(pr["head"]["sha"] == head and pr["body"].replace("\r\n", "\n") == body and pr["title"] == title, "Generated PR edited")
    report(f"[{title}]({pr['html_url']})")
    enroll(repo, pr, head)
    return None


def published(repo, version, sha):
    # Treat network errors as failures. No polling or publishing from this job.
    tag = "v" + version
    releases = api(repo, "releases?per_page=20")
    release = next((r for r in releases if r["tag_name"] == tag and not r["draft"]), None)
    if not release:
        report(f"Waiting for {repo} {tag} publication.")
        return False
    require(api(repo, "git/ref/tags/" + tag)["object"]["sha"] == sha, "Tag does not match the approved merge")
    require(release["prerelease"] == ("-" in version), "Unexpected release channel")
    assets = {a["name"] for a in release["assets"] if a["size"] and a["state"] == "uploaded"}
    require(assets, "Missing release assets")
    if repo == M:
        require(len(assets) >= 11 and {"SHA256SUMS", "matty-update.json", "matty-update.json.sig"} <= assets, "Missing updater assets")
    report(f"[{repo} {tag}]({release['html_url']})")
    return True


def crate_checksum(version, source):
    """Verify the registry record, actual archive bytes and Cargo's packaged revision."""
    url = f"https://crates.io/api/v1/crates/gpuicn/{version}"
    req = Request(url, headers={"User-Agent": "matty-release (github.com/karyalabs/matty)"})
    with urlopen(req, timeout=20) as response:
        crate = json.load(response)["version"]
    require(crate["crate"] == G and crate["num"] == version and not crate["yanked"], "Invalid registry entry")
    url = f"https://static.crates.io/crates/gpuicn/gpuicn-{version}.crate"
    with urlopen(url, timeout=30) as response:
        data = response.read(32 * 1024 * 1024)
    checksum = hashlib.sha256(data).hexdigest()
    require(checksum == crate["checksum"], "Registry archive checksum mismatch")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        info = archive.getmember(f"gpuicn-{version}/.cargo_vcs_info.json")
        require(info.isfile() and info.size < 4096, "Invalid Cargo metadata")
        vcs = json.load(archive.extractfile(info))
        require(vcs["git"]["sha1"] == source and not vcs["git"].get("dirty")
                and vcs["path_in_vcs"] == "crates/ui", "Crate did not come from the approved tree")
    return checksum


def reconcile(p):
    base, gpu, version = p["base"], p["gpuicn"], p["matty"]
    if gpu:
        upstream = p["upstream"]
        source = stage(p, "gpuicn", G, upstream, train_files.gpuicn(reader(G, upstream), gpu), "Release gpuicn " + gpu)
        if not source or not published(G, gpu, source):
            return False
        files = train_files.pin(reader(M, base), gpu, crate_checksum(gpu, source), p["date"])
        base = stage(p, "pin", M, base, files, "Update gpuicn to " + gpu)
        if not base:
            return False
    files = train_files.matty(reader(M, base), version, p["notes"], p["date"])
    sha = stage(p, "matty", M, base, files, "Release " + version)
    return bool(sha and published(M, version, sha))


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    manual = os.environ["GITHUB_EVENT_NAME"] == "workflow_dispatch"
    inputs = event.get("inputs", {}) if manual else {}
    action = inputs.get("operation", "resume")
    if manual:
        require(event["sender"]["id"] == OWNER and os.environ["GITHUB_RUN_ATTEMPT"] == "1",
                "Only a fresh maintainer dispatch on master can approve this plan")
    previous = branch(M, STATE)
    active = json.loads(read(M, previous, "plan.json")) if previous else {}
    require(action in ("preview", "approve", "resume", "stop"), "Invalid operation")
    if action in ("preview", "approve"):
        require(not active.get("plan"), "An approved plan is already active")
        p = proposal(inputs, previous)
        report("### Proposed release\n\n```json\n" + json.dumps(p, indent=2) + "\n```\n\nApproval digest `" + digest(p) + "`")
        if action == "preview":
            return
        require(inputs["digest"] == digest(p), "Stale approval. Preview again.")
        active = {"plan": p, "digest": digest(p), "run": int(os.environ["GITHUB_RUN_ID"])}
        previous = save(previous, active)
    elif not active.get("plan"):
        report("No active plan.")
        return
    else:
        run = request(f"repos/karyalabs/matty/actions/runs/{int(active['run'])}", local=True)
        require(active["digest"] == digest(active["plan"]) and run["event"] == "workflow_dispatch" and run["path"] == ".github/workflows/train.yml"
                and run["actor"]["id"] == OWNER and run["head_branch"] == "master"
                and run["head_sha"] == active["plan"]["base"]
                and run["display_title"] == "Train approve " + digest(active["plan"]), "Unverified plan origin")
    p = active["plan"]
    if action == "stop":
        require(manual and inputs["digest"] == digest(p), "Supply active approval digest")
        save(previous, {"stopped": digest(p)})
        report("Stopped further transitions. Existing PRs and runs remain visible in GitHub.")
    elif reconcile(p):
        save(previous, {"completed": digest(p)})
        report("Release verified. Plan complete.")


if __name__ == "__main__":
    main()
