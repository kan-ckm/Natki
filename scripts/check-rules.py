#!/usr/bin/env python3
"""Checks the source against the project's own rules, the ones the compiler can't see.

Some rules must always hold. Others were broken before this check existed, so scripts/rules-baseline.json
keeps how many times each file breaks them: a file may get better but never worse.

  scripts/check-rules.py            check, and list what got worse
  scripts/check-rules.py --update   keep the counts as they are now, after fixing some
"""
import collections
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASELINE = ROOT / "scripts" / "rules-baseline.json"
IDENTITY = {
    "core/src/updater.rs": 'pub const REPO: &str = "kan-ckm/Natki";',
    "native/src/shell/integrations.rs": 'GITHUB_URL: &str = "https://github.com/kan-ckm/Natki";',
    "scripts/nfpm.yaml": "homepage: https://github.com/kan-ckm/Natki",
    "mobile/android/app/src/main/java/app/natki/mobile/update/GitHubUpdater.kt": 'repo: String = "kan-ckm/Natki"',
}
PRIVATE = re.compile(r"(^|/)(AGENTS\.md|CLAUDE\.md|\.graphifyignore|local\.properties|\.env(\..*)?|[^/]*\.(keystore|jks|p12|pfx))$|^(mobile/)?(docs|\.agents|graphify-out)/")
STRING = r'"((?:[^"\\]|\\.)*)"'
MAX_ARGS = 7
SERVICES = ("Spotify", "Apple Music", "YouTube Music")

hard, soft = [], collections.defaultdict(lambda: collections.defaultdict(list))


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n")[:-1]


def without_tests(path, src):
    if path.name.endswith("tests.rs"):
        return ""
    # raw strings can hold closing braces of their own
    shown = src
    src = re.sub(r'r(#+)"(.*?)"\1', lambda m: re.sub(r"[^\n]", " ", m[0]), src, flags=re.S)
    # blank out #[cfg(test)] items but keep the lines, so the numbers still point at the right place
    for m in reversed(list(re.finditer(r"^( *)#\[cfg\(test\)\]\n(?: *#\[[^\n]*\n)*", src, re.M))):
        first = src[m.end():].split("\n", 1)[0]
        if first.rstrip().endswith("{"):
            close = src.find("\n" + m[1] + "}", m.end())
            end = len(src) if close < 0 else close + len(m[1]) + 2
        else:
            end = m.end() + len(first)
        shown = shown[: m.start()] + "\n" * shown.count("\n", m.start(), end) + shown[end:]
    return shown


def line_of(src, at):
    return src.count("\n", 0, at) + 1


def closing(src, at):
    depth, i, pairs = 0, at, {"(": 1, ")": -1}
    while i < len(src):
        s = re.compile(STRING).match(src, i)
        if s:
            i = s.end()
            continue
        depth += pairs.get(src[i], 0)
        if depth == 0:
            return i
        i += 1
    return len(src) - 1


def count_args(args):
    # generics like Option<Fn(A, B) -> C> hold commas too
    args, depth, n = args.replace("->", "").strip().rstrip(","), 0, 1
    for c in args:
        depth += c in "(<[{"
        depth -= c in ")>]}"
        n += c == "," and depth == 0
    return n if args else 0


def shape(text):
    return re.sub(r"\{[^}]*\}", "{}", text)


def translated():
    """What every language can say. Vietnamese is the fullest table, the others must have each of its strings the app still uses."""
    keys = {
        path.stem: set(re.findall(r"^\s*\(\s*" + STRING + r"\s*,", path.read_text(), re.M))
        for path in sorted((ROOT / "native/src/i18n").glob("*.rs"))
        if path.stem != "mod"
    }
    absent = {name: keys["vi"] - own for name, own in keys.items() if name != "vi"}
    code = ""
    if any(absent.values()):
        files = [p for top in ("native/src", "core/src") for p in (ROOT / top).rglob("*.rs") if p.parent.name != "i18n"]
        code = plain(re.sub(r"\\\n\s*", "", "\n".join(p.read_text() for p in files)))
    for name, own in keys.items():
        for key in sorted(own - keys["vi"]):
            hard.append(f'native/src/i18n/{name}.rs: "{key}" is not in vi.rs')
        for key in sorted(k for k in absent.get(name, ()) if plain(k) in code):
            hard.append(f'native/src/i18n/{name}.rs: "{key}" has no translation')
    return set.intersection(*({shape(k) for k in own} for own in keys.values()))


