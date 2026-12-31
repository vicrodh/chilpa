# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

This policy covers the Windows packages of Chilpa: the MSI installer, and the three programs
inside it and inside the portable ZIP (`chilpa-qt.exe`, `chilpa-asio-host64.exe` and
`chilpa-asio-host32.exe`). The Qt and Microsoft libraries beside them keep the signature of
their own publisher. Each release's `MANIFEST-windows-x86_64.json` says under `signing` how its
packages were signed; `none` means they were not.

## How a release is signed

- Every package is built by [GitHub Actions](../.github/workflows/release-linux.yml), on GitHub's
  own runners, from a tag of a commit that `main` already holds.
- SignPath checks that the package came from this repository. The signing key never leaves
  SignPath.
- Each release is approved by hand before it is signed.
- After signing, the workflow checks that nothing else in the portable ZIP changed, and reads the
  signature of the installer and of every program in both packages.

## Roles

- Authors, reviewers and approvers: [vicrodh](https://github.com/vicrodh)

Changes from other contributors arrive as pull requests, and a reviewer reads them before they
are merged. Everyone with a role uses multi-factor authentication on GitHub and SignPath.

## Privacy

[The privacy page](privacy.md) lists what Chilpa sends over the network, to whom and when.

## Reporting a problem

If a signed file looks wrong, open an [issue](https://github.com/vicrodh/chilpa/issues).
