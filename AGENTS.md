# Agent guide

- The plan of record is `docs/PLAN.md`. Work is tracked as GitHub issues
  (milestone → epic → task, as sub-issues); link the task from every pull
  request.
- Every pull request follows `.github/pull_request_template.md`. When the
  change is visible in the app, attach before and after screenshots of the
  same view at the same window size (plus dark mode for color changes, and a
  video or GIF for motion). Otherwise write "Not applicable" with the reason.
  Do not open a pull request for a visible change without them.
- Screenshots never go in a git repository (CI rejects new images under
  `docs/`). Attach them to the pull request itself, the way GitHub does when
  an image is dropped into the description: `gh pr create` or `gh pr edit`
  with `--attach before.png --attach after.png` (gh 2.99 or later), with the
  body's Before/After table referencing the local files (`![Before](./before.png)`)
  so gh rewrites them to `https://github.com/user-attachments/assets/...`
  links. Same for videos (MP4, MOV, WebM; 10 MB each). Do not push PR
  screenshots to `karyalabs/assets`; it keeps only images with a stable home
  (README, website, release notes).
- How CI, releases and the other Karya Labs repositories fit together:
  `docs/engineering-process.md`. Releases: `docs/releasing.md`.
- Reusable UI comes from gpuicn; never build a local substitute for a gpuicn
  component in Matty.
- A change to the main window's chrome, focus or keymap is tested the way it
  is used (pointer moved and clicked, keys pressed with focus where a user
  has it, never only by dispatching the action), and the five minute walk in
  `docs/journeys/first-minutes.md` is run in the app before the pull request
  opens. A shortcut is a row in `actions::bindings()` and nowhere else.
