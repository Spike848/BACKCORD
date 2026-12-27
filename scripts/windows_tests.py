"""The tests only Windows compiles, found in the sources: those of a module or
a test left out of the Linux build by a cfg. scripts/build-windows-tests asks
it which packages to build and hands it what Cargo built;
scripts/windows-tests.ps1 runs the list it leaves.
scripts/night-tests.ps1 has it compare the copy of the sources WSL builds with
the ones they were copied from.
Usage: windows_tests.py list | packages | collect CARGO-MESSAGES FOLDER
       | compare NAMES HERE THERE"""
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Each package's root file, the name Cargo gives its test program, and the
# name that program gets here: none is BACKCORD.exe, which a person may run.
PACKAGES = {
    "backcord-core": ("crates/backcord-core/src/lib.rs", "backcord_core", "core-tests.exe"),
    "backcord-discord": ("crates/backcord-discord/src/lib.rs", "backcord_discord", "discord-tests.exe"),
    "backcord-iced": ("crates/backcord-iced/src/lib.rs", "backcord_iced", "window-tests.exe"),
    "backcord-iced-kit": ("crates/backcord-iced-kit/src/lib.rs", "backcord_iced_kit", "kit-tests.exe"),
    "backcord": ("src/main.rs", "BACKCORD", "program-tests.exe"),
}
LIST = "tests.tsv"
# Where a file that's in the copy alone may still be built.
BUILT_FROM = ("crates", "src", "vendor")
BUILT = {".rs", ".c", ".h", ".toml"}

# Comments, strings and characters, where a brace or a bracket says nothing.
QUIET = re.compile(
    r"""//[^\n]*|/\*.*?\*/|(?<!\w)b?r(\#*)".*?"\1|"(?:\\.|[^"\\])*"
    |'(?:\\u\{[0-9a-fA-F_]+\}|\\x[0-9a-fA-F]{2}|\\[^ux\n]|[^\\'\n])'""",
    re.DOTALL | re.VERBOSE,
)
TOKEN = re.compile(r"#!?\[|\bmod\s+(\w+)\s*([;{])|\bfn\s+(\w+)|[{};]")
FEATURES = {"default", "desktop", "discord"}
SYSTEMS = {
    "linux": {("target_os", "linux"), ("target_env", "gnu"), ("target_family", "unix"), "unix"},
    "windows": {("target_os", "windows"), ("target_env", "msvc"), ("target_family", "windows"), "windows"},
}


def holds(predicate, system):
    """Whether a cfg's predicate holds in this system's test build."""
    words = re.findall(r'\w+|"[^"]*"|[(),=]', predicate)
    said = SYSTEMS[system] | {"test", "hevcdec"}

    def read():
        word = words.pop(0)
        if words and words[0] == "(":
            words.pop(0)
            parts = []
            while words[0] != ")":
                parts.append(read())
                if words[0] == ",":
                    words.pop(0)
            words.pop(0)
            return {"all": all(parts), "any": any(parts), "not": not parts[0] if parts else False}[word]
        if words and words[0] == "=":
            words.pop(0)
            value = words.pop(0).strip('"')
            return value in FEATURES if word == "feature" else (word, value) in said
        return word in said

    return read()


def blank(source):
    """The source with nothing in its comments and strings, as long as before."""
    return QUIET.sub(lambda found: re.sub(r"[^\n]", " ", found.group()), source)


