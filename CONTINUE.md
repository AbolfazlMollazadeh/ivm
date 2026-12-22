# Continue here: IVM v1.0.6

v1.0.6 is a hotfix for panel access, certificates and server node pairing. It is
not tagged, signed or released yet. The redesign preview is paused and not part
of this repository.

## Next (owner)

1. Merge the v1.0.6 pull request into `main` and wait for green CI on `main`.
2. `KEY=/secure/ivm-release.key bash packaging/publish-release.sh v1.0.6`
   (add `DRYRUN=1` to stop before publishing).

Test evidence: "v1.0.6" in ACCEPTANCE.md. Certificate and pairing tests:
`tests/agents/trust.sh`, `tests/acme/pebble.sh`; systemd installs and upgrades:
`tests/installer/systemd-containers.sh`.
