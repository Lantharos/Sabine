#!/usr/bin/env python3
import argparse
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

from release_versions import app_interface, current_version, git, normalize_version, prepare_changes

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "Lantharos/Sabine"


def run(*args, capture=False):
    print("+ " + " ".join(args), flush=True)
    result = subprocess.run(args, cwd=ROOT, text=True, check=True, stdout=subprocess.PIPE if capture else None)
    return result.stdout.strip() if capture else None


def workflow_runs(workflow, revision, event):
    return json.loads(run("gh", "run", "list", "--repo", REPOSITORY, "--workflow", workflow,
                          "--event", event, "--commit", revision, "--limit", "5", "--json", "databaseId", capture=True))


def wait_workflow(workflow, revision, event="push", earlier=()):
    for _ in range(40):
        runs = [found for found in workflow_runs(workflow, revision, event) if found["databaseId"] not in earlier]
        if runs:
            run("gh", "run", "watch", str(runs[0]["databaseId"]), "--repo", REPOSITORY, "--exit-status", "--interval", "20")
            return
        time.sleep(3)
    raise ValueError(f"{workflow} has not appeared for {revision}; check GitHub Actions before retrying")


def wait_host_checks(revision):
    if workflow_runs("native-host.yml", revision, "push"):
        wait_workflow("native-host.yml", revision)
        return
    earlier = {found["databaseId"] for found in workflow_runs("native-host.yml", revision, "workflow_dispatch")}
    run("gh", "workflow", "run", "native-host.yml", "--repo", REPOSITORY, "--ref", "main")
    wait_workflow("native-host.yml", revision, "workflow_dispatch", earlier)


def check_sources():
    run("cargo", "fmt", "--all", "--check")
    run("cargo", "build", "--workspace", "--locked")
    run("cargo", "test", "--workspace", "--locked")
    run("cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings")
    if shutil.which("actionlint"):
        run("actionlint")


def main():
    parser = argparse.ArgumentParser(description="Prepare and publish a signed Sabine release. Defaults to the next build.")
    parser.add_argument("version", nargs="?")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--dry-run", action="store_true", help="show version edits and publishing steps without changing files or remote state")
    modes.add_argument("--prepare", action="store_true", help="write version edits and run checks, without committing, tagging or pushing")
    parser.add_argument("--app-interface", action="store_true", help="this release changes what apps rely on from the installed Sabine")
    args = parser.parse_args()
    current = current_version(ROOT)
    requested = args.version
    if requested is None and subprocess.run(
            ["git", "rev-parse", "--verify", f"refs/tags/v{current}"], cwd=ROOT, capture_output=True).returncode:
        requested = current
    version = normalize_version(requested, current)
    changes = prepare_changes(ROOT, version, args.app_interface)
    tag = f"v{version}"
    print(f"Sabine {current_version(ROOT)} -> {version}, apps built with it need Sabine {app_interface(ROOT, version, changes)}")
    for name in changes:
        print(f"  update {name}")
    if args.dry_run:
        print(f"Would check sources, sign and push the release commit, wait for CI and the native host checks, sign and push {tag}, and wait for release artifacts.")
        return
    if git(ROOT, "branch", "--show-current") != "main":
        raise ValueError("release preparation requires the main branch")
    if git(ROOT, "status", "--porcelain"):
        raise ValueError("commit or discard existing changes before preparing a release")
    if not subprocess.run(["git", "rev-parse", "--verify", f"refs/tags/{tag}"], cwd=ROOT, capture_output=True).returncode:
        raise ValueError(f"{tag} already exists; inspect its release workflow instead of retagging")
    if not args.prepare:
        if not shutil.which("gh"):
            raise ValueError("GitHub CLI is required to validate and monitor publication")
        run("git", "fetch", "origin", "main", "--tags")
        if git(ROOT, "rev-parse", "HEAD") != git(ROOT, "rev-parse", "origin/main"):
            raise ValueError("local main must exactly match origin/main")
        if not subprocess.run(["git", "rev-parse", "--verify", f"refs/tags/{tag}"], cwd=ROOT, capture_output=True).returncode:
            raise ValueError(f"{tag} already exists on the remote")
        secrets = json.loads(run("gh", "secret", "list", "--repo", REPOSITORY, "--json", "name", capture=True))
        if not any(item["name"] == "SABINE_UPDATE_SIGNING_KEY" for item in secrets):
            raise ValueError("GitHub secret SABINE_UPDATE_SIGNING_KEY is not configured")
        immutable = json.loads(run("gh", "api", f"repos/{REPOSITORY}/immutable-releases", "-H", "X-GitHub-Api-Version: 2026-03-10", capture=True))
        if not immutable.get("enabled"):
            raise ValueError("immutable GitHub Releases must be enabled")
    for name, content in changes.items():
        (ROOT / name).write_text(content)
    check_sources()
    run("python3", "-B", "scripts/release/release_notes.py", tag, capture=True)
    run("git", "diff", "--check")
    if args.prepare:
        print(f"Prepared {tag}. Review and commit the changes; no tag or release was created.")
        return
    if changes:
        run("git", "add", "--", *changes)
        run("git", "commit", "-S", "-m", f"Prepare Sabine {version}")
        run("git", "push", "origin", "main")
    revision = git(ROOT, "rev-parse", "HEAD")
    wait_workflow("ci.yml", revision)
    wait_host_checks(revision)
    run("git", "tag", "-s", tag, "-m", f"Sabine {version}")
    run("git", "push", "origin", tag)
    wait_workflow("release.yml", revision)
    print(f"Published {tag}; normal soak and promotion policy still applies.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, subprocess.CalledProcessError) as error:
        print(f"Release stopped: {error}", file=sys.stderr)
        sys.exit(1)
