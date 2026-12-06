"""Build exact strict Script inputs for offline compilation."""
import json
from pathlib import Path


def inputs(child):
    seed = (
        '"use strict";\n'
        'globalThis.home = 90;\n'
        'globalThis.first = new Compartment({ __options__: true, globals: { home: 7, emit } });\n'
        'globalThis.second = new Compartment({ __options__: true, globals: { home: 8, emit } });\n'
        f'globalThis.saved = first.evaluate({json.dumps(child, ensure_ascii=True)});\n'
        'globalThis.kept = new Map([[1, saved.shared.inc], [2, { unrelated: 99 }]]);\n'
        'emit(new Uint8Array([kept.get(1)(), saved.shared.read(), saved.isolated.read(),\n'
        '  saved.shared.home(), home, saved.incAlias === kept.get(1) ? 1 : 0]));\n'
    )
    stages = {"seed": seed, "prefix": "globalThis.prefix = 41; emit(new Uint8Array([41]));"}
    for name, settle in [("fulfill", "saved.fulfill(5)"), ("reject", "saved.reject(22)")]:
        stages[name] = (
            'Promise.resolve().then(() => emit(new Uint8Array([1])));\n'
            f'{settle};\n'
            'Promise.resolve().then(() => emit(new Uint8Array([2])));\n'
        )
    stages["finish"] = (
        'Promise.resolve().then(() => emit(new Uint8Array([3])));\n'
        'saved.finish();\n'
        'Promise.resolve().then(() => emit(new Uint8Array([4])));\n'
    )
    stages["observe"] = (
        'emit(new Uint8Array([saved.shared.read(), saved.isolated.read(),\n'
        '  saved.shared.home(), home, saved.result === saved.resultAlias ? 1 : 0,\n'
        '  globalThis.prefix === 41 ? 1 : 0]));\n'
    )
    stages["mappedReopen"] = (
        'const homeProbe = "globalThis.home;";\n'
        'const childHome = first.evaluate(homeProbe);\n'
        'let secondRefused = 0;\n'
        'try { second.evaluate(homeProbe); } catch (error) {\n'
        '  secondRefused = error.name === "EvalError" ? 1 : 0;\n'
        '}\n'
        'emit(new Uint8Array([childHome, secondRefused]));\n'
    )
    return stages


if __name__ == "__main__":
    child = Path(__file__).with_name("child.js").read_bytes().decode("utf-8")
    print(json.dumps({"mapped": {"child": child, "homeProbe": "globalThis.home;"}, "trusted": inputs(child)}, indent=2))
