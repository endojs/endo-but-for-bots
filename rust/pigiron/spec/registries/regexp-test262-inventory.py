"""Generate the RegExp case table from the pinned inventory and native report."""

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import re


REGEXP = "test/built-ins/RegExp/"
LITERAL = "test/language/literals/regexp/"
STAGING = "test/staging/sm/RegExp/"
PROTOTYPE = REGEXP + "prototype/"
PREFIXES = (
    REGEXP,
    LITERAL,
    STAGING,
    "test/staging/built-ins/RegExp/",
    "test/annexB/built-ins/RegExp/",
    "test/annexB/language/literals/regexp/",
    "test/built-ins/RegExpStringIteratorPrototype/",
    "test/language/statements/class/subclass/builtin-objects/RegExp/",
)
FEATURES = {
    "regexp-unicode-property-escapes": "future-properties",
    "regexp-modifiers": "future-control",
    "regexp-named-groups": "future-control",
    "regexp-duplicate-named-groups": "future-control",
    "regexp-lookbehind": "future-control",
    "RegExp.escape": "future-escape",
    "legacy-regexp": "legacy",
    "regexp-v-flag": "future-unicode-sets",
    "regexp-match-indices": "indices",
    "regexp-dotall": "flags-getters",
}
GETTERS = {
    "dotAll", "flags", "global", "hasIndices", "ignoreCase", "multiline",
    "source", "sticky", "unicode", "unicodeSets",
}
# These v-tagged originals exercise the public getter or u/v rejection.
# A single positive v pattern anywhere in an original keeps it in the audit.
V_GETTER_CONTROLS = {
    PROTOTYPE + "unicodeSets/" + name + ".js"
    for name in (
        "length", "name", "prop-desc", "this-val-invalid-obj",
        "this-val-non-obj", "this-val-regexp-prototype",
    )
} | {
    PROTOTYPE + "unicodeSets/uv-flags.js",
    PROTOTYPE + "unicodeSets/uv-flags-constructor.js",
}
PROJECTION = {
    PROTOTYPE + "exec/" + name + ".js"
    for name in ("u-lastindex-adv", "u-lastindex-value", "u-captured-value")
} | {REGEXP + "match-indices/indices-array-unicode-match.js"}
FORWARD_REFERENCES = {
    REGEXP + "S15.10.2.11_A1_T5.js",
    REGEXP + "S15.10.2.11_A1_T7.js",
}
UNNAMED_INDICES = REGEXP + "match-indices/indices-groups-object-undefined.js"
CUSTOM_EXEC = STAGING + "RegExpExec-exec-type-check.js"
PROTOCOL_DIR = re.compile(
    r"^test/(?:annexB/)?built-ins/(?:RegExp/prototype/Symbol\."
    r"(?:match|matchAll|replace|search|split)/|RegExpStringIteratorPrototype/)"
)
STRING_PROTOCOL = re.compile(
    r"^test/(?:annexB/built-ins/|staging/(?:sm|built-ins)/|built-ins/)String/"
    r"prototype/(?:match|matchAll|replace|replaceAll|search|split)/"
)
STAGING_PROTOCOL = re.compile(
    r"^(?:match|replace|search|split)(?:-|\.)|^lastIndex-(?:match|search)|"
    r"^RegExpExec-(?:exec|return)\.js$"
)
CROSS_CONTEXT = re.compile(r"regexp|regular.expression.literal|regularexpressionliteral", re.I)


