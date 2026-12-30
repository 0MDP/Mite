# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/0MDP/Mite/issues/new/choose),
in English or in Russian.

For anything larger than a small fix, please open an issue before you write the code. Then
nobody works on something that is already being done or that does not fit.

## Code

The README says [what is needed to build Mite](README.md#building). Before you send a pull
request, run

```powershell
cargo fmt --check
cargo clippy --all-targets
cargo test
```

They should not report anything. The tests marked as ignored need the internet or
downloaded models, and are not required.

- Text on the screen belongs into `src/i18n.rs`, in English and in Russian. If you know only
  one of them, say so in the pull request.
- Every `unsafe` block has a comment that says why it is sound.
- A new dependency needs a good reason: Windows itself can do most things.

Your contribution is published under the licence of Mite, AGPL-3.0. The icons belong to
Icons8 and are [not covered by it](README.md#licence); please do not reuse or change them.
