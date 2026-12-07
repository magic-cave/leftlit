# GPL-3.0 with a contributor license agreement

Leftlit is an app, not a library, so GPL-3.0 puts no burden on people who use it, while it stops anyone from shipping a closed-source copy (a real risk in this niche, where a closed $19 competitor already sells). We chose it over MIT, which most competitors use, for that reason, and over source-available licenses (FSL, BUSL), which are not open source and draw a worse reception from developers. Contributors sign a CLA so the copyright holder can still sell a commercial license or signed builds later; we run the CLA check as a GitHub Action inside the repo rather than granting a third-party app access.

## Consequences

- Releases made under GPL-3.0 stay GPL-3.0 forever; only later versions could change terms.
- Mac App Store distribution is off the table; v1 ships through our own Homebrew tap.
