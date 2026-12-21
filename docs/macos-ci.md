# Native macOS CI fallback

If a pull request's `macos-latest` jobs are stuck waiting for a runner, run
the same build, tests and installer checks on a native macOS 15 runner.
Use the full SHA of the candidate you want to qualify.

```sh
sha=$(gh pr view 182 --json headRefOid --jq .headRefOid)
gh workflow run ci.yml --ref main -f source_sha="$sha" -f macos_runner=macos-15-intel
```

Use `macos_runner=macos-15` when you need ARM64 evidence. The Intel runner
verifies x64 behavior. Both check out the exact commit you passed and run
only the macOS jobs. The installer smoke uses the candidate's installer
scripts with the same previously published binary as ordinary CI. The
workspace build and tests exercise the candidate source itself. The manual
run leaves the existing pull request checks in place.