def windows_only(file, path=(), built=("linux", "windows")):
    """The tests of a file and its modules that Windows alone builds: each
    one's path, and why it's ignored if it is."""
    source = file.read_text(encoding="utf-8")
    text = blank(source)
    beside = file.parent if file.name in ("lib.rs", "main.rs", "mod.rs") else file.with_suffix("")
    found, scopes, attributes = [], [(path, built)], []
    at = 0

    def left(built, attributes):
        rules = [text[3:].strip() for text in attributes if re.match(r"cfg\s*\(", text)]
        return tuple(system for system in built if all(holds("all" + rule, system) for rule in rules))

    while token := TOKEN.search(text, at):
        at = token.end()
        path, built = scopes[-1]
        if token.group().startswith("#"):
            depth, end = 1, at
            while depth:
                depth += {"[": 1, "]": -1}.get(text[end], 0)
                end += 1
            attribute = source[at:end - 1].strip()
            if token.group() == "#[":
                attributes.append(attribute)
            else:
                scopes[-1] = (path, left(built, [attribute]))
            at = end
            continue
        if token.group(1):
            name, inside = token.group(1), left(built, attributes)
            if token.group(2) == "{":
                scopes.append((path + (name,), inside))
            elif "windows" in inside:
                folder = beside.joinpath(*path[len(scopes[0][0]):])
                named = next((re.fullmatch(r'path\s*=\s*"(.*)"', text) for text in attributes if text.startswith("path")), None)
                places = [file.parent / named.group(1)] if named else [folder / f"{name}.rs", folder / name / "mod.rs"]
                place = next((place for place in places if place.is_file()), None)
                if place is None:
                    raise SystemExit(f"{file}: no file for mod {name}")
                found += windows_only(place, path + (name,), inside)
        elif token.group(3):
            if any(re.fullmatch(r"(tokio::)?test(\(.*\))?", text, re.DOTALL) for text in attributes):
                if left(built, attributes) == ("windows",):
                    why = next((text for text in attributes if text.startswith("ignore")), "")
                    why = " ".join(why.partition("=")[2].strip().strip('"').split()) or ("ignored" if why else "")
                    found.append(("::".join(path + (token.group(3),)), why))
        elif token.group() == "{":
            scopes.append((path, built))
        elif token.group() == "}":
            scopes.pop()
        attributes = []
    return found


def tests(root=ROOT):
    """Each package with such tests, and they."""
    listed = {package: windows_only(root / where[0]) for package, where in PACKAGES.items()}
    return {package: names for package, names in listed.items() if names}


def collect(messages, folder, root=ROOT):
    """Copies the programs Cargo built into the folder, with their tests' list."""
    built = {}
    for line in messages.read_text(encoding="utf-8").splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") == "compiler-artifact" and message["profile"]["test"] and message.get("executable"):
            built[message["target"]["name"]] = message["executable"]
    folder.mkdir(parents=True, exist_ok=True)
    lines = []
    for package, names in tests(root).items():
        _, target, program = PACKAGES[package]
        if target not in built:
            raise SystemExit(f"Cargo built no test program of {package}")
        shutil.copyfile(built[target], folder / program)
        lines += [f"{program}\t{name}\t{why}\n" for name, why in names]
    # Last: a list says that its programs are there.
    (folder / LIST).write_text("".join(lines), encoding="utf-8")
    print(f"{len(lines)} tests in {folder}")


def same(one, other):
    """Whether two files hold the same. A copy keeps its file's time: one of
    the same time and size isn't read."""
    ours, theirs = one.stat(), other.stat()
    if ours.st_size != theirs.st_size:
        return False
    return int(ours.st_mtime) == int(theirs.st_mtime) or one.read_bytes() == other.read_bytes()


def compare(names, here, there):
    """How the copy `there` differs from the sources `here`, whose files are
    `names`: those changed, those it lacks, and those it alone has."""
    found = []
    kept = {name for name in names if (here / name).is_file()}
    for name in sorted(kept):
        if not (there / name).is_file():
            found.append(("missing", name))
        elif not same(here / name, there / name):
            found.append(("changed", name))
    for folder in BUILT_FROM:
        for place in sorted((there / folder).rglob("*")):
            name = place.relative_to(there).as_posix()
            if place.suffix in BUILT and name not in kept and place.is_file():
                found.append(("gone here", name))
    return found


def main(arguments):
    if arguments == ["list"]:
        for package, names in tests().items():
            for name, why in names:
                print(f"{package}\t{name}\t{why}")
    elif arguments == ["packages"]:
        print("\n".join(tests()))
    elif len(arguments) == 3 and arguments[0] == "collect":
        collect(Path(arguments[1]), Path(arguments[2]))
    elif len(arguments) == 4 and arguments[0] == "compare":
        names = [name for name in Path(arguments[1]).read_text(encoding="utf-8").split("\0") if name]
        here, there = Path(arguments[2]), Path(arguments[3])
        if not names or not there.is_dir():
            raise SystemExit("nothing to compare")
        for how, name in compare(names, here, there):
            print(f"{how}\t{name}")
        print("compared")
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
