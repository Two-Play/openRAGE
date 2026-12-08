<!-- Thanks for contributing! Pull requests go into `develop`. -->

## What does this change?

<!-- A short description of the change and why it is needed. Link the issue it fixes, e.g. "Fixes #123". -->

## How was it tested?

<!-- Commands you ran, games and versions you tried it with, screenshots for GUI changes. -->

## Checklist

- [ ] The pull request targets `develop`.
- [ ] Every commit is signed off (`git commit -s`, see [CONTRIBUTING.md](https://github.com/Two-Play/openrage/blob/develop/CONTRIBUTING.md#licences-and-sign-off)).
- [ ] Code from other projects has a compatible licence and is listed in `NOTICE.md`.
- [ ] Relevant checks pass: `cargo fmt --all --check` and `cargo test` for code, or `python3 dev/check-translations.py` for catalog-only translations (CI can run this if gettext is unavailable locally).
- [ ] No game files, executables, encryption keys or extracted game assets are included.
- [ ] Large generated files (dictionaries, test data) are left out or discussed first.
- [ ] Documentation on the [website](https://github.com/openRAGE-org/website) is updated (separate pull request there) if the change affects users.
