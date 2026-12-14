# Where these files come from

The files in this folder are copied, unchanged, from the test suite of the Unicode MessageFormat working group.

- Repository: https://github.com/unicode-org/message-format-wg
- Folder: `test/`, plus `LICENSE` from the root
- Commit: `f7de92a0593b2700e57bddc28233f17ea0876549`
- Copied: 2026-12-14

`tests/conformance.rs` runs every test in `tests/`.
To update, copy the same files from a newer commit, change the commit above, and run `cargo test --test conformance`.
