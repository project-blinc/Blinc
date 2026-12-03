"""Skills.md is published as an agent skill that a client can find and verify."""

import functools
import hashlib
import http.server
import importlib.util
import json
from pathlib import Path
import tempfile
import threading
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("agent_skills", SCRIPTS / "agent_skills.py")
skills = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(skills)

SOURCE = "# Reference\n\nUse `div()` for layout.\n\nUnicode: café → ok\n"


class BuildTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.source = self.root / "Skills.md"
        self.source.write_text(SOURCE, encoding="utf-8")
        self.site = self.root / "site"
        self.index = skills.build(self.site, self.source)
        self.skill = self.site / ".well-known/agent-skills/blinc/SKILL.md"

    def test_the_index_lists_one_skill_in_the_form_the_rfc_asks_for(self):
        on_disk = json.loads((self.site / ".well-known/agent-skills/index.json").read_text())
        self.assertEqual(on_disk, self.index)
        self.assertEqual(on_disk["$schema"], "https://schemas.agentskills.io/discovery/0.2.0/schema.json")
        [entry] = on_disk["skills"]
        self.assertEqual(
            sorted(entry), ["description", "digest", "name", "type", "url"]
        )
        self.assertEqual(entry["name"], "blinc")
        self.assertEqual(entry["type"], "skill-md")
        self.assertEqual(entry["url"], "/.well-known/agent-skills/blinc/SKILL.md")
        self.assertRegex(entry["digest"], r"^sha256:[0-9a-f]{64}$")

    def test_the_digest_is_the_hash_of_the_bytes_that_are_served(self):
        [entry] = self.index["skills"]
        served = self.skill.read_bytes()
        self.assertEqual(entry["digest"], "sha256:" + hashlib.sha256(served).hexdigest())

    def test_skill_md_is_frontmatter_then_the_text_of_skills_md_unchanged(self):
        served = self.skill.read_bytes()
        fields = skills.frontmatter(served)
        self.assertEqual(fields, {"name": "blinc", "description": skills.DESCRIPTION})
        self.assertTrue(served.endswith(SOURCE.encode("utf-8")))
        body = served.split(b"\n---\n\n", 1)[1]
        self.assertEqual(body, SOURCE.encode("utf-8"))

    def test_the_description_in_the_index_is_the_one_in_the_frontmatter(self):
        [entry] = self.index["skills"]
        self.assertEqual(entry["description"], skills.frontmatter(self.skill.read_bytes())["description"])

    def test_building_twice_gives_the_same_bytes(self):
        first = (self.skill.read_bytes(), (self.site / ".well-known/agent-skills/index.json").read_bytes())
        skills.build(self.site, self.source)
        second = (self.skill.read_bytes(), (self.site / ".well-known/agent-skills/index.json").read_bytes())
        self.assertEqual(first, second)

    def test_a_change_to_skills_md_changes_the_digest(self):
        self.source.write_text(SOURCE + "More.\n", encoding="utf-8")
        again = skills.build(self.site, self.source)
        self.assertNotEqual(again["skills"][0]["digest"], self.index["skills"][0]["digest"])

    def test_the_name_and_the_description_follow_the_agent_skills_rules(self):
        self.assertRegex(skills.NAME, skills.NAME_PATTERN.pattern)
        self.assertLessEqual(len(skills.NAME), 64)
        self.assertTrue(0 < len(skills.DESCRIPTION) <= 1024)

    def test_the_real_skills_md_builds_and_verifies(self):
        site = self.root / "real"
        skills.build(site, skills.ROOT / "Skills.md")
        self.assertEqual(skills.verify_site(site), [])


class VerifyTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        source = self.root / "Skills.md"
        source.write_text(SOURCE, encoding="utf-8")
        self.site = self.root / "site"
        skills.build(self.site, source)
        self.index_path = self.site / ".well-known/agent-skills/index.json"
        self.skill = self.site / ".well-known/agent-skills/blinc/SKILL.md"

    def change_index(self, change):
        index = json.loads(self.index_path.read_text())
        change(index)
        self.index_path.write_text(json.dumps(index))

    def assertProblem(self, text):
        problems = skills.verify_site(self.site)
        self.assertTrue(any(text in p for p in problems), f"{text!r} not in {problems}")

    def test_a_built_site_is_clean(self):
        self.assertEqual(skills.verify_site(self.site), [])

    def test_changed_bytes_no_longer_match_the_digest(self):
        self.skill.write_bytes(self.skill.read_bytes() + b"extra\n")
        self.assertProblem("digest does not match")

    def test_a_missing_skill_file_is_reported(self):
        self.skill.unlink()
        self.assertProblem("is missing")

    def test_a_missing_index_is_reported(self):
        self.index_path.unlink()
        self.assertProblem("index.json is missing")

    def test_a_skill_md_without_frontmatter_is_reported(self):
        data = b"# No frontmatter\n"
        self.skill.write_bytes(data)
        self.change_index(lambda i: i["skills"][0].update(digest=skills.digest_of(data)))
        self.assertProblem("no frontmatter")

    def test_a_name_that_breaks_the_rules_is_reported(self):
        for name in ["Blinc", "-blinc", "blinc-", "bl--inc", "a" * 65, ""]:
            with self.subTest(name=name):
                self.change_index(lambda i, n=name: i["skills"][0].update(name=n))
                self.assertProblem("the name is not")

    def test_a_description_over_the_limit_is_reported(self):
        self.change_index(lambda i: i["skills"][0].update(description="x" * 1025))
        self.assertProblem("longer than 1024")

    def test_a_digest_in_another_form_is_reported(self):
        for digest in ["abc", "sha256:ABC", "md5:" + "0" * 32, "sha256:" + "0" * 63]:
            with self.subTest(digest=digest):
                self.change_index(lambda i, d=digest: i["skills"][0].update(digest=d))
                self.assertProblem("the digest is not sha256")

    def test_a_type_the_rfc_does_not_know_is_reported(self):
        self.change_index(lambda i: i["skills"][0].update(type="package"))
        self.assertProblem("the type is")

    def test_a_wrong_schema_or_no_skills_is_reported(self):
        self.change_index(lambda i: i.update({"$schema": "https://example.com/other.json"}))
        self.assertProblem("$schema")
        self.change_index(lambda i: i.update({"skills": []}))
        self.assertProblem("at least one skill")


class Handler(http.server.SimpleHTTPRequestHandler):
    cors = True

    def end_headers(self):
        if self.cors:
            self.send_header("Access-Control-Allow-Origin", "*")
        super().end_headers()

    def log_message(self, *args):
        pass


class NoCors(Handler):
    cors = False


class OriginTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        root = Path(self.temporary.name)
        source = root / "Skills.md"
        source.write_text(SOURCE, encoding="utf-8")
        self.site = root / "site"
        skills.build(self.site, source)

    def serve(self, handler=Handler):
        server = http.server.ThreadingHTTPServer(
            ("127.0.0.1", 0), functools.partial(handler, directory=str(self.site))
        )
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        return f"http://127.0.0.1:{server.server_address[1]}"

    def test_a_server_that_publishes_the_skill_is_clean(self):
        self.assertEqual(skills.verify_origin(self.serve(), attempts=1), [])

    def test_a_server_without_cors_is_reported(self):
        problems = skills.verify_origin(self.serve(NoCors), attempts=1)
        self.assertTrue(any("Access-Control-Allow-Origin" in p for p in problems), problems)

    def test_changed_bytes_on_the_server_are_reported(self):
        (self.site / ".well-known/agent-skills/blinc/SKILL.md").write_bytes(b"---\nname: blinc\n---\n")
        problems = skills.verify_origin(self.serve(), attempts=1)
        self.assertTrue(any("digest does not match" in p for p in problems), problems)

    def test_a_server_that_does_not_publish_an_index_is_reported(self):
        (self.site / ".well-known/agent-skills/index.json").unlink()
        problems = skills.verify_origin(self.serve(), attempts=1)
        self.assertTrue(any("cannot read" in p for p in problems), problems)


if __name__ == "__main__":
    unittest.main()
