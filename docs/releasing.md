# Make a release

The steps for releasing a new version of Katlendar. A version is out once its tag is pushed and the
[Release workflow](../.github/workflows/release.yml) has finished, not when its pull request is
merged.

You need the right to merge into `main` and to push tags, and the
[GitHub command line](https://cli.github.com) (`gh`).

## Before

1. **Everything that belongs in the release is merged**, and its pages in the
   [guide](https://katlendar.date/guide/) are updated. This lists what is new, with the last
   release's tag in place of `v<last>`:

   ```bash
   git log --oneline --first-parent v<last>..origin/main
   ```

2. **New links in the app lead to katlendar.date**, because installed copies keep them for good. The
   [developer manual](https://dev.katlendar.date/conventions/#web-addresses) says which others are
   fine, such as sign-in pages.

   ```bash
   git diff v<last>..origin/main -- src crates | grep '^+.*https://'
   ```

3. **The addresses the app calls answer.** The first prints a list of releases, the second a page's
   headers.

   ```bash
   curl -s https://katlendar.date/releases.json | head -c 200
   ```

   ```bash
   curl -sI https://katlendar.date/download
   ```

## Steps

`<X>` is the new version, such as `0.1.0-beta.13`. A version with a `-` in it is published as a
pre-release.

1. **Set the version** on a branch from `origin/main`, in all four manifests: `Cargo.toml`, and the
   `Cargo.toml` of `crates/katlendar-core`, `crates/katlendar-cli` and `crates/katlendar-mcp`. Then
   let the lock file follow, because the release builds with `--locked`:

   ```bash
   cargo update --workspace --offline
   ```

   `git diff --stat` names exactly those four files and `Cargo.lock`, and in `Cargo.lock` only the
   four versions change.

2. **Open a pull request** named `Version <X>` that says what is new. Example:
   [#92](https://github.com/kud3n013/katlendar/pull/92). Merge it, with a merge commit, once CI is
   green on all three systems.

3. **Tag the merge commit.** The tag is `v` and the version in `Cargo.toml`; the workflow stops when
   they differ.

   ```bash
   git fetch origin
   ```

   ```bash
   git tag -a v<X> -m "Katlendar <X>" <merge commit>
   ```

   ```bash
   git push origin v<X>
   ```

4. **Wait for the Release run**, about 12 minutes. It tests on Linux, builds for the three systems
   and publishes the release. The first command gives the run's `<id>`:

   ```bash
   gh run list --workflow release.yml -L 1
   ```

   ```bash
   gh run watch <id>
   ```

5. **Write the notes.** GitHub's own notes only list pull request titles. Put a plain summary above
   them: one sentence on what kind of release it is, then a bullet for each change people notice,
   starting with its subject in bold. A change to the terms or the privacy statement belongs here
   too. Save the text with GitHub's part under it, then:

   ```bash
   gh release edit v<X> --notes-file <file>
   ```

## Check

- The release has five files (`.tar.gz`, `.deb`, `.zip`, `.dmg` and `SHA256SUMS.txt`) and is marked
  as a pre-release when it is one:

  ```bash
  gh release view v<X> --json isPrerelease,assets -q '.isPrerelease,.assets[].name'
  ```

- In an empty folder, the Linux packages match their checksums, and each holds `katlendar`,
  `katlendar-mcp` and `katlendar-cli`:

  ```bash
  gh release download v<X> -R kud3n013/katlendar -p '*linux*' -p '*.deb' -p SHA256SUMS.txt
  ```

  ```bash
  sha256sum -c --ignore-missing SHA256SUMS.txt
  ```

- The unpacked app starts, and `./katlendar --version` prints the new version.
- The website offers the new version. It keeps its list of releases for ten minutes, so allow it that
  long. The first command shows the new tag, the second the new file:

  ```bash
  curl -s https://katlendar.date/releases.json | grep -o 'v<X>' | head -1
  ```

  ```bash
  curl -sI https://katlendar.date/download/linux | grep -i ^location
  ```

What the workflow builds, and how a release reaches the website and the update check, is in the
[developer manual](https://dev.katlendar.date/releases/).
