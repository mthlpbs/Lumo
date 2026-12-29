# WinGet and Scoop distribution

After CI uploads the installer, portable ZIP and checksums for a stable release,
it calls Package managers. The workflow verifies both SHA-256 hashes and the
ZIP structure, generates manifests and saves them for seven days. Independent
jobs publish to Scoop and submit a PR to microsoft/winget-pkgs. Keep the GitHub
release and assets available for validation and future installs.

## WinGet

Set WINGET_TOKEN in Actions secrets to a GitHub token that can push to the
maintainer's winget-pkgs fork and open upstream pull requests. The Windows job
checks the WinGetCreate download hash and passes the token via
WINGET_CREATE_GITHUB_TOKEN. It skips versions already merged or pending under
the generated PR title. Before a new submission, the job uses GitHub CLI to
fast-forward the token owner's existing winget-pkgs fork from Microsoft.
If the branches diverge, review the fork's commits before retrying. The job
never force-syncs the fork. Microsoft reviews submissions before distribution.

After acceptance run `winget install --id mthlpbs.Lumo -e`.

## Retry a published release

Run Package managers from main with the release tag. Leave publish unchecked
to preview manifests. To publish without rebuilding, use

    gh workflow run package-managers.yml --ref main -f release_tag=2026.1221.2 -f publish=true

## One-time Scoop setup

Scoop will use **your own public bucket**, so no Scoop community merge is
required. This does not automatically add Lumo to ScoopInstaller/Extras or Main.
Users add your bucket once before installing. The manifest uses the portable ZIP
and extracts its Lumo/ directory, including the optional WebView2 loader and
licenses shipped in that release. User data remains outside Scoop in APPDATA.
Close a running Lumo before installing/updating it with Scoop.

1. Create **mthlpbs/scoop-bucket** as a **public** GitHub repository with a README
   so its default branch exists. Use `main` as its default branch, or set the
   optional branch variable below to its actual default branch.
2. Create a **fine-grained personal access token** for that bucket repository
   only, with **Contents: Read and write** (Metadata read is automatic).
3. In Lumo's **Actions > Secrets**, add it as **SCOOP_BUCKET_TOKEN**.
4. In Lumo's **Actions > Variables**, set **SCOOP_BUCKET_REPO** to
   **mthlpbs/scoop-bucket**. Optionally set **SCOOP_BUCKET_BRANCH** if its default
   branch is not `main`. The publishing branch must be the bucket's default
   branch, which Scoop clones. That branch must allow this token to commit
   `bucket/lumo.json`; a rule requiring all writes through PRs blocks this mode.

Equivalent repository configuration using GitHub CLI (tokens are entered in
the secret prompt, not the command line):

```powershell
gh repo create mthlpbs/scoop-bucket --public --add-readme --description "Scoop bucket for Lumo"
gh variable set SCOOP_BUCKET_REPO --repo mthlpbs/Lumo --body mthlpbs/scoop-bucket
gh secret set SCOOP_BUCKET_TOKEN --repo mthlpbs/Lumo
```

After the first successful Scoop publishing job:

```powershell
scoop bucket add lumo https://github.com/mthlpbs/scoop-bucket
scoop install lumo/lumo
scoop update lumo
```

Use Scoop for upgrades of this installation. Lumo's optional built-in Setup
updater targets the ordinary LOCALAPPDATA/Programs installation instead. This
bucket is updated by the release workflow, so it needs no scheduled polling or
checkver job. See [Scoop buckets](https://github.com/ScoopInstaller/Scoop/wiki/Buckets)
and [manifest properties](https://github.com/ScoopInstaller/Scoop/wiki/App-Manifests).