def family(path, features):
    if path.startswith("test/annexB/"):
        return "legacy"
    if PROTOCOL_DIR.match(path) or STRING_PROTOCOL.match(path):
        return "future-protocol"
    if path.startswith(STAGING) and STAGING_PROTOCOL.match(Path(path).name):
        return "future-protocol"
    if path == CUSTOM_EXEC:
        return "custom-exec"
    if path in PROJECTION:
        return "unicode-projection"
    if path in FORWARD_REFERENCES:
        return "future-control-forward-references"
    if path == UNNAMED_INDICES:
        return "indices"
    if path in V_GETTER_CONTROLS:
        return "flags-getters"
    for feature, obligation in FEATURES.items():
        if feature in features and obligation.startswith(("future-", "legacy")):
            return obligation
    if path.startswith(REGEXP + "unicodeSets/") or path.startswith(
        PROTOTYPE + "unicodeSets/breaking-change-"
    ):
        return "future-unicode-sets"
    for directory, obligation in (
        ("property-escapes/", "future-properties"),
        ("escape/", "future-escape"),
        ("regexp-modifiers/", "future-control"),
        ("lookBehind/", "future-control"),
        ("named-groups/", "future-control"),
        ("match-indices/", "indices"),
    ):
        if path.startswith((REGEXP + directory, LITERAL + directory)):
            return obligation
    if re.search(r"look(?:ahead|behind)|back.reference|S15\.10\.2\.8_A3_T", path, re.I):
        return "future-control"
    if path == LITERAL + "u-surrogate-pairs-atom-escape-decimal.js":
        return "future-control"
    if path.startswith(PROTOTYPE):
        member = path.removeprefix(PROTOTYPE).split("/")[0]
        if member in GETTERS:
            return "flags-getters"
        if member in {"exec", "test", "toString"}:
            return member
    if path.startswith(REGEXP):
        return "construction" if re.search(
            r"^(?:S15\.10\.[345]|15\.10\.4\.1-|from-regexp-like|call_with_|"
            r"proto-from-ctor|is-a-constructor|duplicate-flags|valid-flags|lastIndex|"
            r"prop-desc|Symbol\.species/)", path.removeprefix(REGEXP)
        ) else "pattern-review"
    if path.startswith(LITERAL):
        if re.match(r"u-(?:surrogate-pairs|astral)", Path(path).name):
            return "escape-pairs"
        return "literal"
    if path.startswith(STAGING + "constructor-"):
        return "construction"
    if path.startswith("test/language/"):
        return "literal-context"
    return next((label for tag, label in FEATURES.items() if tag in features),
                "related-review")


# A deliberately conservative, explicit subset for development. The surrounding
# audit keeps mixed and unreviewed originals, including legacy Sputnik tests.
DEVELOPMENT_PATHS = V_GETTER_CONTROLS | {CUSTOM_EXEC} | {
    LITERAL + name + ".js"
    for name in (
        "early-err-bad-flag", "early-err-dup-flag", "early-err-flags-unicode-escape",
        "early-err-pattern", "invalid-braced-quantifier-exact",
        "invalid-braced-quantifier-lower", "invalid-braced-quantifier-range",
        "invalid-quantifier-out-of-order", "inequality", "lastIndex",
        "u-astral", "u-astral-char-class-invert", "u-null-character-escape",
        "u-surrogate-pairs", "u-surrogate-pairs-atom-char-class",
        "u-surrogate-pairs-atom-dot", "u-surrogate-pairs-atom-escape-char-class",
    )
} | {
    REGEXP + name + ".js"
    for name in (
        "call_with_non_regexp_same_constructor", "call_with_regexp_match_falsy",
        "call_with_regexp_not_same_constructor", "duplicate-flags",
        "from-regexp-like", "from-regexp-like-flag-override",
        "from-regexp-like-get-ctor-err", "from-regexp-like-get-flags-err",
        "from-regexp-like-get-source-err", "from-regexp-like-short-circuit",
        "is-a-constructor", "lastIndex", "prop-desc", "valid-flags-y",
    )
} | {
    PROTOTYPE + "flags/" + name + ".js"
    for name in (
        "coercion-dotall", "coercion-global", "coercion-hasIndices",
        "coercion-ignoreCase", "coercion-multiline", "coercion-sticky",
        "coercion-unicode", "get-order", "length", "name", "prop-desc",
        "rethrow", "return-order", "this-val-non-obj", "this-val-regexp-prototype",
    )
} | {
    PROTOTYPE + member + "/" + name + ".js"
    for member in ("exec", "test")
    for name in (
        "not-a-constructor", "name", "y-init-lastindex", "y-fail-lastindex",
        "y-fail-lastindex-no-write", "y-fail-return", "y-set-lastindex",
    )
} | {
    PROTOTYPE + "exec/" + name + ".js"
    for name in (
        "failure-g-lastindex-reset", "failure-lastindex-access",
        "failure-lastindex-set", "success-g-lastindex-no-access",
        "success-lastindex-access",
    )
} | {
    REGEXP + "match-indices/" + name + ".js"
    for name in (
        "indices-array-element", "indices-array-matched", "indices-array-properties",
        "indices-array-unmatched",
        "indices-groups-object-undefined", "indices-property", "no-indices-array",
    )
}


