# The source offer

The plugin and its presets are under the GNU AGPL v3. Every build carries a link to its source, and this repo is that source for all of them.

## Decision (owner, 9 Dec 2026)

- Everything Bambu-specific lives in this repo: the native plugin, the CLI build, the web build and the Bambu Studio presets. Hosts (Shape Studio's Mac app, CLI and web app) load the plugin and stay plugin-agnostic (shape-studio-bambu#3).
- The repo becomes public at launch. Its source is then the AGPL source offer for every build, the web build that Shape Studio serves included. The presets are published here with it, under the same terms.
- Making the repo public is the owner's launch step (shape-studio#9). Until then the links below point at a private repo. Nothing in this repo changes its visibility.

## The link each build gives

A build made from a tag links the public repo at that tag: `https://github.com/Nearly-Done/shape-studio-bambu/tree/<tag>`. Three places give it:

| Where | Field |
| --- | --- |
| The manifest, native and web | `source` |
| `shapestudio-plugin-bambu --version` | `source: …` at the end of the line |
| `presets/index.json` from `make web` | `source` |

An untagged build, which is a development build, links the repository itself: `https://github.com/Nearly-Done/shape-studio-bambu`. It has no tag to name and is not one that ships.

A preset pack (`presets/<Bambu Studio version>/<family>.json`) always gives the repository without a tag. A pack's path holds only the Bambu Studio version and must never change content (web.md), so it can't name the plugin release it was built with. The `index.json` beside it does.

## How a build knows its tag

- `make` sets `SHAPESTUDIO_BAMBU_TAG` to the tag at `HEAD` (`git describe --tags --exact-match`) when the tracked files are unchanged, and to nothing otherwise. Run `make … SHAPESTUDIO_BAMBU_TAG=<tag>` to name one yourself, for example when building from a source archive without `.git`.
- `build.rs` turns it into the link (`src/source.rs`) and passes it to the code; `shapestudio_bambu::SOURCE` holds it. A tag with anything but letters, digits, `.`, `-`, `_` or `+` fails the build rather than ship a broken link.
- A plain `cargo build` without `make` sees no tag unless the variable is set, so it gives the untagged link. A host building a release, such as Shape Studio building the web build from a pinned tag, builds with `make web` at that tag.

## Tests

- `tests/source.rs` (`make test`) checks the link for tagged, untagged and refused tags, and that the manifest, `--version`, the preset index and the packs give what the build's tag says.
- `web/test/worker.test.mjs` (`make web/test`) checks the web build's manifest and `presets/index.json` against the tag `make` exported.
- `make test web/test SHAPESTUDIO_BAMBU_TAG=v9.9.9` runs both with a tag; plain `make check` on an untagged checkout runs them untagged.
