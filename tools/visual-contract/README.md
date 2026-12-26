# PTDS visual contract 0.8.0

The PR check compares the base tree with GitHub’s proposed merge tree. It covers desktop, native hosts, conventional frontend roots and interface file types. It never runs submitted application code, installs packages or reads private records. Run the base gate from a trusted copy with Node.js 24 and Git, using full commit or tree IDs.

```sh
node /trusted/tools/visual-contract/gate.cjs "$BASE" "$PROPOSED_MERGE"
```

- Exit 1 blocks changed policy mixed with UI, changed protected files, token asset mismatches, selected new style literals and invalid signatures. The literal check is a prefilter. Context, runtime layout and accessibility still need independent measurement.
- Exit 2 blocks UI changes with missing review, a stale unchanged certificate or no registered reviewer public key. Never turn it into success. No UI delta and first installation have distinct results. Neither certifies existing pages.
- For UI changes, a separate reviewer re-computes the subject on the proposed merge and checks all V01–V16 items in the privately pinned review environment. The only public artifact is a digest certificate at `.ptds/visual-review.json`. Keep all source evidence, identities, signing tools and private keys out of this repository.
- The subject is SHA-256 of the UTF-8 JSON array containing the lock digest, base tree ID and the merge tree entries in recursive Git order as [path, mode, object ID], excluding only the certificate. Use the gate output with the key unset to obtain a pending subject. Any other file or base change needs a new review.
- An administrator registers the independent Ed25519 public key as the repository variable `PTDS_REVIEW_PUBLIC_KEY` (standard Base64 of SPKI DER). The signed bytes are canonical JSON over version, pin, subject and receipt in that order. The certificate adds signature last, then one LF. A passing certificate does not authorize product release.
- Require independent approval of the workflow, policy and changes to reviewer configuration. Enforce the check with repository rules outside this PR. The check alone cannot defend against its own removal. Gate upgrades require separate governance. Only use an up-to-date merge tree.
