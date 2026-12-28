# A project's shared file

Put `shed-ui.json` in the folder of a project, next to its code, and everyone who opens the folder gets the same settings. What you set for the project in the app wins over the file.

```json
{
  "worktree": true,
  "ignore": ["vendor/big"],
  "setup": "npm install",
  "scripts": [
    { "name": "Dev", "command": "npm run dev", "page": "http://localhost:3000", "until_settle": true },
    { "name": "Clean", "command": "cargo clean", "on_settle": true }
  ]
}
```

| Field | What it does |
|---|---|
| `worktree` | Whether new threads get their own worktree |
| `ignore` | Repositories in the folder that are left out, by name |
| `setup` | Runs in every new worktree before the agent starts |
| `scripts` | Up to 50 commands for the terminal |
| `layout` | Commands that make and remove worktrees instead of git |
| `files` | Which files a new worktree has |
| `tests` | Up to 50 commands that test or check the project, by their first words. A thread that runs one shows "Testing" |

A script has a `name` and a `command`, and may have:

| Field | What it does |
|---|---|
| `page` | Opens this address beside the thread, once a server on this computer answers (macOS) |
| `until_settle` | Closes the script's terminal when the thread settles |
| `on_settle` | Runs in the thread's worktree when the thread settles. The thread says so when it fails |

## What counts as testing

A thread shows "Testing" while it runs `cargo`, `npm`, `pnpm`, `yarn`, `bun`, `go`, `swift`, `xcodebuild`, `make` or `just` with a test, check or lint, `pytest` or gatekeeper, also behind `cd … &&`, variables and `bash -lc`. `"tests": ["./tools/verify.sh"]` adds your own. These commands are only recognised and never run, so they need no permission.

## Allowing the commands

The commands do nothing until you read and allow them under Settings, Projects. When the file changes them, you are asked again. Until then a thread starts without the preparation, and a project with a `layout` starts no worktrees.

## Worktrees with a part of the files

```json
{ "files": { "modules": "top", "parts": ["/*", "!/videos/"] } }
```

`modules` says which submodules a new worktree gets: `all` (also those inside others, the usual), `top` or `skip`. `parts` holds git's sparse-checkout patterns, one for each entry, as in a `.gitignore` file: here everything but the folder `videos`. Commits still hold every file. This counts for the repository of the project's folder, not for others inside it.

## Making worktrees with a command

```json
{ "layout": { "create": "./tools/tree.sh", "remove": "./tools/untree.sh" } }
```

Both run in the project's folder with these values:

| Value | What it is |
|---|---|
| `SHED_UI_PROJECT` | The project's folder |
| `SHED_UI_WORKTREE` | Where the worktree goes. It does not exist yet |
| `SHED_UI_BRANCH` | The branch of the thread |
| `SHED_UI_BASE` | The branch to start from, or nothing |
| `SHED_UI_REPOSITORIES` | The chosen repositories, one path on each line |

`create` has to make a git worktree on that branch at that place. When it does not, the thread stops with the last lines it said, and what it made is removed. `remove` runs before the worktree goes and may be left out.