def plain(text):
    return re.sub(r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m[1], 16)), text).replace('\\"', '"')


def check_source(path, name, known):
    raw = path.read_text()
    src = without_tests(path, raw)
    code = re.sub(r"//[^\n]*", "", src)
    for m in re.finditer(r"^\s*#!?\[allow\(([^)]*)\)\]", src, re.M):
        for lint in ("dead_code", "unused_imports", "clippy::too_many_arguments"):
            if lint in m[1]:
                hard.append(f"{name}:{line_of(src, m.end())}: allow({lint}) hides the problem, fix it instead")
    for m in re.finditer(r"Regex::new\(\s*r?#*\"", src):
        if not re.search(r"LazyLock|get_or_init", src[max(0, m.start() - 400): m.start()].rsplit(";", 1)[-1]):
            hard.append(f"{name}:{line_of(src, m.start())}: a fixed regex belongs in a static LazyLock")
    for m in re.finditer(r"\bfn (\w+)(?:<[^(]*>)?\(", code):
        end = closing(code, m.end() - 1)
        n = count_args(code[m.end(): end])
        # a declaration without a body is someone else's signature
        if n > MAX_ARGS and re.search(r"[{;]", code[end:])[0] == "{":
            soft["long-parameter-list"][name].append(f"{m[1]} takes {n}")
    for m in re.finditer(r"\.bg\(Color::(?:WHITE|BLACK)\)", src):
        soft["hard-coded-colour"][name].append(f"line {line_of(src, m.start())}")
    for m in re.finditer(r"(?:\btoast|Reply::Toast)\(", src):
        inside = src[m.end(): closing(src, m.end() - 1)]
        for s in re.finditer(STRING, inside):
            text = s[1].replace('\\"', '"')
            # keys, ids and bare placeholders aren't sentences
            # the three music accounts share their messages, so each name has to be translated
            if "{}" in shape(text) and all(shape(text).replace("{}", service, 1) in known for service in SERVICES):
                continue
            if " " in text and re.search(r"[A-Za-z]{2}", re.sub(r"\{[^}]*\}", "", text)) and shape(s[1]) not in known and shape(text) not in known:
                soft["toast-without-translation"][name].append(f'line {line_of(src, m.start())}: "{text}"')


def main():
    for path in git("ls-files"):
        if PRIVATE.search(path):
            hard.append(f"{path}: private or local-only, it must not be in git")
    for path in git("ls-files", "--others", "--ignored", "--exclude-standard", "--", "core/src", "native/src", "mobile/ffi/src", "mobile/android/app/src"):
        hard.append(f"{path}: ignored by git, so it would be missing for everyone else")
    for path, text in IDENTITY.items():
        if text not in (ROOT / path).read_text():
            hard.append(f"{path}: should contain {text}")
    known = translated()
    for base in ("core/src", "native/src", "mobile/ffi/src"):
        for path in sorted((ROOT / base).rglob("*.rs")):
            check_source(path, path.relative_to(ROOT).as_posix(), known)

    now = {rule: {f: len(v) for f, v in sorted(files.items())} for rule, files in sorted(soft.items())}
    if "--update" in sys.argv:
        BASELINE.write_text(json.dumps(now, indent=2) + "\n")
        print("Baseline written.")
    before = json.loads(BASELINE.read_text()) if BASELINE.exists() else {}
    better = 0
    for rule, files in soft.items():
        for name, found in files.items():
            allowed = before.get(rule, {}).get(name, 0)
            if len(found) > allowed:
                hard.append(f"{name}: {rule} went from {allowed} to {len(found)}\n    " + "\n    ".join(found))
    for rule, files in before.items():
        better += sum(max(0, n - now.get(rule, {}).get(name, 0)) for name, n in files.items())
    for problem in hard:
        print(problem)
    print("Known leftovers: " + ", ".join(f"{rule} {sum(files.values())}" for rule, files in now.items()))
    if better:
        print(f"{better} fewer than the baseline, run scripts/check-rules.py --update to keep it that way.")
    if hard:
        print(f"{len(hard)} problem(s).")
        return 1
    print("Rules hold.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
