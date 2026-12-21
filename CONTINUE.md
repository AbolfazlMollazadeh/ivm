# Continue here: IVM v1.0.4

Branch `claude/confident-faraday-k42pzj`, based on `main` (v1.0.3) with PR #28
merged in. v1.0.4 is not tagged, signed or released. The full requirements are
the owner's v1.0.4 brief.

## Done

- Node connection fix, `ivm node status|logs|repair`, Telegram proxy, Network
  and Nodes pages, sign-in, theme, dialogs, Connect Panel, charts, focus audit.
- READMEs (English, Persian) with new screenshots, guides, changelogs,
  version 1.0.4.

- Test matrix: see "v1.0.4" in ACCEPTANCE.md. Pull request #29.

## Next (owner)

1. Merge #29 into `main` and wait for green CI on `main`.
2. `KEY=/secure/ivm-release.key bash packaging/publish-release.sh v1.0.4`
   (add `DRYRUN=1` to stop before publishing).
3. Close #18, #20 and #28 if no longer needed (#20 and #28 are included).

Synthetic data: `tests/browser/demo-data.py`; screenshots:
`tests/browser/readme-shots.mjs`; motion previews: `tests/browser/record.mjs`.