REVISION = "380d42b73e4b386bdd4364655ca130b03c3ba735"
TREE = "2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0"
FROZEN_CASES = "6c145133cffb952b4d2408443172b058b8880b5a327cbb411739bfdb4852b04e"
METADATA = ("flags", "features", "includes", "locale", "negative")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def index(report):
    cases = {f"{row['path']}#{row['variant']}": row for row in report["cases"]}
    require(len(cases) == len(report["cases"]), "duplicate case ID")
    require(report["corpusRevision"] == REVISION, "unexpected corpus revision")
    require(report["corpusTreeSha256"] == TREE, "unexpected corpus tree")
    return cases


def inventory(corpus, inventory_path, frozen_path):
    native = json.loads(frozen_path.read_bytes())
    require(native["target"] == "native" and native["scriptProfile"] == 42
            and native["shard"] is None and "diagnostic" not in native,
            "expected the complete original-harness native profile-42 report")
    baseline = index(native)
    digest = sha256()
    for row in sorted(baseline.values(), key=lambda case: (case["path"], case["variant"])):
        digest.update(json.dumps(row, sort_keys=True, separators=(",", ":")).encode("ascii"))
        digest.update(b"\n")
    require(digest.hexdigest() == FROZEN_CASES, "native case records differ from the frozen run")
    current = index(json.loads(inventory_path.read_bytes()))
    require(current.keys() == baseline.keys(), "case denominator changed")
    require(DEVELOPMENT_PATHS <= {row["path"] for row in current.values()},
            "an explicitly reviewed path is absent")
    for case_id, row in current.items():
        old = baseline[case_id]
        require(all(row.get(key) == old.get(key) for key in METADATA), case_id)
        runnable = row["outcome"] == "unexecuted"
        if runnable:
            require(old["outcome"] not in ("excluded", "unclassified"), case_id)
        else:
            require((row["outcome"], row.get("reason")) ==
                    (old["outcome"], old.get("reason")), case_id)
        path = row["path"]
        features = row.get("features", [])
        relevant = (
            path.startswith(PREFIXES)
            or any(tag in FEATURES for tag in features)
            or CROSS_CONTEXT.search(path)
            or (STRING_PROTOCOL.match(path) and
                re.search(r"RegExp|Symbol\.(?:match|matchAll|replace|search|split)",
                          (corpus / path).read_text(encoding="utf-8")))
        )
        if not relevant:
            continue
        group = family(path, features)
        selection = "inventory"
        if runnable:
            require(path not in DEVELOPMENT_PATHS or not group.startswith("future-"),
                    f"future obligation in development: {case_id}")
            selection = "development" if path in DEVELOPMENT_PATHS else "audit"
        negative = row.get("negative", {})
        source = (corpus / path).read_bytes()
        yield (
            case_id, selection, group, negative.get("phase", "positive"),
            negative.get("type", ""), str(len(source)), sha256(source).hexdigest(),
            ",".join(row.get("flags", [])), ",".join(features),
            ",".join(row.get("includes", [])), old["outcome"], old.get("reason", ""),
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("inventory", type=Path)
    parser.add_argument("native_full_42", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    rows = sorted(inventory(args.corpus, args.inventory, args.native_full_42))
    header = ("id", "selection", "family", "phase", "error_type", "source_bytes",
              "source_sha256", "flags", "features", "includes", "native42_outcome",
              "native42_reason")
    table = [header, *rows]
    require(not any(re.search(r"[\t\n\r]", field) for row in table for field in row),
            "invalid TSV field")
    args.output.write_text("".join("\t".join(row) + "\n" for row in table),
                           encoding="utf-8", newline="\n")
    for selection in ("development", "audit", "inventory"):
        print(selection, dict(sorted(Counter(
            row[10] for row in rows if row[1] == selection
        ).items())))


if __name__ == "__main__":
    main()
