"""Bounded public request and result shared by the client and the measured worker."""

import base64
import hashlib
import json
import re
from pathlib import PurePosixPath

REQUEST = 16 << 20
OUTPUT = 1 << 20
EVIDENCE = 2 << 20
REPLY = EVIDENCE + 2 * OUTPUT
VERSION = "donagent-tdx-v1"
VARIANT = {"phala": "dstack-tdx", "gcp": "dstack-gcp-tdx"}
MAX_FILES = 20000


def require(condition):
    if not condition:
        raise ValueError("invalid TDX job or evidence")


def encode(value):
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode()


def same(left, right):
    # Python considers True equal to 1. Compare JSON types too.
    return encode(left) == encode(right)


def decode(data):
    # Each field must have one meaning in both the signed record and the archive.
    def unique(pairs):
        fields = dict(pairs)
        require(len(fields) == len(pairs))
        return fields

    return json.loads(data, object_pairs_hook=unique)


def decode_response(response, limit):
    require(response.status == 200)
    data = response.read(limit + 1)
    require(len(data) <= limit and response.length in (None, 0))
    return decode(data)


def evidence_bytes(attestation):
    require(
        isinstance(attestation, str)
        and 0 < len(attestation) <= EVIDENCE
        and len(attestation) % 2 == 0
        and re.fullmatch("[0-9a-f]+", attestation)
    )
    return bytes.fromhex(attestation)


def answer_bytes(data):
    require(0 < len(data) <= OUTPUT and b"\0" not in data)
    data.decode("utf-8")
    return data


def digest(data):
    return hashlib.sha256(data).hexdigest()


def binding(request, answer):
    # Only a completed command with exit status zero and complete stdout reaches this point.
    return hashlib.sha512(
        b"donagent-tdx-v1\0exit=0\0"
        + hashlib.sha256(request).digest()
        + hashlib.sha256(answer).digest()
    ).hexdigest()


def path(name):
    item = PurePosixPath(name)
    require(
        item.parts
        and not item.is_absolute()
        and str(item) == name
        and not any(p in ("..", ".git") for p in item.parts)
        and not re.search(r"[\x00-\x1f]", name)
    )
    return name


def payload(job):
    # The worker checks the time separately. An audit may take place much later.
    pins, task, repo = job["pins"], job["task"], job["repository"]
    numbers = (
        job["run_id"],
        job["attempt"],
        job["issued_at"],
        task["number"],
        repo["id"],
    )
    require(
        job["version"] == VERSION
        and job["platform"] in VARIANT
        and all(type(n) is int and 0 < n < 1 << 64 for n in numbers)
        and task["kind"] == "issue"
        and repo["name"].strip()
        and job["job"].strip()
        and re.fullmatch("[0-9a-f]{40}([0-9a-f]{24})?", job["base"])
        and set(pins) == {"os", "kms", "compose", "measurement"}
        and all(
            re.fullmatch("[0-9a-f]{64}", field)
            for field in (
                *pins.values(),
                job["challenge"],
                job["plan_sha256"],
                task["sha256"],
            )
        )
        and job["command"].strip()
        and "\0" not in job["command"]
        and path(job["output"])
        and isinstance(job["files"], list)
        and 0 < len(job["files"]) <= MAX_FILES
    )
    request = encode(job)
    require(len(request) <= REQUEST)
    return request


def unpack(value):
    return base64.b64decode(value, validate=True)


def admission_key(key):
    require(re.fullmatch("[0-9a-f]{64}", key))
    return bytes.fromhex(key)


def phala_host(host):
    require(
        re.fullmatch(
            r"[a-z0-9-]+-8080\.dstack-pha[0-9]*-[a-z0-9-]+\.phala\.network", host
        )
    )
    return host
