# Parity with T3 Code

Every row works on macOS and iOS alike unless it says otherwise.

## Done

| Area | What works |
|---|---|
| Threads | Start, rename, pin, settle, snooze, archive, delete, search, filter by project, unread and live status, rules that tidy up |
| Conversation | Streaming Markdown, tables, code colours, pictures, folded work, tool calls with edits, subagents, plans |
| Prompt | `@` files, threads, projects and models, `#` pull requests, `/` commands, long pastes as files, attached files, pictures and photos (iOS), dictation on the device, stop, model, effort, access and mode |
| While the agent works | A message joins the running turn or waits for the next one; waiting messages can be sent now, edited, removed, and resumed after a stop |
| Agents together | An agent hands work to another agent or model, in its folder or a worktree, and hears the answer; it can start, read, message, stop, rename and settle threads and schedule tasks, never with more rights than it has |
| Beside a thread | Side chats that know the conversation, forks from any reply, a new session in the same thread, a reply quoted in the prompt (macOS: any selected text) |
| Prompts kept | Earlier prompts with the up arrow and prompts put aside with ⌘S (macOS) |
| Reading | Messages read aloud with pause and speed, find in the thread (macOS) |
| Approvals | The agent's own choices; "Ask first" holds for every agent mode; an agent can ask for a key in a private form and gets a file that lasts a day |
| Going back | What one message changed, the files as they were before it, and the conversation too |
| Changes | Worktree per thread, base branch, unified diff, side by side (macOS), a question about a line, commit, push |
| Pull requests | List, conversation, files, checks and commits; open, review, comment, merge, start a thread from one |
| Issues | List, read, open, comment and close; start a thread from one |
| Sites | GitHub, GitLab, Forgejo, Gitea and Anvil, also your own servers |
| Files | Browse, search, read, preview and edit |
| Terminal | Several shells per thread, scrolling back, project scripts, split view (macOS) |
| Browser | Pages beside a thread, local servers found by themselves and reached from the phone, a page's picture or one element sent to the prompt |
| Agents in the browser | An agent opens, reads, presses, types and takes pictures in the page beside its thread, in the open macOS app. "Ask first" threads ask once for each site; local servers need no question. The agent names what it presses, and the page refuses when the name does not fit |
| Automation | Scheduled tasks and workflows, which the service runs with both apps closed |
| Usage | Tokens and cost by day, agent and account |
| Settings | Projects with their environment values, worktrees, storage, agents, MCP servers for every agent or one project, accounts, secrets, machines, devices, source control, diagnostics, licences |
| Apps | Command palette and custom shortcuts (macOS), pairing, notifications, one light and one dark theme |

## Missing

| What | Why |
|---|---|
| Bitbucket, Azure DevOps, Linear, Jira | Not started |
| Agents using a browser with no macOS app open, recordings, browser profiles | Not started |
| Agents showing charts in a thread | Not started |
| Saved views, review guides, projects of several repositories | Not started |
| A suggested next prompt | shed does not offer one |
| Steering Codex | shed holds a second prompt until the turn ends and has no call for Codex's own steering. The message waits in the queue; "Send now" on it interrupts the turn |
| MCP servers that sign in with OAuth, hiding skills | shed passes headers and variables only, and has no way to hide a skill |
| Markdown styled while typing | Not started |
| Speech models other than Apple's, sending a recording, cleaning up what was dictated | Not started |
| The word being read | It is not marked in the message |
| The output of an agent's commands | shed's events carry the command and its exit code, not its output |
| Selecting across paragraphs (macOS) | A selection stays inside one paragraph; a button copies the whole message |
| Push notifications on iOS | The app looks from time to time in the background, when iOS lets it |
| Threads on another computer, guests | Machines shows computers and their load only |
| Widgets, live activities | Not started |
| Automatic updates, a notarized release, TestFlight | Not started |

T3 Code's theme picker is left out on purpose.
