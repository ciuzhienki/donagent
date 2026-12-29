"""Offline worker checks with real signed commits and local remotes."""

import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import poll


class Worker(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = root = Path(temporary.name)
        self.state = root / "state"
        self.state.mkdir()
        self.source = root / "source"
        self.fork = root / "fork"
        self.key = root / "signing"
        self.config = {
            "machine": "arm",
            "project": "org/repo",
            "fork": "you/repo",
            "job": "compute",
            "image": "sha256:" + "a" * 64,
            "key": str(self.key),
            "output": "answers/test.txt",
            "minutes": 1,
        }
        env = patch.dict(
            os.environ,
            GIT_ALLOW_PROTOCOL="file",
            GIT_CONFIG_NOSYSTEM="1",
            GIT_CONFIG_GLOBAL=os.devnull,
            GIT_DEFAULT_HASH="sha1",
        )
        env.start()
        self.addCleanup(env.stop)
        poll.run(
            "ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "", "-f", self.key
        )
        self.public = self.key.with_suffix(".pub").read_text().strip()
        poll.run("git", "init", "-q", self.source)
        poll.run("git", "init", "-q", "--bare", self.fork)
        (self.source / "file").write_text("approved")
        poll.git(self.source, "add", "file")
        poll.git(
            self.source,
            "-c",
            "user.name=test",
            "-c",
            "user.email=t@localhost",
            "commit",
            "-m",
            "Start",
        )
        self.base = poll.git(self.source, "rev-parse", "HEAD").decode().strip()
        self.task = {
            "id": "one",
            "job": "compute",
            "issue": 19,
            "base": self.base,
            "expires": int(time.time()) + 900,
        }
        self.user = {"login": "you", "id": 7}
        self.project = {
            "id": 1,
            "full_name": "org/repo",
            "visibility": "public",
            "archived": False,
        }
        self.job = 'machines=["arm"]\npaths=["answers/test.txt"]\nlabel="compute"'
        self.responses = {
            "repos/org/repo": self.project,
            "repos/org/repo/commits/HEAD": {"sha": self.base},
            "repos/org/repo/compare/" + self.base + "..." + self.base: {
                "merge_base_commit": {"sha": self.base}
            },
            "repos/org/repo/issues/19": {
                "state": "open",
                "labels": [{"name": "compute"}],
            },
            "user": self.user,
            "repos/you/repo": {
                "owner": self.user,
                "full_name": "you/repo",
                "parent": self.project,
                "visibility": "public",
            },
        }
        self.moderation = b"ordinary"
        self.dispatches = []
        invoke = poll.run

        def call(*args, **kwargs):
            if str(args[0]).endswith("scripts/blocked"):
                return self.moderation
            if args[:3] == ("gh", "workflow", "run"):
                self.dispatches.append(args)
                return b""
            if args[0] == "gh":
                raise AssertionError(args)
            return invoke(*args, **kwargs)

        def contents(_project, _ref, name):
            if name.endswith(".json"):
                return json.dumps({"arm": self.task})
            return (
                f'[machines.arm]\nid=7\nkey="{self.public}"\n[jobs.compute]\n{self.job}'
            )

        for fixture in (
            patch.object(
                poll,
                "url",
                side_effect={
                    "org/repo": str(self.source),
                    "you/repo": str(self.fork),
                }.__getitem__,
            ),
            patch.object(poll, "api", side_effect=self.responses.__getitem__),
            patch.object(poll, "contents", side_effect=contents),
            patch.object(poll, "run", side_effect=call),
        ):
            fixture.start()
            self.addCleanup(fixture.stop)

    def test_return_once(self):
        with patch.object(poll, "compute", return_value=b"answer\n") as task:
            poll.poll(self.config, self.state)
            poll.poll(self.config, self.state)
            task.assert_called_once()
        ref = "refs/heads/answer/arm/one"
        signers = self.root / "allowed"
        signers.write_text("arm " + self.public + "\n")
        poll.git(
            self.fork,
            "-c",
            "gpg.ssh.allowedSignersFile=" + str(signers),
            "verify-commit",
            ref,
        )
        self.assertEqual(
            poll.git(self.fork, "ls-tree", "-r", "--name-only", ref),
            b"answers/test.txt\n",
        )
        self.assertEqual(
            poll.git(self.fork, "show", ref + ":answers/test.txt"), b"answer\n"
        )

    def test_automatic_submission(self):
        config = dict(self.config, runs="my-runs")
        with patch.object(poll, "compute", return_value=b"result"):
            poll.poll(config, self.state)
            poll.poll(config, self.state)
        self.assertEqual(len(self.dispatches), 1)
        request = self.dispatches[0]
        self.assertEqual(request[3:6], ("donagent.yml", "--repo", "you/my-runs"))
        self.assertIn("project=you/repo", request)
        self.assertIn("work=19", request)
        self.assertIn("answer=answer/arm/one", request)
        self.assertIn("agent=compute", request)

    def test_revocation(self):
        def revoke(*_):
            self.responses["repos/org/repo/issues/19"]["state"] = "closed"
            return b"discard"

        with (
            patch.object(poll, "compute", side_effect=revoke),
            patch.object(poll, "publish") as push,
        ):
            poll.poll(self.config, self.state)
            push.assert_not_called()

    def test_locally_revoked(self):
        config = self.root / "config.json"
        config.write_text("{}")
        with (
            patch.object(poll, "compute", return_value=b"data"),
            patch.object(poll, "publish") as push,
        ):
            poll.poll(self.config, self.state, config)
            push.assert_not_called()

    def test_failed_jobs_pause(self):
        with patch.object(poll, "compute", side_effect=ValueError) as task:
            for _ in range(3):
                self.assertRaises(ValueError, poll.poll, self.config, self.state)
            poll.poll(self.config, self.state)
            self.assertEqual(task.call_count, 3)
            self.moderation = b"verified"
            self.assertRaises(ValueError, poll.poll, self.config, self.state)
            self.assertEqual(task.call_count, 4)

    def test_output_paths(self):
        for name in ("answers/result", "answer", "answers/test.txt"):
            poll.validate(dict(self.config, output=name))
        for name in ("", "-option", "/answer", "out/", "a/../result", ".git/config"):
            self.assertRaises(ValueError, poll.validate, dict(self.config, output=name))

    def test_approval(self):
        for state in (b"paused", b"blocked"):
            self.moderation = state
            self.assertIsNone(poll.ticket(self.config))
        self.moderation = b"ordinary"
        self.assertRaises(
            ValueError, poll.ticket, dict(self.config, output="other.txt")
        )
        self.user["id"] = 8
        self.assertRaises(ValueError, poll.ticket, self.config)
        self.user["id"] = 7
        self.task["expires"] = 0
        self.assertIsNone(poll.ticket(self.config))
        self.task["command"] = "ignored"
        self.assertRaises(ValueError, poll.ticket, self.config)
        self.assertRaises(ValueError, poll.validate, dict(self.config, image="latest"))

    def test_isolation(self):
        docker = self.root / "docker"
        docker.write_text(
            '#!/bin/sh\nif [ "$1" = run ]; then printf "%s\\n" "$@" >"$ARGS"; cat >/dev/null; echo answer; fi\n'
        )
        docker.chmod(0o700)
        args = self.root / "args"
        with patch.dict(
            os.environ, PATH=str(self.root) + ":" + os.environ["PATH"], ARGS=str(args)
        ):
            data = poll.compute(self.source, self.config, self.base)
            with patch.object(poll, "LIMIT", 4):
                self.assertRaisesRegex(
                    ValueError,
                    "answer too large",
                    poll.compute,
                    self.source,
                    self.config,
                    self.base,
                )
        self.assertEqual(data, b"answer\n")
        options = args.read_text().splitlines()
        self.assertIn("--network=none", options)
        self.assertIn("--read-only", options)
        self.assertIn("--cap-drop=ALL", options)
        self.assertEqual(options[-2:], [self.config["image"], self.base])
        self.assertNotIn(str(self.key), options)


if __name__ == "__main__":
    unittest.main()
