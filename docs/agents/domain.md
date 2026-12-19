# Domain Docs

How the engineering skills should use this repo's domain documentation.

## Before exploring, read these

- `GLOSSARY.md` at the repo root.
- `docs/adr/`: the ADRs that touch the area you're about to work in.

This is a single-context repo: all crates, apps and packages share these files.

## Use the glossary's vocabulary

When your output names a domain concept (an issue title, a refactor proposal, a hypothesis, a test name), use the term as defined in `GLOSSARY.md`. Don't use the synonyms it lists under "Avoid".

If the concept isn't in the glossary, either you're inventing language the project doesn't use (reconsider) or there's a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an ADR, say so instead of silently overriding it:

> _Contradicts ADR-0003 (UUIDv7 ids), but worth reopening because…_
