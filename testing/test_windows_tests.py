"""scripts/windows_tests.py finds the tests Windows alone builds, and no other."""
import importlib.util
import json
import os
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("windows_tests", Path(__file__).resolve().parents[1] / "scripts/windows_tests.py")
if spec is None or spec.loader is None:
    raise SystemExit("could not load scripts/windows_tests.py")
windows_tests = importlib.util.module_from_spec(spec)
spec.loader.exec_module(windows_tests)

LIB = r'''
//! #[cfg(windows)] mod said_in_a_comment;
#[cfg(windows)]
pub mod registry;
#[cfg(any(windows, test))]
mod both;
#[cfg(target_os = "linux")]
mod not_here;
const BRACES: &str = r#"} mod x { "#;
const QUOTE: char = '"';
#[cfg(all(windows, feature = "matrix"))]
mod matrix {
    #[test]
    fn of_another_flavour() {}
}
#[cfg(test)]
mod tests {
    fn helper<'a>(text: &'a str) -> &'a str { text }
    #[test]
    fn everywhere() { helper("}"); }
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a graphics card"]
    fn on_the_card() {}
    #[tokio::test]
    #[cfg(not(unix))]
    async fn waits() {}
}
'''


class WindowsTestsTest(unittest.TestCase):
    def tree(self, root):
        source = root / "crates/backcord-core/src"
        (source / "registry").mkdir(parents=True)
        (source / "lib.rs").write_text(LIB)
        (source / "both.rs").write_text("#[test]\nfn on_both() {}\n")
        (source / "registry.rs").write_text("mod keys;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn reads() {}\n}\n")
        (source / "registry/keys.rs").write_text("#[test]\nfn deep() {}\n")
        for package, (file, _, _) in windows_tests.PACKAGES.items():
            if package != "backcord-core":
                (root / file).parent.mkdir(parents=True, exist_ok=True)
                (root / file).write_text("#[test]\nfn on_both() {}\n")

    def test_finds_what_only_windows_builds(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.tree(root)
            self.assertEqual(windows_tests.tests(root), {"backcord-core": [
                ("registry::keys::deep", ""),
                ("registry::tests::reads", ""),
                ("tests::on_the_card", "needs a graphics card"),
                ("tests::waits", ""),
            ]})

    def test_leaves_the_programs_with_their_list(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.tree(root)
            (root / "built.exe").write_bytes(b"tests")
            artifact = {"reason": "compiler-artifact", "target": {"name": "backcord_core"}}
            messages = root / "messages"
            messages.write_text("\n".join(json.dumps(artifact | more) for more in [
                {"profile": {"test": False}, "executable": None},
                {"profile": {"test": True}, "executable": str(root / "built.exe")},
            ]))
            folder = root / "out"
            windows_tests.collect(messages, folder, root)
            self.assertEqual((folder / "core-tests.exe").read_bytes(), b"tests")
            self.assertEqual((folder / "tests.tsv").read_text().splitlines()[2],
                             "core-tests.exe\ttests::on_the_card\tneeds a graphics card")

    def test_says_how_a_copy_differs(self):
        with tempfile.TemporaryDirectory() as temporary:
            here, there = Path(temporary, "here"), Path(temporary, "there")
            for root in (here, there):
                (root / "src").mkdir(parents=True)
                (root / "src/same.rs").write_text("same")
            (here / "src/same.rs").touch()
            (here / "src/longer.rs").write_text("longer now")
            (there / "src/longer.rs").write_text("shorter")
            (here / "src/other.rs").write_text("one")
            (there / "src/other.rs").write_text("two")
            os.utime(there / "src/other.rs", (1, 1))
            (here / "src/new.rs").write_text("new")
            for name in ("deleted.rs", "notes.txt"):
                (there / "src" / name).write_text("still there")
            names = [f"src/{name}.rs" for name in ("same", "longer", "other", "new", "deleted")]
            self.assertEqual(windows_tests.compare(names, here, there), [
                ("changed", "src/longer.rs"),
                ("missing", "src/new.rs"),
                ("changed", "src/other.rs"),
                ("gone here", "src/deleted.rs"),
            ])

    def test_reads_the_sources_here(self):
        names = [name for name, _ in windows_tests.tests()["backcord-core"]]
        self.assertIn("confine::tests::a_lowered_worker_reads_files_and_changes_none_but_those_left_to_it", names)
        self.assertIn("windows_ocr::tests::reads_the_text_of_a_picture_and_leaves_the_file_free", names)


if __name__ == "__main__":
    unittest.main()
