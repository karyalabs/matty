# Reviewing contributions

On the repository page, choose **Watch → Custom → Pull requests** for new
contributions. Use **Subscribe** on individual PRs to follow replies, review
updates and pushes.

1. For a pull request from a fork, GitHub holds its CI until a maintainer
   approves the run (**Approve and run workflows** on the PR). Read any change
   under `.github/` first: a fork runs its own copy of the workflows.
2. Review the change. `check` must be green ([CI.md](CI.md)).
3. Turn on auto-merge (**Enable auto-merge**, squash) or merge directly.
   GitHub squashes it onto master once `check` passes. There is no queue
   and no `/queue` command any more.
4. `after-merge.yml` checks master afterwards. If it opens "Master is
   failing", fix that before merging more.
