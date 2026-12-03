#!/usr/bin/env python3
"""Publish Skills.md as an agent skill, as the Agent Skills Discovery RFC (version 0.2.0) describes.

`build` writes two files into an assembled site directory:

    .well-known/agent-skills/index.json
    .well-known/agent-skills/blinc/SKILL.md

SKILL.md is Skills.md behind the YAML frontmatter that a skill needs. The index names it and gives
the sha256 of the bytes written, so the digest cannot drift from the file. `verify` checks an
assembled site on disk, or a published origin over HTTP, against the same rules.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
SCHEMA = "https://schemas.agentskills.io/discovery/0.2.0/schema.json"
BASE = ".well-known/agent-skills"
NAME = "blinc"
DESCRIPTION = (
    "Reference for writing Blinc UI code in Rust: the crates and imports, reactive state, "
    "CSS-first styling, elements and layout, events, widgets, the cn component library, "
    "animation, canvas and flow shaders, and tests with the headless recorder. Use it when "
    "you write or change code that uses the Blinc crates."
)

NAME_PATTERN = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
DIGEST_PATTERN = re.compile(r"^sha256:[0-9a-f]{64}$")
TYPES = ("skill-md", "archive")
MARKDOWN_TYPES = ("text/markdown", "text/plain")


def skill_document(source):
    """The bytes of SKILL.md: frontmatter, a blank line, then the text of `source`."""
    frontmatter = f"---\nname: {NAME}\ndescription: {json.dumps(DESCRIPTION)}\n---\n\n"
    return frontmatter.encode("utf-8") + source


def digest_of(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def skill_url(name):
    return f"/{BASE}/{name}/SKILL.md"


def build(site, source):
    """Write the skill and its index into `site`. Returns the index."""
    document = skill_document(Path(source).read_bytes())
    skill = Path(site) / BASE / NAME / "SKILL.md"
    skill.parent.mkdir(parents=True, exist_ok=True)
    skill.write_bytes(document)
    index = {
        "$schema": SCHEMA,
        "skills": [
            {
                "name": NAME,
                "type": "skill-md",
                "description": DESCRIPTION,
                "url": skill_url(NAME),
                "digest": digest_of(document),
            }
        ],
    }
    (Path(site) / BASE / "index.json").write_text(json.dumps(index, indent=2) + "\n")
    return index


def frontmatter(document):
    """The `name` and `description` of a SKILL.md, or None without frontmatter."""
    text = document.decode("utf-8")
    match = re.match(r"---\n(.*?)\n---\n", text, re.S)
    if not match:
        return None
    fields = {}
    for line in match.group(1).splitlines():
        key, _, value = line.partition(":")
        value = value.strip()
        fields[key.strip()] = json.loads(value) if value.startswith('"') else value
    return fields


def problems_in(index, fetch):
    """What is wrong with `index`. `fetch(url)` gives (content type, bytes) or raises OSError."""
    problems = []
    if index.get("$schema") != SCHEMA:
        problems.append(f"$schema is {index.get('$schema')!r}, not {SCHEMA}")
    skills = index.get("skills")
    if not isinstance(skills, list) or not skills:
        return problems + ["skills is not a list with at least one skill"]
    for entry in skills:
        name = entry.get("name", "")
        where = f"skill {name!r}"
        if not NAME_PATTERN.match(name) or len(name) > 64:
            problems.append(f"{where}: the name is not 1 to 64 lowercase letters, digits and hyphens")
        if entry.get("type") not in TYPES:
            problems.append(f"{where}: the type is {entry.get('type')!r}")
        description = entry.get("description", "")
        if not description or len(description) > 1024:
            problems.append(f"{where}: the description is empty or longer than 1024 characters")
        if not DIGEST_PATTERN.match(entry.get("digest", "")):
            problems.append(f"{where}: the digest is not sha256: and 64 lowercase hex digits")
            continue
        try:
            content_type, data = fetch(entry.get("url", ""))
        except OSError as error:
            problems.append(f"{where}: cannot read {entry.get('url')}: {error}")
            continue
        if digest_of(data) != entry["digest"]:
            problems.append(f"{where}: the digest does not match the bytes at {entry['url']}")
        if entry.get("type") == "skill-md":
            if content_type is not None and content_type.split(";")[0].strip() not in MARKDOWN_TYPES:
                problems.append(f"{where}: SKILL.md is served as {content_type}")
            fields = frontmatter(data)
            if fields is None:
                problems.append(f"{where}: SKILL.md has no frontmatter")
            else:
                if fields.get("name") != name:
                    problems.append(f"{where}: the frontmatter name is {fields.get('name')!r}")
                if fields.get("description") != description:
                    problems.append(f"{where}: the frontmatter description differs from the index")
    return problems


def verify_site(site):
    """Check the index in an assembled site directory."""
    site = Path(site)
    index_path = site / BASE / "index.json"
    if not index_path.is_file():
        return [f"{index_path} is missing"]

    def fetch(url):
        path = site / urllib.parse.urlsplit(url).path.lstrip("/")
        if not path.is_file():
            raise FileNotFoundError(f"{path} is missing")
        return None, path.read_bytes()

    return problems_in(json.loads(index_path.read_text()), fetch)


def verify_origin(origin, attempts=4, wait=5.0):
    """Check the index a server publishes. A new deploy may take a moment to reach every edge."""
    base = origin.rstrip("/") + "/"
    index_url = urllib.parse.urljoin(base, f"{BASE}/index.json")
    problems = []
    for attempt in range(attempts):
        problems = _verify_origin_once(base, index_url)
        if not problems:
            return []
        if attempt + 1 < attempts:
            time.sleep(wait)
    return problems


def _verify_origin_once(base, index_url):
    def get(url):
        # The skill is read by agents that send no browser headers.
        request = urllib.request.Request(url, headers={"User-Agent": "blinc-agent-skills-check"})
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.headers.get("Content-Type"), response.read(), response.headers
        except urllib.error.URLError as error:
            if isinstance(error, urllib.error.HTTPError):
                error.close()
            raise OSError(error) from error

    try:
        content_type, body, headers = get(index_url)
    except OSError as error:
        return [f"cannot read {index_url}: {error}"]
    problems = []
    if (content_type or "").split(";")[0].strip() != "application/json":
        problems.append(f"the index is served as {content_type}, not application/json")
    if headers.get("Access-Control-Allow-Origin") != "*":
        problems.append("the index has no Access-Control-Allow-Origin: *")
    try:
        index = json.loads(body)
    except ValueError as error:
        return problems + [f"the index is not JSON: {error}"]

    def fetch(url):
        content_type, data, _ = get(urllib.parse.urljoin(index_url, url))
        return content_type, data

    return problems + problems_in(index, fetch)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    make = commands.add_parser("build", help="write the skill and its index into a site directory")
    make.add_argument("--site", required=True, type=Path)
    make.add_argument("--source", type=Path, default=ROOT / "Skills.md")
    check = commands.add_parser("verify", help="check a site directory or a published origin")
    where = check.add_mutually_exclusive_group(required=True)
    where.add_argument("--site", type=Path)
    where.add_argument("--origin")
    args = parser.parse_args()

    if args.command == "build":
        index = build(args.site, args.source)
        for entry in index["skills"]:
            print(f"{entry['name']}: {entry['url']} {entry['digest']}")
        return 0
    problems = verify_site(args.site) if args.site else verify_origin(args.origin)
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    if not problems:
        print("agent skills index: ok")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
