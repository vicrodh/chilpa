# Contributing to Chilpa

This project is actively evolving. Contributions are welcome. The rules below protect release stability and audio output.

## Reporting bugs and ideas

Report bugs in [Issues](https://github.com/vicrodh/chilpa/issues) with the
Chilpa version, distribution, audio backend, steps to reproduce and logs with
account data removed. Ideas go to
[Discussions](https://github.com/vicrodh/chilpa/discussions).

## Where the code lives

The live app is the Rust workspace under `crates/` — a single native process
with a Qt/QML interface. The desktop binary lives in `crates/chilpa-qt`, and
each UI feature in its own `crates/chilpa-qt-<feature>` crate; shared behavior
belongs in the relevant core crate.

The QML interface talks only to `chilpa-api`; it does not reach into the
library or the audio engine. The core and audio crates do not depend on Qt.
Source-specific integrations live in separate plugin repositories, not here.

For capture tests, launch the app with `CHILPA_DEV=1` to expose the File
output. Normal launches hide it from the stack and device pickers. The engine
keeps direct file capture available to automated tests.

## Quick rules

- Write clear, concise English (no emojis in code, comments, or commit messages).
- Describe the software and give direct instructions. Use first-person singular
  for personal decisions, attribution or responsibility; avoid repetitive
  "I implement"/"I use" narration and project-wide "we", "us" or "our".
- Keep PRs focused and small when possible.
- Disclose every LLM model used and its role in the PR body; see below.
- Do not change app branding or legal disclaimers without discussing it first.
- Do not modify protected audio-backend behavior unless explicitly requested by the maintainer.

## Branch naming

Branch names use this scheme:

`<type>/<origin>/<branch_name>`

- `type`: `feature` | `bugfix` | `hotfix` | `refactor` | `release` | `chore` | `docs`
- `origin`:
  - `internal`: created/owned by maintainers
  - `external`: branches/commits authored by third-party contributors (PRs)

Examples:

- `feature/internal/offline-cache-encryption`
- `bugfix/internal/login-footer-alignment`
- `docs/internal/contributing-process`
- `feature/external/add-album-to-playlist`

## Branch workflow

The **pre-launch integration branch** keeps work under test separate from `main`.

```
feature/xyz ──┐
bugfix/abc  ──┼──> pre-launch ──> main (tagged release)
hotfix/123  ──┘
```

### Branch hierarchy

1. **`main`** - Releases only. It moves forward to a tested `pre-launch` commit when a release is cut, and the release workflow builds only tags on commits that `main` holds.
2. **`pre-launch`** - Integration branch. All features and fixes merge here first; code here is still under test.
3. **`feature/*`, `bugfix/*`, etc.** - Individual work branches.

### For contributors

**All PRs must target `pre-launch`, not `main`.**

PRs targeting `main` will be closed and asked to retarget to `pre-launch`.

### Procedure (maintainer)

1. **Triage**
   - Confirm scope and that it does not touch protected areas (audio routing/backends, credential storage, etc.) unless requested.
   - Verify PR targets `pre-launch` (not `main`).
   - Read every commit message. A `Co-Authored-By` line for a model, an agent
     session link, or any other attribution to a model or a product is
     rejected: the PR goes back to the contributor with a link to
     [Authorship and responsibility](#authorship-and-responsibility), and it is
     merged only once those lines are gone from its commits. The maintainer
     does not rewrite them away.
2. **Check out the PR**
   - `gh pr checkout <PR_NUMBER>`
3. **Rename the checked-out branch (local)**
   - Use an `external` branch name so it's obvious these commits are third-party authored:
   - `git branch -m <type>/external/<topic>`
4. **Merge to pre-launch**
   - `git checkout pre-launch`
   - `git merge --no-ff <type>/external/<topic>`
5. **Run checks**
   - Test or check each touched core crate from `crates/`.
   - For Qt/QML changes, run the relevant QML tests with
     `python3 scripts/test-qml.py <test file>` and use
     `./scripts/qt-run.sh` from the repository root when your platform can
     build the desktop application.
   - Run `tools/lint/fast`. Enable the repository hook after cloning
     (`git config core.hooksPath hooks`) and it runs on every commit.
   - Playback is shielded. A commit under the paths in
     `tools/lint/playback-shield-paths.txt` lands only after two independent
     reviews and a listening test on a real DAC, recorded as a note in
     `refs/notes/playback-shield`. The `pre-push` hook refuses it on
     `pre-launch` and `main` otherwise.
6. **Push pre-launch**
   - `git push origin pre-launch`
7. **Close the PR with a comment** explaining it was merged to `pre-launch`.

### Releasing to main

When a tested `pre-launch` commit is ready, `main` fast-forwards to it and the
same commit gets a signed tag:

```bash
git push origin <tested-commit>:refs/heads/main
git tag -s vX.Y.Z -m "Chilpa X.Y.Z" <tested-commit>
git push origin vX.Y.Z
```

The tag builds the packages and creates a draft release. A tag on a commit
outside `main` stops the workflow before it builds.

This is done exclusively by maintainers.

### Merge strategy note (to preserve “external” authorship)

If you want the git history to clearly show third-party authored commits, avoid “squash merge”.
Prefer:

- **Create a merge commit**, or
- **Rebase and merge** (preserves individual commits/authors)

## What to include in PRs

- A short description of the problem and solution.
- For a bug fix: the observed behavior, the root cause or best-supported
  diagnosis, and why the proposed change addresses it.
- For a feature: the user need, the existing flow or components you inspected,
  and the constraints the design preserves.
- Screenshots for UI changes when possible.
- The checks or manual tests you ran.
- The LLM disclosure described below, or `None` if no LLM was used.
- Notes about any breaking changes or migrations.

## AI / LLM-assisted contributions

LLM-assisted contributions are welcome. If you used one or more models, the
PR body must identify each model as precisely as the tool exposes it and state
what role it played. A product, client or provider name alone is not enough
when the tool shows a more specific model name or version. There is
deliberately no predefined model list to keep current: report the identifier
shown by the tool at the time of the contribution.

List different models separately when they handled different stages, such as
repository/context mapping, problem definition, root-cause analysis,
plan/contract/dependency graph, implementation, tests or code review. Include
only the stages that apply and use one line per model:

```text
- <provider and model/version shown by the tool>: repository mapping, diagnosis
- <provider and model/version shown by the tool>: plan/contract, implementation
- <provider and model/version shown by the tool>: tests, code review
```

Saying only that a change was "prompted" or "AI-generated" does not describe
the engineering process. The PR should make it possible to see how the problem,
existing code, constraints and proposed solution were understood before the
change was submitted.

If the exact model is not shown by the tool, say that instead of guessing.
Prompt transcripts and private conversations are not required. This disclosure
helps the maintainer choose an appropriate review strategy; it is not grounds
for rejecting a contribution. The contributor remains responsible for reading
the resulting diff and reporting how it was verified.

### Authorship and responsibility

The human who signs a commit is its author and is responsible for it. Models are
tools: they are disclosed in the PR body, as described above, and they are not
added as co-authors. Do not include `Co-Authored-By` lines for a model, and do
not attribute a change to a product or an agent. Credit here follows
accountability, and an agent cannot answer a review comment six months from now.

Before opening a PR, read the whole diff yourself and run it. "The model says it
works" is not a test result, and a change verified only by the same agent that
wrote it has not been reviewed — it has been re-read by its author.

The same rule applies to review and testing:

- **Findings are welcome, verified or not** — open an issue describing what you
  observed, with logs or steps. Say plainly if an agent found it and you have
  not reproduced it. That is useful and honest.
- **Fixes must be verified by you.** Explain what you ran and what you saw.
- **A generated code review is not a review.** If you submit one, check each item
  against the current code first and drop what does not hold. An unfiltered list
  of possible problems moves the work of separating real from imaginary onto the
  maintainer, and that is the opposite of a contribution.

## What not to include

- Large refactors mixed with feature work.
- Changes that reintroduce removed UI/UX patterns.

---

## Internationalization (i18n)

Chilpa ships 9 locales (`de en es fr ja nl pt ru zh_TW`) as gettext `.po`
files, bundled via the `chilpa-i18n` crate. Rules:

- **No hardcoded UI strings in QML** — use
  `I18n.tr("…", I18n.rev)` so live language changes update the
  binding. Rust uses `chilpa_i18n::t()` or `chilpa_i18n::tf()`.
- Adding or changing a string means updating **all** locale `.po` files, not
  just English.
- The English text is the gettext `msgid`; do not introduce dotted keys.

### Checklist for PRs with UI Text

- [ ] No hardcoded strings in QML — all text uses `I18n.tr()` with
      `I18n.rev`
- [ ] Every new/changed string updated across all `.po` locales
- [ ] Reused an existing string where one already fit
