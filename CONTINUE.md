# Continue here: IVM v1.0.5

v1.0.5 is v1.0.4 plus the Telegram bot changes from pull request #30. Nothing
else in the product changed. It is not tagged, signed or released yet.

## Next (owner)

1. Merge the v1.0.5 pull request into `main` and wait for green CI on `main`.
2. `KEY=/secure/ivm-release.key bash packaging/publish-release.sh v1.0.5`
   (add `DRYRUN=1` to stop before publishing).

Test evidence: "v1.0.5" in ACCEPTANCE.md. Synthetic data:
`tests/browser/demo-data.py`; screenshots: `tests/browser/readme-shots.mjs`;
motion previews: `tests/browser/record.mjs`.
