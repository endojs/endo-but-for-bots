import unittest
from copy import deepcopy

from admission import owners_ok, recipe_ok, review_ok


class AdmissionTests(unittest.TestCase):
    def assert_rejected(self, check, cases):
        for label, args in cases:
            with self.subTest(case=label):
                with self.assertRaises(ValueError):
                    check(*args)

    def test_owners(self):
        generated = "gen/A/src/f.rs"
        shared = "src/lib.rs"
        owners = {generated: ["A"], shared: ["A", "B"]}
        paths = set(owners)
        nodes = {"A", "B"}
        self.assertIsNone(owners_ok(paths, owners, nodes))

        self.assert_rejected(
            owners_ok,
            [
                ("missing path", (paths, {generated: ["A"]}, nodes)),
                ("extra path", (paths, {**owners, "src/extra.rs": ["A"]}, nodes)),
                ("empty owners", (paths, {**owners, shared: []}, nodes)),
                ("duplicate owner", (paths, {**owners, shared: ["A", "A"]}, nodes)),
                ("unknown owner", (paths, {**owners, shared: ["C"]}, nodes)),
                ("string owners", (paths, {**owners, shared: "A"}, nodes)),
                ("wrong generated owner", (paths, {**owners, generated: ["B"]}, nodes)),
                ("shared generated file", (paths, {**owners, generated: ["A", "B"]}, nodes)),
            ],
        )

    def test_recipe(self):
        path = "src/lib.rs"
        witness = "unit::test_checks_limit"
        owners = {path: ["A"]}
        requirements = {"REQ"}
        witnesses = {witness}
        entry = {
            "implementation": [path],
            "witnesses": [witness],
            "scope": "Checks the configured limit",
        }
        recipe = {"profile": 1, "features": ["limits"], "requirements": {"REQ": entry}}
        self.assertIsNone(recipe_ok(recipe, owners, requirements, witnesses))

        invalid = [
            ("nonobject", []),
            ("boolean profile", {**recipe, "profile": True}),
            ("zero profile", {**recipe, "profile": 0}),
            ("float profile", {**recipe, "profile": 1.0}),
            ("empty features", {**recipe, "features": []}),
            ("duplicate feature", {**recipe, "features": ["limits", "limits"]}),
            ("invalid feature type", {**recipe, "features": [42]}),
            ("missing requirement", {**recipe, "requirements": {}}),
            ("unknown requirement", {**recipe, "requirements": {"OTHER": entry}}),
        ]
        for field, value in [
            ("implementation", []),
            ("implementation", [path, path]),
            ("implementation", ["src/unowned.rs"]),
            ("implementation", path),
            ("witnesses", []),
            ("witnesses", [witness, witness]),
            ("witnesses", ["other::test_checks_limit"]),
            ("witnesses", [False]),
            ("scope", " \t"),
            ("scope", 1),
        ]:
            invalid.append(
                (
                    f"{field}={value!r}",
                    {**recipe, "requirements": {"REQ": {**entry, field: value}}},
                )
            )
        self.assert_rejected(
            recipe_ok,
            [
                (label, (candidate, owners, requirements, witnesses))
                for label, candidate in invalid
            ],
        )

    def test_review(self):
        digest = "a" * 64
        requirements = {"REQ"}
        mutant = {"name": "skip-limit", "outcome": "killed", "witness": "unit::limit"}
        roles = {
            "implementer": {"id": "impl", "packet": "b" * 64, "submission": "c" * 64},
            "checks": {"id": "tester", "packet": "b" * 64, "submission": "d" * 64},
            "adversary": {"id": "critic", "packet": "e" * 64, "submission": "f" * 64},
            "adjudicator": {"id": "judge", "packet": "0" * 64, "submission": "1" * 64},
        }
        review = {
            "inputs": digest,
            "roles": roles,
            "isolated": True,
            "blind": True,
            "clean": True,
            "requirements": {"REQ": {"mutants": [mutant], "verdict": "approved"}},
        }
        self.assertIsNone(review_ok(review, digest, requirements))

        invalid = [
            ("nonobject", []),
            ("wrong digest", {**review, "inputs": "9" * 64}),
            ("missing requirement", {**review, "requirements": {}}),
            (
                "extra requirement",
                {**review, "requirements": {**review["requirements"], "OTHER": review["requirements"]["REQ"]}},
            ),
            ("missing role", {**review, "roles": {k: v for k, v in roles.items() if k != "adversary"}}),
        ]
        for field in ("isolated", "blind", "clean"):
            for value in (False, 1):
                invalid.append((f"{field}={value!r}", {**review, field: value}))

        for role, field, value in [
            ("checks", "packet", "2" * 64),
            ("checks", "id", roles["implementer"]["id"]),
            ("checks", "submission", roles["implementer"]["submission"]),
            ("adversary", "id", " \t"),
            ("adjudicator", "packet", "z" * 64),
            ("adjudicator", "submission", "1" * 63),
        ]:
            candidate = deepcopy(review)
            candidate["roles"][role][field] = value
            invalid.append((f"{role}.{field}={value!r}", candidate))

        for field, value in [
            ("verdict", "rejected"),
            ("mutants", []),
            ("mutants", [mutant, {**mutant, "witness": "unit::another"}]),
            ("mutants", [{**mutant, "outcome": "survived"}]),
            ("mutants", [{**mutant, "name": " "}]),
            ("mutants", [{**mutant, "witness": "\t"}]),
            ("mutants", [mutant["name"]]),
        ]:
            candidate = deepcopy(review)
            candidate["requirements"]["REQ"][field] = value
            invalid.append((f"{field}={value!r}", candidate))

        self.assert_rejected(
            review_ok,
            [(label, (candidate, digest, requirements)) for label, candidate in invalid],
        )


if __name__ == "__main__":
    unittest.main()
