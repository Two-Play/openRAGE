"""Exercise the contributor-facing translation validation rules with real PO files."""

import contextlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("check_translations", Path(__file__).parents[1] / "check-translations.py")
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

HEADER = '''msgid ""
msgstr ""
"Project-Id-Version: Test\\n"
"PO-Revision-Date: 2026-12-08 00:00+0000\\n"
"Last-Translator: Test\\n"
"Language-Team: Spanish\\n"
"Language: es\\n"
"MIME-Version: 1.0\\n"
"Content-Type: text/plain; charset=UTF-8\\n"
"Content-Transfer-Encoding: 8bit\\n"
"Plural-Forms: nplurals=2; plural=(n != 1);\\n"

'''


class TranslationChecks(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.original = checker.ROOT, checker.GUI
        self.addCleanup(self.restore_paths)
        checker.ROOT = Path(self.temp.name)
        checker.GUI = checker.ROOT / "crates/openrage-gui"
        (checker.GUI / "ui").mkdir(parents=True)
        (checker.GUI / "ui/app.slint").write_text('@tr("Hello, {}")\n@tr("Close")\n')
        self.template = checker.GUI / "i18n/openrage-gui.pot"
        self.catalog = checker.GUI / "i18n/es/LC_MESSAGES/openrage-gui.po"
        self.catalog.parent.mkdir(parents=True)
        self.template.write_text(HEADER + 'msgid "Hello, {}"\nmsgstr ""\n\nmsgid "Close"\nmsgstr ""\n')

    def restore_paths(self):
        checker.ROOT, checker.GUI = self.original

    def check(self, body, require_complete=False):
        self.catalog.write_text(HEADER + body)
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return checker.check(require_complete)

    def test_partial_contributions_pass_but_complete_mode_requires_every_string(self):
        body = 'msgid "Close"\nmsgstr "Cerrar"\n'
        self.assertEqual(self.check(body), 0)
        self.assertEqual(self.check(body, require_complete=True), 1)

    def test_reviewed_translations_must_keep_every_placeholder(self):
        body = 'msgid "Hello, {}"\nmsgstr "Hola"\n'
        self.assertEqual(self.check(body), 1)
        body = 'msgid "Hello, {}"\nmsgstr "Hola, {} {}"\n'
        self.assertEqual(self.check(body), 1)

    def test_fuzzy_suggestions_are_not_treated_as_active_translations(self):
        body = '#, fuzzy\nmsgid "Hello, {}"\nmsgstr "Sugerencia sin revisar"\n'
        self.assertEqual(self.check(body), 0)
        self.assertEqual(self.check(body, require_complete=True), 1)

    def test_multiline_catalogs_from_editors_can_be_complete(self):
        body = 'msgid "Hello, {}"\nmsgstr ""\n"Hola, "\n"{}"\n\nmsgid "Close"\nmsgstr "Cerrar"\n'
        self.assertEqual(self.check(body, require_complete=True), 0)

    def test_source_changes_require_a_new_template(self):
        (checker.GUI / "ui/app.slint").write_text('@tr("A new action")\n')
        with self.assertRaisesRegex(ValueError, "out of date"):
            self.check('msgid "Close"\nmsgstr "Cerrar"\n')


if __name__ == "__main__":
    unittest.main()
