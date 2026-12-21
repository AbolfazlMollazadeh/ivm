# Continue here: IVM v1.0.4

Branch `claude/confident-faraday-k42pzj`, based on `main` (v1.0.3) with PR #28
merged in. v1.0.4 is not tagged, signed or released. The full requirements are
the owner's v1.0.4 brief.

## Done

- Node connection fix, `ivm node status|logs|repair`, Telegram proxy, Network
  and Nodes pages, sign-in, theme, dialogs, Connect Panel, charts, focus audit.
- READMEs (English, Persian) with new screenshots, guides, changelogs,
  version 1.0.4.

## Next

1. Remaining test matrix (see the pull request), CI on the pull request.
2. Unsigned artifacts from the merged commit; the owner signs and publishes
   with the existing key. Never overwrite a published release or tag.

Synthetic data: `tests/browser/demo-data.py`; screenshots:
`tests/browser/readme-shots.mjs`; motion previews: `tests/browser/record.mjs`.
