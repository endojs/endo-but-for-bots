import re


_SHA256 = re.compile(r"[0-9a-fA-F]{64}")
_GENERATED_SOURCE = re.compile(r"gen/([^/]+)/src/.+\.rs")


def _object(value, label, fields=None):
    if not isinstance(value, dict):
        raise ValueError(f"{label} must be an object")
    if fields is not None and set(value) != fields:
        raise ValueError(f"{label} must have exactly these fields: {', '.join(sorted(fields))}")
    return value


def _text(value, label):
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{label} must be a nonblank string")
    return value


def _sha256(value, label):
    if not isinstance(value, str) or not _SHA256.fullmatch(value):
        raise ValueError(f"{label} must be a hexadecimal SHA-256 digest")
    return value.lower()


def _unique_strings(value, label, allowed=None):
    if not isinstance(value, list) or not value:
        raise ValueError(f"{label} must be a nonempty list")
    seen = set()
    for entry in value:
        _text(entry, f"{label} entry")
        if entry in seen:
            raise ValueError(f"{label} contains duplicate entry {entry!r}")
        if allowed is not None and entry not in allowed:
            raise ValueError(f"{label} contains unknown entry {entry!r}")
        seen.add(entry)


def owners_ok(paths, owners, nodes):
    """Validate complete source ownership."""
    if not isinstance(paths, set) or not isinstance(nodes, set):
        raise ValueError("paths and nodes must be sets")
    for node in nodes:
        _text(node, "behavior ID")
    _object(owners, "owners")
    for path in paths:
        _text(path, "source path")
        if any(part in {"", ".", ".."} for part in path.split("/")):
            raise ValueError(f"source path must be a normalized relative POSIX path: {path!r}")
    missing = paths - owners.keys()
    extra = owners.keys() - paths
    if missing or extra:
        raise ValueError(f"ownership coverage mismatch: missing {missing!r}, extra {extra!r}")
    for path, ids in owners.items():
        _unique_strings(ids, f"owners of {path!r}", nodes)
        generated = _GENERATED_SOURCE.fullmatch(path)
        if generated and ids != [generated[1]]:
            raise ValueError(f"{path!r} must be owned only by {generated[1]!r}")


def recipe_ok(recipe, owners, requirements, witnesses):
    """Validate the recipe's selected requirements and registrations."""
    _object(recipe, "recipe", {"profile", "features", "requirements"})
    profile = recipe["profile"]
    if type(profile) is not int or profile <= 0:
        raise ValueError("recipe.profile must be a positive integer")
    _unique_strings(recipe["features"], "recipe.features")
    selected = _object(recipe["requirements"], "recipe.requirements")
    if not selected:
        raise ValueError("recipe.requirements must select at least one requirement")
    for req_id, entry in selected.items():
        _text(req_id, "recipe requirement ID")
        if req_id not in requirements:
            raise ValueError(f"unknown requirement {req_id!r}")
        label = f"recipe requirement {req_id!r}"
        _object(entry, label, {"implementation", "witnesses", "scope"})
        _unique_strings(entry["implementation"], f"{label} implementation", owners)
        _unique_strings(entry["witnesses"], f"{label} witnesses", witnesses)
        for witness in entry["witnesses"]:
            target, separator, test = witness.partition("::")
            if not separator or not target.strip() or not test.strip():
                raise ValueError(f"{label} witness must use target::test: {witness!r}")
        _text(entry["scope"], f"{label} scope")


def review_ok(review, digest, requirements):
    """Validate an affirmative review against its inputs and requirements."""
    _object(review, "review", {"inputs", "roles", "isolated", "blind", "clean", "requirements"})
    if _sha256(review["inputs"], "review.inputs") != _sha256(digest, "expected digest"):
        raise ValueError("review.inputs does not match the expected digest")
    for flag in ("isolated", "blind", "clean"):
        if review[flag] is not True:
            raise ValueError(f"review.{flag} must be true")

    roles = _object(review["roles"], "review.roles", {"implementer", "checks", "adversary", "adjudicator"})
    ids = set()
    packets = {}
    submissions = {}
    for role, entry in roles.items():
        label = f"review role {role!r}"
        _object(entry, label, {"id", "packet", "submission"})
        role_id = _text(entry["id"], f"{label} ID")
        if role_id in ids:
            raise ValueError(f"{label} reuses role ID {role_id!r}")
        ids.add(role_id)
        packets[role] = _sha256(entry["packet"], f"{label} packet")
        submissions[role] = _sha256(entry["submission"], f"{label} submission")
    if packets["implementer"] != packets["checks"]:
        raise ValueError("implementer and checks must have identical packet hashes")
    if submissions["implementer"] == submissions["checks"]:
        raise ValueError("implementer and checks must have different submission hashes")

    reviewed = _object(review["requirements"], "review.requirements")
    missing = requirements - reviewed.keys()
    extra = reviewed.keys() - requirements
    if missing or extra:
        raise ValueError(f"review requirement mismatch: missing {missing!r}, extra {extra!r}")
    for req_id, entry in reviewed.items():
        label = f"review requirement {req_id!r}"
        _object(entry, label, {"mutants", "verdict"})
        if entry["verdict"] != "approved":
            raise ValueError(f"{label} verdict must be approved")
        mutants = entry["mutants"]
        if not isinstance(mutants, list) or not mutants:
            raise ValueError(f"{label} must have a nonempty mutant list")
        names = set()
        for mutant in mutants:
            _object(mutant, f"{label} mutant", {"name", "outcome", "witness"})
            name = _text(mutant["name"], f"{label} mutant name")
            if name in names:
                raise ValueError(f"{label} contains duplicate mutant {name!r}")
            names.add(name)
            if mutant["outcome"] != "killed":
                raise ValueError(f"{label} mutant {name!r} outcome must be killed")
            _text(mutant["witness"], f"{label} mutant {name!r} witness")
